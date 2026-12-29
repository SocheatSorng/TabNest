//! The rough version: one group of tabs, made from the windows that are open at the start and every
//! folder opened later.

use crate::session::Session;
use std::collections::HashMap;
use std::io;
use std::path::Path;
use std::sync::mpsc;
use std::time::{Duration, Instant};
use tabnest_core::explorer::{Change, Signal, Tracker, WindowId};
use tabnest_core::group::{Closed, Group};
use tabnest_core::layout::{self, Area};
use tabnest_core::recovery::Identity;
use tabnest_win::events::Watcher;
use tabnest_win::explorer::{ask_if_folder, is_explorer};
use tabnest_win::strip::{Click, Strip, View};
use tabnest_win::tabs;
use tabnest_win::titlebar::{self, State};

/// How often to check on the guard and the strip when nothing else happens.
const IDLE: Duration = Duration::from_millis(500);

/// How long a tab may take to reach the size of the one it replaces.
const CATCH_UP: Duration = Duration::from_millis(250);
/// After minimizing, Windows gives the focus to the next window, which can be one of our tabs.
const MINIMIZING: Duration = Duration::from_millis(500);

/// How long a new window may take to say which folder it shows. It stays on its own after that.
const OPENING: Duration = Duration::from_secs(3);
/// How long a new tab may take to reach the group before the group goes to it instead.
const ARRIVING: Duration = Duration::from_secs(1);
/// How often to look for that answer. Only used while a window is opening.
const SOON: Duration = Duration::from_millis(5);

/// Why the tabs ended, when nothing went wrong.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Ended {
    LastTabClosed,
    /// The user right-clicked the strip.
    Stopped,
}

/// Groups `windows` and runs until their last tab closes or the strip is right-clicked.
///
/// # Errors
/// If a window can't be taken into care, or the strip can't be made.
pub fn run(folder: &Path, windows: &[WindowId]) -> io::Result<Ended> {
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
        opening: HashMap::new(),
        arriving: None,
        calm: false,
    };
    let mut tracker = Tracker::new(windows.iter().copied());
    let (answers, answered) = mpsc::channel();
    app.settle();
    let mut updated = Instant::now();
    let mut new_taskbar = false;
    loop {
        // Everything heard is handled first and drawn once, so a fast drag can't pile up work.
        let mut stale = false;
        for (window, signal) in watcher.wait(if app.opening.is_empty() { IDLE } else { SOON }) {
            // Any program getting the focus can change what the strip should lie in front of.
            stale |= signal == Signal::Focused;
            if let Some(change) = tracker.handle(window, signal, || is_explorer(window)) {
                stale = true;
                if change == Change::Opened {
                    app.receive(window);
                    ask_if_folder(window, OPENING, answers.clone());
                }
                if !app.handle(window, change)? {
                    return Ok(Ended::LastTabClosed);
                }
            }
        }
        for (window, is_folder) in answered.try_iter() {
            let before = app.opening.remove(&window);
            if let (false, Some(before)) = (is_folder, before)
                && !app.send_back(window, before)?
            {
                return Ok(Ended::LastTabClosed);
            }
            stale = true;
        }
        for click in app.strip.clicks() {
            match click {
                Click::Tab(index) => {
                    if let Some(window) = app.group.tabs().get(index).copied() {
                        app.switch_to(window);
                    }
                }
                Click::Stop => return Ok(Ended::Stopped),
            }
            stale = true;
        }
        new_taskbar |= app.strip.taskbar_is_new();
        if new_taskbar && app.session.reconnect_taskbar().is_ok() {
            // A new taskbar gives every window a button again.
            new_taskbar = false;
            app.settle();
        }
        app.session.keep_guard_running()?;
        // Windows doesn't report when only the order of windows changes, so also look now and then.
        if stale || updated.elapsed() >= IDLE {
            app.calm = !stale && app.opening.is_empty();
            app.update();
            updated = Instant::now();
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
    /// New tabs that Explorer hasn't told us about yet, and the tab that was active before each.
    opening: HashMap<WindowId, WindowId>,
    /// A new tab on its way to the group, the state it will have there, and since when.
    arriving: Option<(WindowId, State, Instant)>,
    /// Nothing is happening, so there is time to ask Explorer things.
    calm: bool,
}

impl App {
    /// Returns false when the last tab has closed.
    fn handle(&mut self, window: WindowId, change: Change) -> io::Result<bool> {
        match change {
            Change::Closed if self.group.contains(window) => {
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
                if window != old && self.group.contains(window) && self.is_minimizing(old) {
                    // Windows chose this tab, not the user. The whole group goes down.
                    return Ok(true);
                }
                if self.group.activate(window) {
                    self.match_state(window, old, tabs::place_behind);
                    self.settle();
                }
            }
            // It never became a tab.
            Change::Closed => self.session.forget(window)?,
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

    /// Makes a new window the last and active tab at once. Explorer takes about 200 ms to say what
    /// it shows, and nearly always it is a folder. If not, `send_back` undoes this.
    fn receive(&mut self, window: WindowId) {
        // If it can't be recorded it isn't touched, and stays a normal window.
        if self.group.contains(window) || self.session.adopt(window).is_err() {
            return;
        }
        let old = self.group.active();
        self.opening.insert(window, old);
        self.group.open(window);
        // It must not go behind the old tab even for a moment, so its order stays as it is.
        self.arriving = self
            .request_state(window, old, tabs::place_at)
            .map(|wanted| (window, wanted, Instant::now()));
        if let (Some(old), Some(new)) = (self.session.find(old), self.session.find(window)) {
            // A folder opened without the focus starts behind the old tab.
            tabs::put_behind(&old, &new);
        }
        self.focus(window);
        self.settle();
    }

    /// Undoes `receive` for a window that isn't a folder. Returns false if no tab is left.
    fn send_back(&mut self, window: WindowId, before: WindowId) -> io::Result<bool> {
        let closed = self.group.close(window);
        self.session.release(window)?;
        if let Closed::Next(_) = closed {
            // The window keeps the focus: the user just opened it.
            self.group.activate(before);
            self.settle();
        }
        Ok(closed != Closed::Last)
    }

    /// Whether the active tab is still on its way to the group. Until it is there, nothing may line
    /// up with it, or the whole group would jump to where it opened.
    fn is_arriving(&mut self, active: WindowId, state: State) -> bool {
        let waiting = self.arriving.is_some_and(|(window, wanted, since)| {
            window == active && wanted != state && since.elapsed() < ARRIVING
        });
        if !waiting {
            self.arriving = None;
        }
        waiting
    }

    fn switch_to(&mut self, window: WindowId) {
        let old = self.group.active();
        if self.group.activate(window) {
            self.match_state(window, old, tabs::place_behind);
            self.focus(window);
            self.settle();
        } else {
            self.focus(window);
        }
    }

    /// Gives a tab that takes over the size and place of the one before it, and waits for it, so
    /// the others never line up with where it used to be.
    fn match_state(&mut self, new: WindowId, old: WindowId, place: fn(&Identity, &Identity)) {
        let Some(wanted) = self.request_state(new, old, place) else {
            return;
        };
        let start = Instant::now();
        while titlebar::state(new) != Some(wanted) && start.elapsed() < CATCH_UP {
            std::thread::sleep(Duration::from_millis(2));
        }
    }

    /// Asks for the change without waiting. Returns the state to expect, if anything has to change.
    fn request_state(
        &mut self,
        new: WindowId,
        old: WindowId,
        place: fn(&Identity, &Identity),
    ) -> Option<State> {
        let wanted = titlebar::state(old)?;
        let now = titlebar::state(new)?;
        let old_id = self.session.find(old)?;
        if wanted == now || wanted == State::Minimized {
            return None;
        }
        let tab = self.session.before_moving(new).ok()?;
        if let State::Maximized(_) = wanted {
            tabs::maximize(&tab);
        } else {
            if !matches!(now, State::Normal(_)) {
                tabs::restore(&tab);
            }
            place(&tab, &old_id);
        }
        Some(wanted)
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
        if self.is_arriving(active, state) {
            return;
        }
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
    ///
    /// Another tab of the same size nearly always has the same free space, so that is used at once.
    /// Explorer is slow to answer while it still loads a folder, and is asked at the next calm
    /// moment instead.
    fn free_space(&mut self, window: WindowId, state: State) -> Option<Area> {
        let usable = self
            .space
            .filter(|(_, old, space)| same_size(*old, state) && space.is_some());
        if let Some((known, _, space)) = usable
            && (known == window || !self.calm)
        {
            return space;
        }
        let space = titlebar::free_space(window).or(usable.and_then(|(_, _, space)| space));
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
