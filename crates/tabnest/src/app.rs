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
use tabnest_core::history::History;
use tabnest_core::layout::{self, Area, Place, Shown};
use tabnest_core::recovery::Identity;
use tabnest_win::events::Watcher;
use tabnest_win::explorer::{ask_if_folder, is_explorer};
use tabnest_win::strip::{Ask, Strip, View};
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
/// How long to keep an eye on a tab that has just moved out.
const SETTLING: Duration = Duration::from_secs(1);
/// How often to look for that answer. Only used while a window is opening or has just moved out.
const SOON: Duration = Duration::from_millis(5);

/// Groups `windows`, if any, and every folder opened later. Runs until the user quits, also while no
/// folder is open. `open_new` opens the window for a new tab.
///
/// `history` holds the last events, to explain it if something goes wrong.
///
/// # Errors
/// If a window can't be taken into care, or the strip can't be made.
pub fn run(
    folder: &Path,
    windows: &[WindowId],
    open_new: &dyn Fn() -> io::Result<()>,
    history: &mut History,
) -> io::Result<()> {
    let group = Group::new(windows);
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
        moved_out: None,
        open_new,
        history,
    };
    let mut tracker = Tracker::new(windows.iter().copied());
    let (answers, answered) = mpsc::channel();
    app.settle();
    let mut updated = Instant::now();
    let mut new_taskbar = false;
    loop {
        // Everything heard is handled first and drawn once, so a fast drag can't pile up work.
        let mut stale = false;
        let heard = watcher.wait(if app.opening.is_empty() && app.moved_out.is_none() {
            IDLE
        } else {
            SOON
        });
        if heard.iter().any(|(_, signal)| *signal == Signal::Focused) {
            // First, so another program gets its keys back as soon as it has the focus.
            app.claim_shortcuts();
        }
        for (window, signal) in heard {
            if signal == Signal::Focused {
                app.history.note("focused", window.0);
            }
            // Any program getting the focus can change what the strip should lie in front of.
            stale |= signal == Signal::Focused;
            if let Some(change) = tracker.handle(window, signal, || is_explorer(window)) {
                stale = true;
                if change == Change::Opened {
                    app.receive(window);
                    ask_if_folder(window, OPENING, answers.clone());
                }
                app.handle(window, change)?;
            }
        }
        for (window, is_folder) in answered.try_iter() {
            let before = app.opening.remove(&window);
            if let (false, Some(before)) = (is_folder, before) {
                app.send_back(window, before)?;
            }
            stale = true;
        }
        for ask in app.strip.asks() {
            let ask = match ask {
                Ask::Menu(tab, x, y) => app.strip.menu(tab, x, y),
                other => Some(other),
            };
            // The menu may have been open for a while.
            stale = true;
            let Some(ask) = ask else { continue };
            if ask == Ask::Stop {
                app.history.note("asked to stop", 0);
                return Ok(());
            }
            app.answer(ask);
        }
        app.uncover_moved_out();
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
            app.claim_shortcuts();
            updated = Instant::now();
        }
    }
}

struct App<'a> {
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
    opening: HashMap<WindowId, Option<WindowId>>,
    /// A new tab on its way to the group, the state it will have there, and since when.
    arriving: Option<(WindowId, State, Instant)>,
    /// Nothing is happening, so there is time to ask Explorer things.
    calm: bool,
    /// The last tab that got its own window, and when.
    moved_out: Option<(Identity, Instant)>,
    open_new: &'a dyn Fn() -> io::Result<()>,
    history: &'a mut History,
}

impl App<'_> {
    fn handle(&mut self, window: WindowId, change: Change) -> io::Result<()> {
        match change {
            Change::Closed => {
                self.history.note("closed", window.0);
                self.opening.remove(&window);
                let closed = self.group.close(window);
                if let Closed::Next(next) = closed {
                    // Still known here, so the next tab can take over how it was shown.
                    self.match_state(next, window, tabs::place_behind);
                    self.focus(next);
                }
                self.session.forget(window)?;
                if closed != Closed::Quiet {
                    self.settle();
                }
            }
            // Chosen in Alt+Tab, for example, or by Windows because the active tab closed.
            Change::Focused => {
                let Some(old) = self.group.active() else {
                    return Ok(());
                };
                if window != old && self.group.contains(window) && self.is_minimizing(old) {
                    // Windows chose this tab, not the user. The whole group goes down.
                    return Ok(());
                }
                let window = self.next_after(old, window);
                if self.group.activate(window) {
                    self.match_state(window, old, tabs::place_behind);
                    self.settle();
                }
            }
            Change::Opened | Change::Moved | Change::Renamed => {}
        }
        Ok(())
    }

    /// If the active tab is closing, Windows gives the focus to the tab used last. The right neighbour
    /// gets it instead, if Windows lets us.
    fn next_after(&self, old: WindowId, chosen: WindowId) -> WindowId {
        let next = self.group.successor().and_then(|n| self.session.find(n));
        match next {
            Some(next)
                if self.group.contains(chosen)
                    && !titlebar::is_shown(old)
                    && tabs::focus(&next) =>
            {
                next.window
            }
            _ => chosen,
        }
    }

    /// Does what the user asked for on the strip or with a shortcut.
    fn answer(&mut self, ask: Ask) {
        match ask {
            Ask::Show(window) => self.switch_to(window),
            Ask::Pick(pick) => {
                if let Some(window) = self.group.pick(pick) {
                    self.switch_to(window);
                }
            }
            Ask::Close(window) if self.group.contains(window) => {
                // The neighbour comes first, so nothing else shows in between.
                if self.group.active() == Some(window)
                    && let Some(next) = self.group.successor()
                {
                    self.switch_to(next);
                }
                // It stays a tab until it has really closed, because it may ask something first.
                let asked = self.session.find(window).is_some_and(|i| tabs::close(&i));
                let event = if asked {
                    "asked to close"
                } else {
                    "already gone"
                };
                self.history.note(event, window.0);
            }
            Ask::New => {
                let opened = (self.open_new)().is_ok();
                let event = if opened { "new tab" } else { "new tab failed" };
                self.history.note(event, 0);
            }
            Ask::MoveOut(window) => self.move_out(window),
            Ask::Close(_) | Ask::Menu(..) | Ask::Stop => {}
        }
    }

    /// Makes a tab a normal window again, in front of the others. It is known already, so it doesn't
    /// become a tab a second time.
    fn move_out(&mut self, window: WindowId) {
        let group = self.group.active().and_then(tabs::place);
        let (Some(tab), Some(before), Some(group)) = (
            self.session
                .find(window)
                .filter(|_| self.group.contains(window)),
            self.session.old_place(window),
            group,
        ) else {
            // The menu had the focus, so something has to get it.
            if let Some(active) = self.group.active() {
                self.focus(active);
            }
            return;
        };
        self.opening.remove(&window);
        if let Closed::Next(next) = self.group.close(window) {
            self.match_state(next, window, tabs::place_behind);
        }
        // At its normal size, because a maximized one would hide the tabs.
        let to = Place {
            shown: Shown::Normal,
            area: layout::own_place(before.area, group.area, titlebar::dpi(window)),
        };
        let moved = self.session.move_out(&tab, to).is_ok();
        let event = if moved {
            "moved out"
        } else {
            "moved out badly"
        };
        self.history.note(event, window.0);
        self.settle();
        self.wait_for_both(&tab, to.area);
        // Refused only if the user has just clicked elsewhere, and then their click should win.
        let _ = tabs::focus(&tab);
        self.moved_out = Some((tab, Instant::now()));
    }

    /// Waits a moment until the tab that moved out and the one that took over are in place.
    ///
    /// Explorer gives a window the focus when it maximizes it, and drops the focus of a window it is
    /// still restoring. Either could undo the focus we are about to give.
    fn wait_for_both(&self, moved: &Identity, area: Area) {
        let start = Instant::now();
        let there = Some(State::Normal(area));
        while titlebar::state(moved.window) != there && start.elapsed() < CATCH_UP {
            std::thread::sleep(Duration::from_millis(2));
        }
        let active = self.group.active().and_then(|w| self.session.find(w));
        for window in active.iter().chain([moved]) {
            tabs::wait_until_done(window, CATCH_UP);
        }
    }

    /// For a moment after a tab moved out, makes sure that it gets the focus and isn't left behind the
    /// tabs. While Explorer is still restoring the window, the focus can fall back to the strip.
    fn uncover_moved_out(&mut self) {
        let Some((tab, since)) = &self.moved_out else {
            return;
        };
        if since.elapsed() > SETTLING {
            self.moved_out = None;
            return;
        }
        if self.strip.has_focus() {
            self.history.note("strip had the focus", tab.window.0);
            let _ = tabs::focus(tab);
        }
        let covered = || {
            let above = tabs::in_front_of(tab.window);
            above.into_iter().any(|w| self.group.contains(w))
        };
        if titlebar::in_front() == tab.window && covered() {
            self.history.note("own window covered", tab.window.0);
            tabs::raise(tab);
        }
    }

    /// The shortcuts belong to the tabs only while one of them has the focus.
    fn claim_shortcuts(&mut self) {
        let ours = self.group.contains(titlebar::in_front());
        self.strip.claim_shortcuts(ours);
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
        self.history.note("opened", window.0);
        let old = self.group.active();
        self.opening.insert(window, old);
        self.group.open(window);
        let Some(old) = old else {
            self.settle();
            return;
        };
        // It must not go behind the old tab even for a moment, so its order stays as it is.
        self.arriving = self
            .request_state(window, old, tabs::place_at)
            .map(|wanted| (window, wanted, Instant::now()));
        if let (Some(old), Some(new)) = (self.session.find(old), self.session.find(window)) {
            // A folder opened without the focus starts behind the old tab.
            tabs::put_behind(&old, &new);
        }
        self.focus(window);
        self.uncover(window);
        self.settle();
    }

    /// Undoes `receive` for a window that isn't a folder.
    fn send_back(&mut self, window: WindowId, before: Option<WindowId>) -> io::Result<()> {
        self.history.note("not a folder", window.0);
        let closed = self.group.close(window);
        self.session.release(window)?;
        if closed != Closed::Quiet {
            // The window keeps the focus: the user just opened it.
            if let Some(before) = before {
                self.group.activate(before);
            }
            self.settle();
        }
        Ok(())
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
        self.history.note("switched to", window.0);
        let old = self.group.active();
        if let Some(old) = old
            && self.group.activate(window)
        {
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
        // A tab that has just closed is remembered as it was last seen.
        let last = self.followed.filter(|(window, _)| *window == old);
        let wanted = titlebar::state(old).or(last.map(|(_, state)| state))?;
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
        if titlebar::state(window) == Some(State::Minimized) {
            return;
        }
        // Refused only if the user has just clicked elsewhere, and then their click should win.
        let _ = self.session.find(window).is_some_and(|i| tabs::focus(&i));
    }

    /// Makes everything fit the active tab: one taskbar button, the others behind it, the strip.
    fn settle(&mut self) {
        let Some(active) = self.group.active() else {
            self.update();
            return;
        };
        // Windows can close at any moment, so a failure here only means that window is gone.
        let _ = self.session.set_button(active, true);
        for other in self.group.others() {
            let _ = self.session.set_button(other, false);
        }
        self.followed = None;
        self.update();
    }

    /// Makes sure no other tab covers the active one. Windows sometimes ignores `put_behind` while a
    /// window is still opening, although it says that it worked.
    fn uncover(&mut self, active: WindowId) {
        let above = tabs::in_front_of(active).into_iter();
        let covering: Vec<_> = above.filter(|w| self.group.contains(*w)).collect();
        let Some(first) = covering.first() else {
            return;
        };
        self.history.note("covered by", first.0);
        if titlebar::in_front() == active {
            if let Some(active) = self.session.find(active) {
                tabs::raise(&active);
            }
            return;
        }
        // Another program has the focus, and raising our tab could cover its window.
        for tab in covering.iter().filter_map(|w| self.session.find(*w)) {
            tabs::lower(&tab);
        }
    }

    fn update(&mut self) {
        let Some(active) = self.group.active() else {
            self.followed = None;
            self.hide_strip("no tabs");
            return;
        };
        let Some(state) = titlebar::state(active) else {
            self.history.note("active tab gone", active.0);
            return;
        };
        if self.is_arriving(active, state) {
            self.history.note("arriving", active.0);
            return;
        }
        self.follow(active, state);
        if state != State::Minimized {
            self.uncover(active);
        }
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
            self.hide_strip("no room");
            return;
        };
        let tabs = self.group.tabs();
        let view = View {
            tabs: tabs.iter().map(|w| (*w, titlebar::title(*w))).collect(),
            active: tabs.iter().position(|w| *w == active).unwrap_or(0),
            dpi,
        };
        let event = if self.strip.show(area, &view, active) {
            "strip lifted over"
        } else {
            "strip on"
        };
        self.history.note(event, active.0);
    }

    fn hide_strip(&mut self, why: &'static str) {
        self.strip.hide();
        self.history.note(why, 0);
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
