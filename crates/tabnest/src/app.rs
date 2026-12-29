//! Runs the tabs. The windows that are open at the start share one strip, and a tab can get a window
//! with a strip of its own.

use crate::session::Session;
use std::collections::{HashMap, VecDeque};
use std::io;
use std::ops::ControlFlow;
use std::path::Path;
use std::sync::mpsc::{self, Receiver};
use std::time::{Duration, Instant};
use tabnest_core::cross::{Cross, closing_too};
use tabnest_core::emoji::Emoji;
use tabnest_core::explorer::{Change, Location, Signal, Tracker, WindowId};
use tabnest_core::group::{Closed, Group};
use tabnest_core::history::History;
use tabnest_core::layout::{self, Area, Place, Shown};
use tabnest_core::recovery::Identity;
use tabnest_core::reopen::Reopen;
use tabnest_core::settings::Settings;
use tabnest_win::cover::Cover;
use tabnest_win::emoji_box::{Answer, EmojiBox};
use tabnest_win::events::Watcher;
use tabnest_win::explorer::{Places, ask_for_folder, is_explorer};
use tabnest_win::ghost::Ghost;
use tabnest_win::launch;
use tabnest_win::startup::{Startup, Status};
use tabnest_win::strip::{Ask, Label, Strip, View};
use tabnest_win::tabs;
use tabnest_win::titlebar::{self, State};
use tabnest_win::tray::{self, Choice, Tray};

/// How often to check on the guard and the strip when nothing else happens.
const IDLE: Duration = Duration::from_millis(500);

/// How long a tab may take to reach the size of the one it replaces.
const CATCH_UP: Duration = Duration::from_millis(250);
/// How long Explorer needs to draw a window that was just maximized. It is grey until then.
const DRAWING: Duration = Duration::from_millis(100);
/// After minimizing, Windows gives the focus to the next window, which can be one of our tabs.
const MINIMIZING: Duration = Duration::from_millis(500);

/// How long a new window may take to say which folder it shows. It stays on its own after that.
const OPENING: Duration = Duration::from_secs(3);
/// How long a new tab may take to reach the group before the group goes to it instead.
const ARRIVING: Duration = Duration::from_secs(1);
/// How long the other tabs get to close after a click on the window's own ×. What is still open then is
/// shown again.
const CLOSING: Duration = Duration::from_secs(1);
/// How long to keep an eye on a tab that has just moved out.
const SETTLING: Duration = Duration::from_secs(1);
/// How often to look for that answer. Only used while a window is opening or has just moved out.
const SOON: Duration = Duration::from_millis(5);

/// How long a window must rest before the hidden tabs line up with it again. Following every step of a drag
/// made them trail behind it by hundreds of pixels, and slowed it down.
const STEADY: Duration = Duration::from_millis(300);
/// How often to look for that.
const WHILE_CHANGING: Duration = Duration::from_millis(50);

/// How far below the screen hidden tabs wait, so that not even a shadow shows.
const BELOW: i32 = 100;

/// How far outside its own strip a dragged tab still counts as inside, at 100% scale.
const NEAR: i32 = 20;

/// What the program and the desktop tests do differently.
pub struct Setup<'a> {
    /// Where the recovery record and the settings are.
    pub folder: &'a Path,
    /// By which other copies find this one.
    pub name: &'a str,
    /// The folder windows that are open now. The first becomes the active tab.
    pub open_folders: &'a dyn Fn() -> Vec<WindowId>,
    /// Opens the window for a new tab.
    pub open_new: &'a dyn Fn() -> io::Result<()>,
    pub startup: Startup,
}

/// Groups the folders that are open, if any, and every folder opened later. Runs until the user quits,
/// also while no folder is open.
///
/// `history` holds the last events, to explain it if something goes wrong.
///
/// # Errors
/// If another copy is running, or a strip or the guard can't be made.
pub fn run(setup: &Setup, history: &mut History) -> io::Result<()> {
    let watcher = Watcher::start().map_err(io::Error::other)?;
    let session = Session::start(setup.folder)?;
    let mut app = App {
        care: Care {
            session,
            history,
            calm: false,
            emoji: HashMap::new(),
            reopen: Reopen::default(),
        },
        places: Places::watch(),
        returning: Returning::default(),
        asking: None,
        cross: Cross::default(),
        bars: vec![Bar::new(Group::default())?],
        opening: HashMap::new(),
        moved: None,
        drag: None,
        wanted: None,
        paused: false,
        settings: Settings::load(setup.folder),
        tray: Tray::create(setup.name).map_err(io::Error::other)?,
        setup,
    };
    let mut tracker = Tracker::default();
    let (answers, answered) = mpsc::channel();
    app.group_open_folders(&mut tracker);
    app.tray.show(false);
    let mut updated = Instant::now();
    let mut new_taskbar = false;
    loop {
        // Everything heard is handled first and drawn once, so a fast drag can't pile up work.
        let mut stale = false;
        let changing = app.is_changing();
        let heard = watcher.wait(app.patience(changing));
        if heard.iter().any(|(_, signal)| *signal == Signal::Focused) {
            // First, so another program gets its keys back as soon as it has the focus.
            app.claim_shortcuts();
        }
        app.learn_places();
        for (window, signal) in heard {
            app.note(window, signal);
            // Any program getting the focus can change what a strip should lie in front of.
            stale |= signal == Signal::Focused;
            if let Some(change) = tracker.handle(window, signal, || is_explorer(window)) {
                stale = true;
                if change == Change::Opened && !app.paused {
                    app.receive(window);
                    ask_for_folder(window, OPENING, answers.clone());
                }
                app.handle(window, change)?;
            }
        }
        for (window, folder) in answered.try_iter() {
            app.identify(window, folder)?;
            stale = true;
        }
        for (strip, ask) in app.asks() {
            if let Ask::Drag(window, x, y) = ask {
                // Nothing but a label and a line changes until the button is let go.
                app.drag(window, x, y);
                continue;
            }
            let ask = match ask {
                Ask::Menu(tab, x, y) => app.bar(strip).and_then(|bar| bar.strip.menu(tab, x, y)),
                other => Some(other),
            };
            // The menu may have been open for a while.
            stale = true;
            let Some(ask) = ask else { continue };
            if ask == Ask::Stop {
                app.care.history.note("asked to stop", 0);
                return Ok(());
            }
            app.answer(strip, ask);
        }
        stale |= app.hear_emoji();
        for ask in app.tray.asks() {
            stale = true;
            if app.answer_tray(ask, &mut tracker).is_break() {
                app.care.history.note("asked to stop", 0);
                return Ok(());
            }
        }
        app.watch_moved();
        app.bring_back();
        new_taskbar |= app.hears_new_taskbar();
        if new_taskbar && app.care.session.reconnect_taskbar().is_ok() {
            // A new taskbar gives every window a button again.
            new_taskbar = false;
            app.settle_all();
        }
        app.care.session.keep_guard_running()?;
        // Windows doesn't report when only the order of windows changes, so also look now and then.
        if stale || changing || updated.elapsed() >= IDLE {
            app.care.calm = !stale && !changing && app.opening.is_empty();
            for bar in &mut app.bars {
                bar.update(&mut app.care);
            }
            app.claim_shortcuts();
            if app.paused {
                app.care.session.retry_release();
            }
            app.tray.show(app.paused);
            updated = Instant::now();
        }
    }
}

/// What every strip shares.
struct Care<'a> {
    session: Session,
    history: &'a mut History,
    /// Nothing is happening, so there is time to ask Explorer things.
    calm: bool,
    /// The tabs that show an emoji instead of their name. Kept in memory only, until the tab closes.
    emoji: HashMap<WindowId, Emoji>,
    /// Where the tabs are and were. Kept in memory only.
    reopen: Reopen,
}

impl Care<'_> {
    /// Which of these tabs show only an emoji.
    fn with_emoji(&self, tabs: &[WindowId]) -> Vec<bool> {
        tabs.iter().map(|w| self.emoji.contains_key(w)).collect()
    }

    fn label(&self, window: WindowId) -> Label {
        Label {
            window,
            name: titlebar::title(window),
            emoji: self.emoji.get(&window).cloned(),
        }
    }

    /// Asks a tab to close, because the user asked for that. Returns false if it is gone already.
    fn ask_to_close(&self, window: WindowId) -> bool {
        self.session.find(window).is_some_and(|i| tabs::close(&i))
    }

    fn focus(&self, window: WindowId) {
        if titlebar::state(window) == Some(State::Minimized) {
            return;
        }
        // Refused only if the user has just clicked elsewhere, and then their click should win.
        let _ = self.session.find(window).is_some_and(|i| tabs::focus(&i));
    }
}

/// Closed tabs on their way back.
#[derive(Default)]
struct Returning {
    /// One at a time, so that they keep their order.
    places: VecDeque<Location>,
    /// Hears that the last one can't be opened.
    failed: Option<Receiver<()>>,
}

struct App<'a> {
    care: Care<'a>,
    /// Finds out where the tabs are.
    places: Places,
    returning: Returning,
    /// The one used last comes first. Never empty: without tabs, one hidden strip stays to hear about a
    /// new taskbar and to get the next folder.
    bars: Vec<Bar>,
    /// New tabs that Explorer hasn't told us about yet, and the tab that was active before each.
    opening: HashMap<WindowId, Option<WindowId>>,
    /// The last tab that moved to another window, and when.
    moved: Option<(Identity, Instant)>,
    /// The tab being dragged, and the label that follows the pointer.
    drag: Option<(WindowId, Option<Ghost>)>,
    /// The box that asks for a tab's emoji, while it is open.
    asking: Option<(WindowId, EmojiBox)>,
    /// Which window's own × was pressed last.
    cross: Cross,
    /// When a new tab was last asked for, until its window opens.
    wanted: Option<Instant>,
    /// Every folder is a normal window, and stays one.
    paused: bool,
    settings: Settings,
    tray: Tray,
    setup: &'a Setup<'a>,
}

impl App<'_> {
    fn note(&mut self, window: WindowId, signal: Signal) {
        match signal {
            Signal::OnCross => {
                self.cross.press(window, Instant::now());
                if self.home(window).is_some() {
                    // The last chance to ask where its tabs are.
                    self.places.refresh();
                }
            }
            Signal::BesideCross => self.cross.let_go_beside(window, Instant::now()),
            Signal::Focused => self.care.history.note("focused", window.0),
            _ => {}
        }
    }

    /// Remembers where the tabs are, because a closed window can't be asked any more.
    fn learn_places(&mut self) {
        for (window, place) in self.places.found() {
            if self.bars.iter().any(|bar| bar.group.contains(window)) {
                self.care.reopen.learn(window, place);
            }
        }
    }

    /// Explorer has said which folder a new window shows, or that it shows none.
    fn identify(&mut self, window: WindowId, folder: Option<Location>) -> io::Result<()> {
        let before = self.opening.remove(&window);
        match (folder, before) {
            (Some(place), _) if self.home(window).is_some() => {
                self.care.reopen.learn(window, place);
            }
            (None, Some(before)) => self.send_back(window, before)?,
            _ => {}
        }
        Ok(())
    }

    /// Opens the next closed tab again, once the one before has arrived or can't be opened.
    fn bring_back(&mut self) {
        let failed = self.returning.failed.as_ref();
        if failed.is_some_and(|failed| failed.try_recv().is_ok()) {
            self.care.history.note("reopening failed", 0);
            self.returning.failed = None;
            self.wanted = None;
        }
        if self.returning.places.is_empty()
            || self.wanted.is_some_and(|when| when.elapsed() < OPENING)
        {
            return;
        }
        if let Some(place) = self.returning.places.pop_front() {
            let (failed, heard) = mpsc::channel();
            launch::reopen(place, failed);
            self.returning.failed = Some(heard);
            self.wanted = Some(Instant::now());
            self.care.history.note("reopening", 0);
        }
    }

    /// Whether hidden tabs still have to line up after a move or resize.
    fn is_changing(&self) -> bool {
        self.bars.iter().any(|bar| bar.changed.is_some())
    }

    /// How long to wait for something to happen.
    fn patience(&self, changing: bool) -> Duration {
        if !self.opening.is_empty() || self.moved.is_some() {
            SOON
        } else if changing || !self.returning.places.is_empty() {
            WHILE_CHANGING
        } else {
            IDLE
        }
    }

    /// Makes tabs of the folders that are open, in one window.
    fn group_open_folders(&mut self, tracker: &mut Tracker) {
        let mut windows = (self.setup.open_folders)();
        // One that has just closed, or can't be recorded, isn't touched.
        windows.retain(|window| self.care.session.adopt(*window).is_ok());
        if let Some(bar) = self.bars.first_mut() {
            bar.group = Group::new(&windows);
        }
        self.settle_all();
        tracker.learn(windows);
        self.places.refresh();
    }

    /// Makes every tab a normal window again, as it was before.
    fn pause(&mut self) {
        self.end_drag();
        self.asking = None;
        self.opening.clear();
        self.moved = None;
        self.wanted = None;
        self.returning = Returning::default();
        self.bars.truncate(1);
        for bar in &mut self.bars {
            bar.group = Group::default();
            bar.arriving = None;
            // Hides the strip, and gives the shortcuts back at the next look.
            bar.update(&mut self.care);
        }
        if self.care.session.release_all() {
            self.care.history.note("paused", 0);
        } else {
            self.care.history.note("paused badly", 0);
            self.tray.say(
                "Some folders may miss their taskbar button for a moment. TabNest keeps trying.",
            );
        }
        self.paused = true;
    }

    /// Does what was asked for at the icon. `Break` means quit.
    fn answer_tray(&mut self, ask: tray::Ask, tracker: &mut Tracker) -> ControlFlow<()> {
        let (x, y) = match ask {
            tray::Ask::Menu(x, y) => (x, y),
            tray::Ask::Hello => {
                self.tray
                    .say("TabNest is already running. Click this icon for its menu.");
                return ControlFlow::Continue(());
            }
            tray::Ask::Quit => return ControlFlow::Break(()),
        };
        let state = tray::State {
            open_as_tabs: self.settings.open_as_tabs,
            starts_with_windows: self.setup.startup.status() == Status::On,
            paused: self.paused,
        };
        match self.tray.menu(state, x, y) {
            None => {}
            Some(Choice::Quit) => return ControlFlow::Break(()),
            Some(Choice::Pause) if self.paused => {
                self.care.history.note("resumed", 0);
                self.paused = false;
                self.group_open_folders(tracker);
            }
            Some(Choice::Pause) => self.pause(),
            Some(Choice::OpenAsTabs) => {
                self.settings.open_as_tabs = !self.settings.open_as_tabs;
                if self.settings.save(self.setup.folder).is_err() {
                    self.tray
                        .say("This setting couldn't be saved. It lasts until TabNest stops.");
                }
            }
            Some(Choice::StartWithWindows) => self.change_startup(),
        }
        ControlFlow::Continue(())
    }

    /// Whether Explorer has restarted. Its new taskbar has no icon of ours yet.
    fn hears_new_taskbar(&mut self) -> bool {
        let new = self
            .bars
            .iter()
            .fold(false, |new, bar| bar.strip.taskbar_is_new() | new);
        if new {
            self.tray.lost();
        }
        new
    }

    fn change_startup(&self) {
        let startup = &self.setup.startup;
        let changed = match startup.status() {
            Status::On => startup.set(false),
            Status::Off => startup.set(true),
            Status::SwitchedOff => Ok(()),
        };
        if changed.is_err() {
            self.tray.say("Windows didn't let TabNest change this.");
        } else if startup.status() == Status::SwitchedOff {
            // Asked again, because an old note can still be there. It was the user's own choice, in a place
            // that belongs to Windows.
            self.tray
                .say("Task Manager has switched this off. Turn TabNest on there, under Startup.");
        }
    }

    /// The strip with this window number.
    fn bar(&self, strip: WindowId) -> Option<&Bar> {
        self.bars.iter().find(|bar| bar.strip.id() == strip)
    }

    /// Marks one strip as the one used last, and returns it.
    fn use_bar(&mut self, wanted: impl Fn(&Bar) -> bool) -> Option<&mut Bar> {
        let index = self.bars.iter().position(wanted)?;
        let bar = self.bars.remove(index);
        self.bars.insert(0, bar);
        self.bars.first_mut()
    }

    /// The strip that has this window as a tab.
    fn home(&mut self, window: WindowId) -> Option<&mut Bar> {
        self.bars.iter_mut().find(|bar| bar.group.contains(window))
    }

    /// Removes strips without tabs, but keeps one.
    fn tidy(&mut self) {
        if self.bars.iter().any(|bar| bar.group.active().is_some()) {
            self.bars.retain(|bar| bar.group.active().is_some());
        } else {
            self.bars.truncate(1);
        }
    }

    fn settle_all(&mut self) {
        for bar in &mut self.bars {
            bar.settle(&mut self.care);
        }
    }

    /// What the user asked for since the last call, and on which strip.
    fn asks(&self) -> Vec<(WindowId, Ask)> {
        let asks = |bar: &Bar| {
            let strip = bar.strip.id();
            bar.strip.asks().into_iter().map(move |ask| (strip, ask))
        };
        self.bars.iter().flat_map(asks).collect()
    }

    fn handle(&mut self, window: WindowId, change: Change) -> io::Result<()> {
        // Before anything about a closed window is forgotten.
        let unknown: Vec<_> = self.opening.keys().copied().collect();
        match change {
            Change::Closed => {
                self.care.history.note("closed", window.0);
                self.opening.remove(&window);
                self.care.emoji.remove(&window);
                self.asking.take_if(|(tab, _)| *tab == window);
                let now = Instant::now();
                if self.drag.as_ref().is_some_and(|(tab, _)| *tab == window) {
                    self.end_drag();
                }
                let Some(index) = self.bars.iter().position(|b| b.group.contains(window)) else {
                    self.care.reopen.forget(window);
                    return self.care.session.forget(window);
                };
                if let Some(bar) = self.bars.get_mut(index) {
                    if self.cross.closed(window, now) {
                        bar.close_others(&mut self.care, window, &unknown);
                    }
                    self.care.reopen.closed(window, now);
                    let closed = bar.group.close(window);
                    if bar.closing.is_some() {
                        self.care.session.forget(window)?;
                        self.tidy();
                        return Ok(());
                    }
                    if let Closed::Next(next) = closed {
                        // Still known here, so the next tab can take over how it was shown.
                        bar.match_state(&mut self.care, next, window, tabs::place_behind);
                        self.care.focus(next);
                    }
                    self.care.session.forget(window)?;
                    if closed != Closed::Quiet {
                        bar.settle(&mut self.care);
                    }
                }
                self.tidy();
            }
            // Chosen in Alt+Tab, for example, or by Windows because the active tab closed.
            Change::Focused => {
                let care = &mut self.care;
                let Some(bar) = self.bars.iter_mut().find(|b| b.group.contains(window)) else {
                    return Ok(());
                };
                let Some(old) = bar.group.active() else {
                    return Ok(());
                };
                if window != old && bar.is_minimizing(care, old) {
                    // Windows chose this tab, not the user. The whole group goes down.
                    return Ok(());
                }
                // A closing window is hidden first, and Windows then gives the focus to the next one.
                if window != old
                    && !titlebar::is_shown(old)
                    && self.cross.closed(old, Instant::now())
                {
                    bar.close_others(care, old, &unknown);
                }
                if bar.closing.is_some() {
                    bar.group.activate(window);
                    return Ok(());
                }
                let window = bar.next_after(care, old, window);
                if bar.group.activate(window) {
                    bar.match_state(care, window, old, tabs::place_behind);
                    bar.settle(care);
                }
                self.use_bar(|bar| bar.group.contains(window));
            }
            Change::Renamed if self.home(window).is_some() => self.places.refresh(),
            Change::Opened | Change::Moved | Change::Renamed => {}
        }
        Ok(())
    }

    /// Does what the user asked for on a strip or with a shortcut.
    fn answer(&mut self, strip: WindowId, ask: Ask) {
        // A new tab belongs to the strip it was asked for on.
        if self.use_bar(|bar| bar.strip.id() == strip).is_none() {
            return;
        }
        let care = &mut self.care;
        let Some(bar) = self.bars.first_mut() else {
            return;
        };
        match ask {
            Ask::Show(window) => bar.switch_to(care, window),
            Ask::Pick(pick) => {
                if let Some(window) = bar.group.pick(pick) {
                    bar.switch_to(care, window);
                }
            }
            Ask::Close(window) if bar.group.contains(window) => {
                // The last chance to ask where it is.
                self.places.refresh();
                // The neighbour comes first, so nothing else shows in between.
                if bar.group.active() == Some(window)
                    && let Some(next) = bar.group.successor()
                {
                    bar.switch_to(care, next);
                }
                self.cross.forget(window);
                // It stays a tab until it has really closed, because it may ask something first.
                let asked = care.ask_to_close(window);
                let event = if asked {
                    "asked to close"
                } else {
                    "already gone"
                };
                care.history.note(event, window.0);
            }
            Ask::New => {
                let opened = (self.setup.open_new)().is_ok();
                self.wanted = opened.then(Instant::now);
                let event = if opened { "new tab" } else { "new tab failed" };
                care.history.note(event, 0);
            }
            Ask::Reopen => {
                let places = care.reopen.take_last();
                self.returning.places.extend(places);
            }
            Ask::MoveOut(window) => self.move_out(window),
            Ask::ChooseEmoji(window) => self.ask_for_emoji(window),
            Ask::RemoveEmoji(window) => drop(care.emoji.remove(&window)),
            Ask::Drop(window, x, y) => self.drop_tab(window, x, y),
            Ask::CancelDrag => self.end_drag(),
            Ask::Close(_) | Ask::Menu(..) | Ask::Stop | Ask::Drag(..) => {}
        }
    }

    /// Opens the box that asks for an emoji, below the tab.
    fn ask_for_emoji(&mut self, window: WindowId) {
        // First, because there is never more than one.
        self.asking = None;
        let Some(bar) = self.bars.iter().find(|bar| bar.group.contains(window)) else {
            return;
        };
        let now = self.care.emoji.get(&window);
        let dpi = titlebar::dpi(bar.strip.id());
        let below = bar.strip.below(window);
        self.asking = below
            .and_then(|(x, y)| EmojiBox::open(x, y, dpi, now).ok())
            .map(|open| (window, open));
        if self.asking.is_none()
            && let Some(active) = bar.group.active()
        {
            // The menu had the focus, so something has to get it.
            self.care.focus(active);
        }
    }

    /// Does what the user chose in the box, and closes it. Returns whether they did.
    fn hear_emoji(&mut self) -> bool {
        let Some(answer) = self.asking.as_ref().and_then(|(_, open)| open.answer()) else {
            return false;
        };
        let Some((window, open)) = self.asking.take() else {
            return false;
        };
        // Before the box goes, so that Windows doesn't choose another window.
        let home = self.bars.iter().find(|bar| bar.group.contains(window));
        if answer != Answer::Left
            && let Some(active) = home.and_then(|bar| bar.group.active())
        {
            self.care.focus(active);
        }
        drop(open);
        if let Answer::Chosen(emoji) = answer {
            self.care.emoji.insert(window, emoji);
        }
        true
    }

    /// Shows where a dragged tab would land.
    fn drag(&mut self, window: WindowId, x: i32, y: i32) {
        if self.drag.as_ref().is_none_or(|(tab, _)| *tab != window) {
            self.care.history.note("dragging", window.0);
            let label = Ghost::new(&titlebar::title(window), titlebar::dpi(window));
            self.drag = Some((window, label.ok()));
        }
        if let Some((_, Some(label))) = &self.drag {
            label.follow(x, y);
        }
        let landing = self.landing(window, x, y);
        for bar in &self.bars {
            let line = landing.filter(|landing| {
                let stays =
                    bar.group.contains(window) && !bar.group.would_shift(window, landing.index);
                landing.strip == bar.strip.id() && !stays
            });
            bar.strip.mark(line.map(|landing| landing.line));
        }
    }

    fn end_drag(&mut self) {
        self.drag = None;
        for bar in &self.bars {
            bar.strip.mark(None);
        }
    }

    /// Where a tab lands if it is dropped here. `None` means outside every strip.
    fn landing(&self, window: WindowId, x: i32, y: i32) -> Option<Landing> {
        let under = titlebar::window_at(x, y);
        let bar = self.bar(under).or_else(|| {
            // Its own strip reaches a little further, so a tab doesn't fall out by accident.
            let home = self.bars.iter().find(|bar| bar.group.contains(window))?;
            let area = home.area()?;
            let near = layout::scaled(NEAR, titlebar::dpi(home.strip.id()));
            let inside =
                |at: i32, start: i32, size: i32| (start - near..start + size + near).contains(&at);
            let inside = inside(x, area.left, area.width) && inside(y, area.top, area.height);
            inside.then_some(home)
        })?;
        let area = bar.area()?;
        let tabs = bar.group.tabs();
        let active = tabs.iter().position(|w| Some(*w) == bar.group.active())?;
        let dpi = titlebar::dpi(bar.group.active()?);
        let emoji = self.care.with_emoji(tabs);
        let (index, line) = layout::landing(x - area.left, area.width, &emoji, active, dpi);
        Some(Landing {
            strip: bar.strip.id(),
            index,
            line,
        })
    }

    fn drop_tab(&mut self, window: WindowId, x: i32, y: i32) {
        self.end_drag();
        let landing = self.landing(window, x, y);
        // It may have closed during the drag.
        let Some(home) = self.home(window) else {
            return;
        };
        match landing {
            Some(landing) if landing.strip == home.strip.id() => {
                home.group.shift(window, landing.index);
                self.care.history.note("reordered", window.0);
            }
            Some(landing) => self.join(window, landing.strip, landing.index),
            None => self.drop_outside(window, x, y),
        }
    }

    /// Gives a dropped tab its own window, with the strip about where the pointer is. A tab that is
    /// alone takes its window along.
    fn drop_outside(&mut self, window: WindowId, x: i32, y: i32) {
        let Some(home) = self.home(window) else {
            return;
        };
        let alone = home.group.tabs().len() == 1;
        let space = home.space.and_then(|(_, _, space)| space);
        let size = home.group.active().and_then(tabs::place);
        let (Some(size), Some(room)) = (size, titlebar::room_at(x, y)) else {
            return;
        };
        let grip = space.map_or((100, 15), |s| (s.left + 40, s.top + s.height / 2));
        let area = Area {
            left: x - grip.0,
            top: y - grip.1,
            ..size.area
        };
        let area = layout::fit(area, room);
        if !alone {
            self.separate(window, area);
        } else if let Some(tab) = self.care.session.find(window) {
            let to = Place {
                shown: Shown::Normal,
                area,
            };
            let moved = self.care.session.move_out(&tab, to).is_ok();
            let event = if moved { "moved" } else { "moved badly" };
            self.care.history.note(event, window.0);
            self.finish_move(tab, State::Normal(area), None);
        }
    }

    /// Moves a tab to another strip, in front of the tab at `index` there.
    fn join(&mut self, window: WindowId, strip: WindowId, index: usize) {
        let care = &mut self.care;
        let (mut from, mut to) = (None, None);
        for bar in &mut self.bars {
            if bar.group.contains(window) {
                from = Some(bar);
            } else if bar.strip.id() == strip {
                to = Some(bar);
            }
        }
        let (Some(from), Some(to), Some(tab)) = (from, to, care.session.find(window)) else {
            return;
        };
        let Some(old) = to.group.active() else {
            return;
        };
        self.opening.remove(&window);
        if let Closed::Next(next) = from.group.hand_over(window, &mut to.group, index) {
            from.match_state(care, next, window, tabs::place_behind);
        }
        care.history.note("joined", window.0);
        to.match_state(care, window, old, tabs::place_at);
        from.settle(care);
        let (left, there) = (from.group.active(), titlebar::state(old));
        self.tidy();
        self.use_bar(|bar| bar.group.contains(window));
        if let Some(there) = there {
            self.finish_move(tab, there, left);
        }
    }

    /// Gives a tab a window of its own, where it was before it became a tab.
    fn move_out(&mut self, window: WindowId) {
        let before = self.care.session.old_place(window);
        let group = self.home(window).and_then(|bar| bar.group.active());
        if let (Some(before), Some(group)) = (before, group.and_then(tabs::place)) {
            let area = layout::own_place(before.area, group.area, titlebar::dpi(window));
            self.separate(window, area);
        } else if let Some(active) = self.bars.first().and_then(|bar| bar.group.active()) {
            // The menu had the focus, so something has to get it.
            self.care.focus(active);
        }
    }

    /// Gives a tab a window with a strip of its own at `area`, in front of the others. It is known
    /// already, so it doesn't become a tab a second time.
    fn separate(&mut self, window: WindowId, area: Area) {
        let care = &mut self.care;
        let home = self.bars.iter_mut().find(|b| b.group.contains(window));
        let (Some(home), Some(tab)) = (home, care.session.find(window)) else {
            return;
        };
        // Made first, so that nothing has changed yet if it fails.
        let Ok(mut own) = Bar::new(Group::default()) else {
            care.history.note("no second strip", window.0);
            care.focus(window);
            return;
        };
        own.space = home.space;
        self.opening.remove(&window);
        if let Closed::Next(next) = home.group.hand_over(window, &mut own.group, 0) {
            home.match_state(care, next, window, tabs::place_behind);
        }
        // At its normal size, because a maximized one would hide the tabs.
        let to = Place {
            shown: Shown::Normal,
            area,
        };
        let moved = care.session.move_out(&tab, to).is_ok();
        let event = if moved {
            "moved out"
        } else {
            "moved out badly"
        };
        care.history.note(event, window.0);
        home.settle(care);
        let active = home.group.active();
        self.bars.insert(0, own);
        self.tidy();
        self.finish_move(tab, State::Normal(area), active);
    }

    /// Gives a tab that has moved to another window the focus, once it and the one that took over its
    /// old place are both there.
    ///
    /// Explorer gives a window the focus when it maximizes it, and drops the focus of a window it is
    /// still restoring. Either could undo the focus we are about to give.
    fn finish_move(&mut self, moved: Identity, there: State, other: Option<WindowId>) {
        let start = Instant::now();
        while titlebar::state(moved.window) != Some(there) && start.elapsed() < CATCH_UP {
            std::thread::sleep(Duration::from_millis(2));
        }
        let other = other.and_then(|w| self.care.session.find(w));
        for window in other.iter().chain([&moved]) {
            tabs::wait_until_done(window, CATCH_UP);
        }
        // Refused only if the user has just clicked elsewhere, and then their click should win.
        let _ = tabs::focus(&moved);
        if let Some(bar) = self
            .bars
            .iter_mut()
            .find(|b| b.group.contains(moved.window))
        {
            bar.settle(&mut self.care);
        }
        self.moved = Some((moved, Instant::now()));
    }

    /// For a moment after a tab moved, makes sure that it gets the focus and isn't left behind other
    /// tabs. While Explorer is still restoring the window, the focus can fall back to a strip.
    fn watch_moved(&mut self) {
        let Some((tab, since)) = &self.moved else {
            return;
        };
        if since.elapsed() > SETTLING {
            self.moved = None;
            return;
        }
        if self.bars.iter().any(|bar| bar.strip.has_focus()) {
            self.care.history.note("strip had the focus", tab.window.0);
            let _ = tabs::focus(tab);
        }
        let covered = || {
            let mut above = tabs::in_front_of(tab.window).into_iter();
            above.any(|w| self.bars.iter().any(|bar| bar.group.contains(w)))
        };
        if titlebar::in_front() == tab.window && covered() {
            self.care.history.note("moved tab covered", tab.window.0);
            tabs::raise(tab);
        }
    }

    /// The shortcuts belong to a strip only while one of its tabs has the focus.
    fn claim_shortcuts(&mut self) {
        let front = titlebar::in_front();
        // Given back first, because two strips can't claim the same one.
        for wanted in [false, true] {
            for bar in &mut self.bars {
                if bar.group.contains(front) == wanted {
                    bar.strip.claim_shortcuts(wanted);
                }
            }
        }
    }

    /// Makes a new window the last and active tab of the strip used last, at once. Explorer takes about
    /// 200 ms to say what it shows, and nearly always it is a folder. If not, `send_back` undoes this.
    ///
    /// If opened folders shouldn't become tabs, it gets a strip of its own instead, so that **+** works
    /// there. Only a new tab that was asked for still joins the others.
    fn receive(&mut self, window: WindowId) {
        let known = self.home(window).is_some();
        let wanted = self.wanted.take();
        let joins =
            self.settings.open_as_tabs || wanted.is_some_and(|when| when.elapsed() < OPENING);
        let in_use = |bar: &Bar| bar.group.active().is_some();
        if !known && !joins && self.bars.first().is_some_and(in_use) {
            let Ok(own) = Bar::new(Group::default()) else {
                self.care.history.note("no second strip", window.0);
                return;
            };
            self.bars.insert(0, own);
        }
        let care = &mut self.care;
        let Some(bar) = self.bars.first_mut().filter(|_| !known) else {
            return;
        };
        // If it can't be recorded it isn't touched, and stays a normal window.
        if care.session.adopt(window).is_err() {
            self.tidy();
            return;
        }
        care.history.note("opened", window.0);
        bar.closing = None;
        let old = bar.group.active();
        self.opening.insert(window, old);
        bar.group.open(window);
        let Some(old) = old else {
            bar.settle(care);
            return;
        };
        // It must not go behind the old tab even for a moment, so its order stays as it is.
        let model = bar.model(old);
        bar.arriving = bar
            .request_state(care, window, model, tabs::place_at)
            .map(|wanted| Arriving {
                window,
                wanted,
                model,
                since: Instant::now(),
            });
        if let (Some(old), Some(new)) = (care.session.find(old), care.session.find(window)) {
            // A folder opened without the focus starts behind the old tab.
            tabs::put_behind(&old, &new);
        }
        care.focus(window);
        bar.uncover(care, window);
        bar.settle(care);
    }

    /// Undoes `receive` for a window that isn't a folder.
    fn send_back(&mut self, window: WindowId, before: Option<WindowId>) -> io::Result<()> {
        self.care.history.note("not a folder", window.0);
        let care = &mut self.care;
        if let Some(bar) = self.bars.iter_mut().find(|b| b.group.contains(window)) {
            let closed = bar.group.close(window);
            care.session.release(window)?;
            if closed != Closed::Quiet {
                // The window keeps the focus: the user just opened it.
                if let Some(before) = before {
                    bar.group.activate(before);
                }
                bar.settle(care);
            }
        }
        self.tidy();
        Ok(())
    }
}

/// Where a dragged tab would go.
#[derive(Clone, Copy)]
struct Landing {
    strip: WindowId,
    /// In front of the tab at this position, or at the end.
    index: usize,
    /// Where the line goes, from the strip's left edge.
    line: i32,
}

/// One strip and its tabs.
struct Bar {
    strip: Strip,
    group: Group,
    /// The active window's free title space, and the state it was measured in.
    space: Option<(WindowId, State, Option<Area>)>,
    /// The state the other tabs last followed.
    followed: Option<(WindowId, State)>,
    /// When the active window last moved or changed its size, until the others line up with it again.
    changed: Option<Instant>,
    /// When the group was last minimized.
    minimized: Option<Instant>,
    /// When the window's own × was clicked, while the other tabs are closing too.
    closing: Option<Instant>,
    arriving: Option<Arriving>,
}

/// A new tab on its way to the group.
#[derive(Clone, Copy)]
struct Arriving {
    window: WindowId,
    /// The state it will have there.
    wanted: State,
    /// The tab it gets that from.
    model: WindowId,
    since: Instant,
}

impl Arriving {
    fn is_on_its_way(&self, state: Option<State>) -> bool {
        state != Some(self.wanted) && self.since.elapsed() < ARRIVING
    }
}

impl Bar {
    fn new(group: Group) -> io::Result<Self> {
        Ok(Self {
            strip: Strip::create().map_err(io::Error::other)?,
            group,
            space: None,
            followed: None,
            changed: None,
            minimized: None,
            closing: None,
            arriving: None,
        })
    }

    /// Where the strip is on the screen.
    fn area(&self) -> Option<Area> {
        match titlebar::state(self.strip.id())? {
            State::Normal(area) => Some(area),
            State::Maximized(_) | State::Minimized => None,
        }
    }

    /// If the active tab is closing, Windows gives the focus to the tab used last. The right neighbour
    /// gets it instead, if Windows lets us.
    fn next_after(&self, care: &Care, old: WindowId, chosen: WindowId) -> WindowId {
        let next = self.group.successor().and_then(|n| care.session.find(n));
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

    /// Asks every tab but `clicked` to close, because the user clicked the window's own ×. A tab that
    /// doesn't close, because it asks something first, is shown again after `CLOSING`.
    fn close_others(&mut self, care: &mut Care, clicked: WindowId, unknown: &[WindowId]) {
        let others = closing_too(clicked, self.group.tabs(), unknown);
        if others.is_empty() {
            return;
        }
        care.reopen
            .close_together(self.group.tabs(), Instant::now());
        for other in &others {
            if self.changed.is_some() {
                // It may still wait below the screen, and must not stay there.
                let _ = self.request_state(care, *other, clicked, tabs::place_behind);
            }
            if care.ask_to_close(*other) {
                care.history.note("asked to close too", other.0);
                self.closing = Some(Instant::now());
            }
        }
    }

    /// Whether the other tabs are still closing. Nothing is shown or lined up then.
    fn is_closing(&mut self, care: &mut Care) -> bool {
        let Some(since) = self.closing else {
            return false;
        };
        if self.group.active().is_some() && since.elapsed() < CLOSING {
            self.hide_strip(care, "closing");
            return true;
        }
        self.closing = None;
        false
    }

    /// Whether the active tab is still on its way to the group. Until it is there, nothing may line
    /// up with it, or the whole group would jump to where it opened.
    fn is_arriving(&mut self, active: WindowId, state: State) -> bool {
        let waiting = self
            .arriving
            .is_some_and(|new| new.window == active && new.is_on_its_way(Some(state)));
        if !waiting {
            self.arriving = None;
        }
        waiting
    }

    /// The tab whose size and place count. While a new tab is on its way, its own are still those that it
    /// opened with.
    fn model(&self, old: WindowId) -> WindowId {
        self.arriving
            .filter(|new| new.window == old && new.is_on_its_way(titlebar::state(old)))
            .map_or(old, |new| new.model)
    }

    fn is_minimizing(&mut self, care: &mut Care, active: WindowId) -> bool {
        if titlebar::state(active) != Some(State::Minimized) {
            return false;
        }
        let known = matches!(self.followed, Some((w, State::Minimized)) if w == active);
        if !known {
            self.update(care);
        }
        self.minimized
            .is_some_and(|when| when.elapsed() < MINIMIZING)
    }

    fn switch_to(&mut self, care: &mut Care, window: WindowId) {
        care.history.note("switched to", window.0);
        let old = self.group.active();
        if let Some(old) = old
            && self.group.activate(window)
        {
            self.match_state(care, window, old, tabs::place_behind);
            care.focus(window);
            self.settle(care);
        } else {
            care.focus(window);
        }
    }

    /// Gives a tab that takes over the size and place of the one before it, and waits for it, so
    /// the others never line up with where it used to be.
    fn match_state(
        &self,
        care: &mut Care,
        new: WindowId,
        old: WindowId,
        place: fn(&Identity, &Identity),
    ) {
        let model = self.model(old);
        if model == new {
            return;
        }
        // Not seen: Windows would show it growing from its small size, and then grey.
        let cover = self.cover(new, model);
        let tab = care.session.find(new).filter(|_| cover.is_some());
        if let Some(tab) = &tab {
            tabs::animate(tab, false);
        }
        if let Some(wanted) = self.request_state(care, new, model, place) {
            let start = Instant::now();
            while titlebar::state(new) != Some(wanted) && start.elapsed() < CATCH_UP {
                std::thread::sleep(Duration::from_millis(2));
            }
        }
        if let Some(tab) = &tab {
            tabs::wait_until_done(tab, CATCH_UP);
            std::thread::sleep(DRAWING);
            tabs::animate(tab, true);
        }
    }

    /// Keeps showing the maximized tab `old` while `new` is being maximized. `None` if that isn't needed.
    fn cover(&self, new: WindowId, old: WindowId) -> Option<Cover> {
        let Some(State::Maximized(all)) = titlebar::state(old) else {
            return None;
        };
        if titlebar::state(new) == titlebar::state(old) || !titlebar::is_shown(old) {
            return None;
        }
        let room = titlebar::room_at(all.left + all.width / 2, all.top + all.height / 2)?;
        let skip = self
            .area()
            .map_or(0, |strip| strip.top + strip.height - room.top);
        Cover::over(old, room, skip).ok().flatten()
    }

    /// Asks for the change without waiting. Returns the state to expect, if anything has to change.
    fn request_state(
        &self,
        care: &mut Care,
        new: WindowId,
        old: WindowId,
        place: fn(&Identity, &Identity),
    ) -> Option<State> {
        // A tab that has just closed is remembered as it was last seen.
        let last = self.followed.filter(|(window, _)| *window == old);
        let wanted = titlebar::state(old).or(last.map(|(_, state)| state))?;
        let now = titlebar::state(new)?;
        let old_id = care.session.find(old)?;
        if wanted == now || wanted == State::Minimized {
            return None;
        }
        let tab = care.session.before_moving(new).ok()?;
        if let State::Maximized(_) = wanted {
            tabs::maximize_like(&tab, &old_id);
        } else {
            if !matches!(now, State::Normal(_)) {
                tabs::restore(&tab);
            }
            match wanted {
                // It has just closed, so nothing can line up with it any more.
                State::Normal(area) if !tabs::still_exists(&old_id) => tabs::move_to(&tab, area),
                _ => place(&tab, &old_id),
            }
        }
        Some(wanted)
    }

    /// Makes everything fit the active tab: one taskbar button, the others behind it, the strip.
    fn settle(&mut self, care: &mut Care) {
        let Some(active) = self.group.active() else {
            self.update(care);
            return;
        };
        // Windows can close at any moment, so a failure here only means that window is gone.
        let _ = care.session.set_button(active, true);
        for other in self.group.others() {
            let _ = care.session.set_button(other, false);
        }
        self.followed = None;
        self.update(care);
    }

    /// Makes sure no other tab covers the active one. Windows sometimes ignores `put_behind` while a
    /// window is still opening, although it says that it worked.
    fn uncover(&self, care: &mut Care, active: WindowId) {
        let above = tabs::in_front_of(active).into_iter();
        let covering: Vec<_> = above.filter(|w| self.group.contains(*w)).collect();
        let Some(first) = covering.first() else {
            return;
        };
        care.history.note("covered by", first.0);
        if titlebar::in_front() == active {
            if let Some(active) = care.session.find(active) {
                tabs::raise(&active);
            }
            return;
        }
        // Another program has the focus, and raising our tab could cover its window.
        for tab in covering.iter().filter_map(|w| care.session.find(*w)) {
            tabs::lower(&tab);
        }
    }

    fn update(&mut self, care: &mut Care) {
        if self.closing.is_some() {
            if !self.is_closing(care) {
                // Whatever is still open needs its taskbar button.
                self.settle(care);
            }
            return;
        }
        let Some(active) = self.group.active() else {
            self.followed = None;
            self.changed = None;
            self.hide_strip(care, "no tabs");
            return;
        };
        let Some(state) = titlebar::state(active) else {
            care.history.note("active tab gone", active.0);
            return;
        };
        if self.is_arriving(active, state) {
            care.history.note("arriving", active.0);
            return;
        }
        if let State::Normal(area) = state
            && tabs::is_away(area)
        {
            // On its way back from below the screen. If it stays there, something went wrong.
            if care.calm
                && let Ok(tab) = care.session.before_moving(active)
            {
                care.history.note("brought back", active.0);
                tabs::move_to(&tab, tabs::on_screen(area));
            }
            return;
        }
        self.follow(care, active, state);
        if state != State::Minimized {
            self.uncover(care, active);
        }
        let place = match state {
            State::Minimized => None,
            State::Normal(window) | State::Maximized(window) => {
                self.free_space(care.calm, active, state).map(|space| Area {
                    left: window.left + space.left,
                    top: window.top + space.top,
                    ..space
                })
            }
        };
        let dpi = titlebar::dpi(active);
        let emoji = care.with_emoji(self.group.tabs());
        let Some(area) = place.and_then(|free| layout::strip(free, &emoji, dpi)) else {
            self.hide_strip(care, "no room");
            return;
        };
        let tabs = self.group.tabs();
        let view = View {
            tabs: tabs.iter().map(|w| care.label(*w)).collect(),
            active: tabs.iter().position(|w| *w == active).unwrap_or(0),
            dpi,
        };
        let event = if self.strip.show(area, &view, active) {
            "strip lifted over"
        } else {
            "strip on"
        };
        care.history.note(event, active.0);
    }

    fn hide_strip(&self, care: &mut Care, why: &'static str) {
        self.strip.hide();
        care.history.note(why, 0);
    }

    /// Asks Explorer only when the size may have changed the answer, not on every move.
    ///
    /// Another tab of the same size nearly always has the same free space, so that is used at once.
    /// Explorer is slow to answer while it still loads a folder, and is asked at the next calm
    /// moment instead.
    fn free_space(&mut self, calm: bool, window: WindowId, state: State) -> Option<Area> {
        let usable = self
            .space
            .filter(|(_, old, space)| same_size(*old, state) && space.is_some());
        if let Some((known, _, space)) = usable
            && (known == window || !calm)
        {
            return space;
        }
        let space = titlebar::free_space(window).or(usable.and_then(|(_, _, space)| space));
        self.space = Some((window, state, space));
        space
    }

    /// Keeps the stacked tabs exactly behind the active one, so they never show at its edges. While it
    /// moves or changes its size they are out of sight, and line up when it rests.
    fn follow(&mut self, care: &mut Care, active: WindowId, state: State) {
        let before = self.followed.replace((active, state));
        let same = before == Some((active, state));
        if let (Some((window, State::Normal(_))), State::Normal(_)) = (before, state)
            && window == active
        {
            if !same {
                self.changed = Some(Instant::now());
                self.put_away(care);
            }
            if self.changed.is_some_and(|when| when.elapsed() < STEADY) {
                return;
            }
        }
        let were_away = self.changed.take().is_some();
        if !were_away && same {
            return;
        }
        if state == State::Minimized {
            self.minimized = Some(Instant::now());
        }
        let Some(front) = care.session.find(active) else {
            return;
        };
        for other in self.group.others() {
            let now = titlebar::state(other);
            if let Some(State::Normal(area)) = now
                && !matches!(state, State::Normal(_))
                && (were_away || tabs::is_away(area))
                && let Some(home) = tabs::place(active)
                && let Ok(tab) = care.session.before_moving(other)
            {
                // It would come back there when it is shown next, where nobody can see it.
                let Area { left, top, .. } = home.area;
                tabs::move_to(&tab, Area { left, top, ..area });
            }
            if now == Some(state) || matches!(state, State::Maximized(_)) {
                // A maximized window already covers everything behind it.
                continue;
            }
            let Ok(tab) = care.session.before_moving(other) else {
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

    /// Moves the hidden tabs below the screen, once. They keep their size, because Explorer needs long to
    /// draw another one.
    fn put_away(&self, care: &mut Care) {
        let bottom = titlebar::screen_bottom();
        for other in self.group.others() {
            if let Some(State::Normal(area)) = titlebar::state(other)
                && !tabs::is_away(area)
                && let Ok(tab) = care.session.before_moving(other)
            {
                let top = bottom + BELOW;
                tabs::move_to(&tab, Area { top, ..area });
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
