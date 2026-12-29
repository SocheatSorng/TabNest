//! The rough version: one group of tabs, made from windows that are already open.

use crate::session::Session;
use std::io;
use std::path::Path;
use std::time::{Duration, Instant};
use tabnest_core::explorer::{Change, Signal, Tracker, WindowId};
use tabnest_core::group::{Closed, Group};
use tabnest_core::layout::{self, Area};
use tabnest_win::events::Watcher;
use tabnest_win::strip::{Click, Strip, View};
use tabnest_win::tabs;
use tabnest_win::titlebar::{self, State};

/// How often to check on the guard when nothing else happens.
const IDLE: Duration = Duration::from_millis(500);

/// How long a tab may take to reach the size of the one it replaces.
const CATCH_UP: Duration = Duration::from_millis(250);
/// After minimizing, Windows gives the focus to the next window, which can be one of our tabs.
const MINIMIZING: Duration = Duration::from_millis(500);

/// Groups `windows` and runs until their last tab closes or the strip is right-clicked.
///
/// # Errors
/// If a window can't be taken into care, or the strip can't be made.
pub fn run(folder: &Path, windows: &[WindowId]) -> io::Result<()> {
    let group = Group::new(windows).ok_or(io::ErrorKind::InvalidInput)?;
    let watcher = Watcher::start().map_err(io::Error::other)?;
    let mut session = Session::start(folder)?;
    for window in group.tabs() {
        session.adopt(*window)?;
    }
    let mut app = App {
        session,
        strip: Strip::create().map_err(io::Error::other)?,
        group,
        space: None,
        followed: None,
        minimized: None,
    };
    let mut tracker = Tracker::new(windows.iter().copied());
    app.settle();
    loop {
        // Everything heard is handled first and drawn once, so a fast drag can't pile up work.
        let mut stale = false;
        for (window, signal) in watcher.wait(IDLE) {
            // Any program getting the focus can change what the strip should lie in front of.
            stale |= signal == Signal::Focused;
            if let Some(change) = tracker.handle(window, signal, || false) {
                stale = true;
                if !app.handle(window, change)? {
                    return Ok(());
                }
            }
        }
        for click in app.strip.clicks() {
            match click {
                Click::Tab(index) => {
                    if let Some(window) = app.group.tabs().get(index).copied() {
                        app.switch_to(window);
                    }
                }
                Click::Stop => return Ok(()),
            }
            stale = true;
        }
        app.session.keep_guard_running()?;
        if stale {
            app.update();
        }
    }
}

struct App {
    session: Session,
    strip: Strip,
    group: Group,
    /// The active window's free title space, and the state it was measured in.
    space: Option<(WindowId, State, Option<Area>)>,
    /// The state the other tabs last followed.
    followed: Option<(WindowId, State)>,
    /// When the group was last minimized.
    minimized: Option<Instant>,
}

impl App {
    /// Returns false when the last tab has closed.
    fn handle(&mut self, window: WindowId, change: Change) -> io::Result<bool> {
        match change {
            Change::Closed => {
                self.session.forget(window)?;
                match self.group.close(window) {
                    Closed::Last => return Ok(false),
                    Closed::Next(next) => {
                        self.focus(next);
                        self.settle();
                    }
                    Closed::Quiet => {}
                }
            }
            // Chosen in Alt+Tab, for example.
            Change::Focused => {
                let old = self.group.active();
                if window != old && self.is_minimizing(old) {
                    // Windows chose this tab, not the user. The whole group goes down.
                    return Ok(true);
                }
                if self.group.activate(window) {
                    self.match_state(window, old);
                    self.settle();
                }
            }
            Change::Opened | Change::Moved | Change::Renamed => {}
        }
        Ok(true)
    }

    fn is_minimizing(&mut self, active: WindowId) -> bool {
        if titlebar::state(active) != Some(State::Minimized) {
            return false;
        }
        let known = matches!(self.followed, Some((w, State::Minimized)) if w == active);
        if !known {
            self.update();
        }
        self.minimized
            .is_some_and(|when| when.elapsed() < MINIMIZING)
    }

    fn switch_to(&mut self, window: WindowId) {
        let old = self.group.active();
        if self.group.activate(window) {
            self.match_state(window, old);
            self.focus(window);
            self.settle();
        } else {
            self.focus(window);
        }
    }

    /// Gives a tab that takes over the size and place of the one before it, and waits for it, so
    /// the others never line up with where it used to be.
    fn match_state(&mut self, new: WindowId, old: WindowId) {
        let (Some(wanted), Some(now), Some(old_id)) = (
            titlebar::state(old),
            titlebar::state(new),
            self.session.find(old),
        ) else {
            return;
        };
        if wanted == now || wanted == State::Minimized {
            return;
        }
        let Ok(tab) = self.session.before_moving(new) else {
            return;
        };
        if let State::Maximized(_) = wanted {
            tabs::maximize(&tab);
        } else {
            if !matches!(now, State::Normal(_)) {
                tabs::restore(&tab);
            }
            tabs::place_behind(&tab, &old_id);
        }
        let start = Instant::now();
        while titlebar::state(new) != Some(wanted) && start.elapsed() < CATCH_UP {
            std::thread::sleep(Duration::from_millis(2));
        }
    }

    fn focus(&self, window: WindowId) {
        // Refused only if the user has just clicked elsewhere, and then their click should win.
        let _ = self.session.find(window).is_some_and(|i| tabs::focus(&i));
    }

    /// Makes everything fit the active tab: one taskbar button, the others behind it, the strip.
    fn settle(&mut self) {
        let active = self.group.active();
        // Windows can close at any moment, so a failure here only means that window is gone.
        let _ = self.session.set_button(active, true);
        for other in self.group.others() {
            let _ = self.session.set_button(other, false);
        }
        self.followed = None;
        self.update();
    }

    fn update(&mut self) {
        let active = self.group.active();
        let Some(state) = titlebar::state(active) else {
            return;
        };
        self.follow(active, state);
        let place = match state {
            State::Minimized => None,
            State::Normal(window) | State::Maximized(window) => {
                self.free_space(active, state).map(|space| Area {
                    left: window.left + space.left,
                    top: window.top + space.top,
                    ..space
                })
            }
        };
        let dpi = titlebar::dpi(active);
        let count = self.group.tabs().len();
        let Some(area) = place.and_then(|free| layout::strip(free, count, dpi)) else {
            self.strip.hide();
            return;
        };
        let tabs = self.group.tabs();
        let view = View {
            names: tabs.iter().map(|w| titlebar::title(*w)).collect(),
            active: tabs.iter().position(|w| *w == active).unwrap_or(0),
            dpi,
        };
        self.strip.show(area, &view, active);
    }

    /// Asks Explorer only when the size may have changed the answer, not on every move.
    fn free_space(&mut self, window: WindowId, state: State) -> Option<Area> {
        if let Some((known, old, space)) = self.space
            && known == window
            && same_size(old, state)
            && space.is_some()
        {
            return space;
        }
        let space = titlebar::free_space(window);
        self.space = Some((window, state, space));
        space
    }

    /// Keeps the stacked tabs exactly behind the active one, so they never show at its edges.
    fn follow(&mut self, active: WindowId, state: State) {
        if self.followed == Some((active, state)) {
            return;
        }
        self.followed = Some((active, state));
        if state == State::Minimized {
            self.minimized = Some(Instant::now());
        }
        let Some(front) = self.session.find(active) else {
            return;
        };
        for other in self.group.others() {
            let now = titlebar::state(other);
            if now == Some(state) || matches!(state, State::Maximized(_)) {
                // A maximized window already covers everything behind it.
                continue;
            }
            let Ok(tab) = self.session.before_moving(other) else {
                continue;
            };
            match (state, now) {
                (State::Minimized, Some(State::Normal(_) | State::Maximized(_))) => {
                    tabs::minimize(&tab);
                }
                (State::Normal(_), Some(now)) => {
                    if !matches!(now, State::Normal(_)) {
                        tabs::restore(&tab);
                    }
                    tabs::place_behind(&tab, &front);
                }
                _ => {}
            }
        }
    }
}

fn same_size(a: State, b: State) -> bool {
    match (a, b) {
        (State::Normal(a), State::Normal(b)) | (State::Maximized(a), State::Maximized(b)) => {
            (a.width, a.height) == (b.width, b.height)
        }
        _ => false,
    }
}
