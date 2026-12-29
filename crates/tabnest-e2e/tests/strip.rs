//! Runs the real strip on its own three windows and checks that everything stays lined up.
//! Opens real Explorer windows. Ask the owner before running this.
#![cfg(windows)]
#![allow(
    clippy::unwrap_used,
    clippy::panic,
    clippy::indexing_slicing,
    reason = "in the helpers too, a panic is a failed test"
)]

use std::cell::Cell;
use std::process::{Child, Command};
use std::time::{Duration, Instant};
use tabnest_core::explorer::{Signal, WindowId};
use tabnest_core::layout::{self, Area, Place};
use tabnest_e2e::kit::{DataFolder, TestWindow, choose, choose_at_icon, repeats, wait_for};
use tabnest_win::com::Com;
use tabnest_win::events::Watcher;
use tabnest_win::explorer::{ask_for_folder, is_explorer};
use tabnest_win::launch;
use tabnest_win::tabs;
use tabnest_win::test_hooks::{
    Button, Elsewhere, End, Shortcut, TitleButton, alt_tab_to, answer_emoji_box, cancel_cross,
    click_strip, click_title_button, drag, emoji_box, explorer_windows_on_taskbar, is_claimed,
    is_escape_claimed, kind, let_go, order, press_claimed, press_claimed_escape, resize,
    screen_colours, shift, shows_emoji, strip_of, strips_of, tab_order, tabs_in, window_at,
    windows_emoji_list,
};
use tabnest_win::titlebar::{State, dpi, in_front as focused, room_at, screen_bottom, state};
use tabnest_win::tray::running;

const T: u16 = 0x54;
const TAB: u16 = 0x09;
const W: u16 = 0x57;

/// Ended with the test, whatever happens. Its guard then puts the windows back.
struct Host(Child, Cell<Option<WindowId>>);

impl Drop for Host {
    fn drop(&mut self) {
        if std::thread::panicking() {
            println!("TabNest ended before this: {:?}", self.0.try_wait());
        }
        // Ended normally after a failure, it still prints what happened last.
        if std::thread::panicking() && choose_at_icon(self.0.id(), 'q').is_ok() {
            wait_for(|| self.0.try_wait().ok()?);
        }
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

impl Host {
    fn start(data: &DataFolder, windows: &[WindowId]) -> Self {
        Self(
            Command::new(env!("CARGO_BIN_EXE_test-host"))
                .arg("--strip")
                .arg(data.path())
                .args(windows.iter().map(|w| w.0.to_string()))
                .spawn()
                .unwrap(),
            Cell::new(None),
        )
    }

    /// From now on, everything here is about the strip on this window.
    fn on(&self, window: WindowId) -> &Self {
        self.1.set(Some(window));
        self
    }

    fn strip(&self) -> Option<Area> {
        self.strip_id()?.1
    }

    fn strip_id(&self) -> Option<(WindowId, Option<Area>)> {
        match self.1.get() {
            Some(window) => self.strip_in(window),
            None => strip_of(self.0.id()),
        }
    }

    /// The strip that lies in this window's title bar.
    fn strip_in(&self, window: WindowId) -> Option<(WindowId, Option<Area>)> {
        let (State::Normal(on) | State::Maximized(on)) = state(window)? else {
            return None;
        };
        strips_of(self.0.id()).into_iter().find(|(_, strip)| {
            strip.is_some_and(|strip| {
                strip.width > 60
                    && strip.left > on.left
                    && strip.left + strip.width < on.left + on.width - 100
                    && strip.top >= on.top
                    && strip.top + strip.height < on.top + 50
            })
        })
    }

    /// Whether the strip lies in this window's title bar.
    fn strip_is_on(&self, window: WindowId) -> bool {
        self.strip_in(window).is_some()
    }

    /// Whether the strip on this window can be seen, and isn't covered by anything.
    fn strip_shows(&self, window: WindowId) -> bool {
        self.strip_in(window).is_some_and(|(strip, area)| {
            area.is_some_and(|a| window_at(a.left + a.width / 2, a.top + a.height / 2) == strip)
        })
    }

    /// Clicks a tab clear of its ×, wherever it is at the strip's width right now.
    fn click_tab(&self, shortcut: &Shortcut, index: usize, count: usize) {
        self.click(shortcut, self.tab(index, count).0 + 15, Button::Left);
    }

    /// Which tabs show an emoji.
    fn emoji(&self, count: usize) -> Vec<bool> {
        let strip = self.strip_id().unwrap().0;
        (0..count).map(|tab| shows_emoji(strip, tab)).collect()
    }

    /// Opens the box for a tab's emoji from its menu.
    fn open_emoji_box(&self, shortcut: &Shortcut, index: usize, count: usize) -> WindowId {
        self.choose(shortcut, self.tab(index, count).0 + 15, 'e');
        let open = wait_for(|| emoji_box(self.0.id()).filter(|w| focused() == *w));
        assert!(open.is_some(), "no box with the focus");
        open.unwrap()
    }

    fn has_no_box(&self) -> bool {
        emoji_box(self.0.id()).is_none()
    }

    /// The left and right edge of a tab.
    fn tab(&self, index: usize, count: usize) -> (u16, u16) {
        // Which tab is active only matters among many.
        self.tab_among(index, count, 0)
    }

    fn tab_among(&self, index: usize, count: usize, active: usize) -> (u16, u16) {
        // While a window is still growing, its strip lags a moment behind.
        let width = wait_for(|| self.strip()).unwrap().width;
        let tab = layout::tabs(width, &self.emoji(count), active, self.dpi())[index];
        let edge = |x: i32| u16::try_from(x).unwrap();
        (edge(tab.left), edge(tab.left + tab.width))
    }

    fn click_cross(&self, shortcut: &Shortcut, index: usize, count: usize) {
        self.click(shortcut, self.tab(index, count).1 - 10, Button::Left);
    }

    fn click_plus(&self, shortcut: &Shortcut) {
        let (left, width) = layout::plus(self.strip().unwrap().width, self.dpi());
        self.click(
            shortcut,
            u16::try_from(left + width / 2).unwrap(),
            Button::Left,
        );
    }

    /// Waits until `tab` is active and `other` is lined up behind it, or says what is wrong.
    fn soon_active(&self, what: &str, tab: WindowId, other: WindowId) {
        let checks = || {
            let lined_up = state(tab) == state(other);
            [
                focused() == tab,
                in_front(tab),
                self.strip_is_on(tab),
                lined_up,
            ]
        };
        let done = wait_for(|| (checks() == [true; 4]).then_some(()));
        if done.is_none() {
            let strip = strip_of(self.0.id()).unwrap().0;
            println!(
                "0 is the new tab: {:#?}",
                order(strip, &[tab, other], other)
            );
        }
        assert!(
            done.is_some(),
            "{what}: focus, front, strip, lined up: {:?}; {:?} and {:?}; strip {:?}",
            checks(),
            state(tab),
            state(other),
            self.strip()
        );
    }

    /// Whether the strip has redrawn itself for this many tabs.
    fn has_tabs(&self, count: usize) -> bool {
        self.strip_id()
            .filter(|(_, area)| area.is_some())
            .and_then(|(strip, _)| tabs_in(strip))
            == Some(count)
    }

    fn dpi(&self) -> i32 {
        dpi(self.strip_id().unwrap().0)
    }

    fn choose(&self, shortcut: &Shortcut, x: u16, letter: char) {
        assert!((0..3).any(|_| shortcut.press()));
        let strip = self.strip_id().unwrap().0;
        choose(self.0.id(), strip, x, letter).unwrap();
    }

    fn choose_at_icon(&self, shortcut: &Shortcut, letter: char) {
        assert!((0..3).any(|_| shortcut.press()));
        choose_at_icon(self.0.id(), letter).unwrap();
    }

    /// Which windows this strip shows, from left to right.
    fn order(&self) -> Vec<WindowId> {
        self.strip_id()
            .map_or(vec![], |(strip, _)| tab_order(strip))
    }

    /// Drags a tab to a point of the screen.
    fn drag(&self, shortcut: &Shortcut, tab: usize, count: usize, to: (i32, i32), end: End) {
        assert!((0..3).any(|_| shortcut.press()));
        let strip = self.strip_id().unwrap().0;
        drag(self.0.id(), strip, self.tab(tab, count).0 + 15, to, end).unwrap();
    }

    /// The point on the screen just inside the left edge of a tab.
    fn before(&self, tab: usize, count: usize) -> (i32, i32) {
        let strip = self.strip().unwrap();
        (
            strip.left + i32::from(self.tab(tab, count).0) + 5,
            strip.top + 10,
        )
    }

    fn click(&self, shortcut: &Shortcut, x: u16, button: Button) {
        assert!(
            (0..3).any(|_| shortcut.press()),
            "the shortcut never arrived"
        );
        let strip = self.strip_id().unwrap().0;
        click_strip(self.0.id(), strip, x, button).unwrap();
    }
}

fn soon(what: &str, mut check: impl FnMut() -> bool) -> Duration {
    let start = Instant::now();
    assert!(
        wait_for(|| check().then_some(())).is_some(),
        "never: {what}"
    );
    start.elapsed()
}

fn in_front(window: WindowId) -> bool {
    let Some(State::Normal(at) | State::Maximized(at)) = state(window) else {
        return false;
    };
    window_at(at.left + at.width / 2, at.top + at.height / 2) == window
}

/// Which window lies over the middle of this one, and what kind it is. Never its name.
fn covering(window: WindowId) -> String {
    let Some(State::Normal(at) | State::Maximized(at)) = state(window) else {
        return "nothing".into();
    };
    let over = window_at(at.left + at.width / 2, at.top + at.height / 2);
    format!("{over:?} ({})", kind(over))
}

/// The folder windows on the taskbar, once the last test's own have gone from it.
fn settled_taskbar(com: &Com) -> usize {
    let mut last = (explorer_windows_on_taskbar(com).unwrap(), Instant::now());
    while last.1.elapsed() < Duration::from_millis(600) {
        std::thread::sleep(Duration::from_millis(50));
        let now = explorer_windows_on_taskbar(com).unwrap();
        if now != last.0 {
            last = (now, Instant::now());
        }
    }
    last.0
}

/// Saves a picture of one test window if `TABNEST_PICTURES` names a folder.
fn picture(name: &str, window: WindowId) {
    let (Ok(folder), Some(State::Normal(at))) = (std::env::var("TABNEST_PICTURES"), state(window))
    else {
        return;
    };
    let height = at.height.min(170);
    let colours = screen_colours(at.left, at.top, at.width, height).unwrap();
    let mut file = b"BM\0\0\0\0\0\0\0\0\x36\0\0\0\x28\0\0\0".to_vec();
    file.extend(at.width.to_le_bytes());
    file.extend((-height).to_le_bytes());
    file.extend([1, 0, 32, 0]);
    file.extend([0; 24]);
    file.extend(colours.iter().flat_map(|c| c.to_le_bytes()));
    std::fs::write(format!("{folder}/{name}.bmp"), file).unwrap();
}

#[test]
fn everything_stays_lined_up() {
    let com = Com::start().unwrap();
    let on_taskbar = || explorer_windows_on_taskbar(&com).unwrap();
    let before = settled_taskbar(&com);
    let windows = [(); 3].map(|()| TestWindow::open(&com).unwrap());
    let [a, b, c] = &windows;
    a.move_to(60, 60).unwrap();
    b.move_to(200, 120).unwrap();
    c.move_to(340, 180).unwrap();
    let ids = windows.each_ref().map(|w| w.id);
    std::thread::sleep(Duration::from_millis(500));
    let places = || ids.map(|w| tabs::place(w).unwrap());
    let mut old: [Place; 3] = places();
    let together = || state(a.id) == state(b.id) && state(a.id) == state(c.id);

    let shortcut = Shortcut::register().unwrap();
    let data = DataFolder::new("strip").unwrap();
    let host = Host::start(&data, &ids);
    soon("grouped", || host.strip_is_on(a.id) && together());
    soon("one taskbar button", || on_taskbar() == before + 1);

    a.move_to(160, 100).unwrap();
    let time = soon("moved together", || {
        matches!(state(a.id), Some(State::Normal(at)) if at.left == 160)
            && host.strip_is_on(a.id)
            && together()
    });
    println!("followed a move in {time:?}");
    // The user moved this one, so this is where it belongs. The other two go back.
    let [first, ..] = &mut old;
    *first = tabs::place(a.id).unwrap();

    host.click_tab(&shortcut, 1, 3);
    let time = soon("second tab in front", || {
        in_front(b.id) && host.strip_is_on(b.id)
    });
    println!("switched in {time:?}");
    std::thread::sleep(Duration::from_millis(400));
    picture("strip", b.id);
    assert!(together(), "switching moved a window");
    assert_eq!(on_taskbar(), before + 1, "still one taskbar button");

    let b_id = b.identity().unwrap();
    tabs::maximize(&b_id);
    soon("strip on the maximized window", || {
        matches!(state(b.id), Some(State::Maximized(_))) && host.strip_is_on(b.id)
    });
    host.click_tab(&shortcut, 2, 3);
    soon("third tab takes over maximized", || {
        matches!(state(c.id), Some(State::Maximized(_))) && in_front(c.id)
    });
    host.click_tab(&shortcut, 1, 3);
    let back = wait_for(|| in_front(b.id).then_some(()));
    assert!(
        back.is_some(),
        "back to the second tab: {:?} is covered by {}, focus {:?}, tabs {ids:?}",
        state(b.id),
        covering(b.id),
        focused()
    );
    tabs::restore(&b_id);
    soon("all back to normal size", || {
        matches!(state(b.id), Some(State::Normal(_))) && host.strip_is_on(b.id) && together()
    });

    tabs::minimize(&b_id);
    soon("all minimized, no strip", || {
        ids.iter().all(|w| state(*w) == Some(State::Minimized)) && host.strip().is_none()
    });
    std::thread::sleep(Duration::from_millis(700));
    assert!(
        ids.iter().all(|w| state(*w) == Some(State::Minimized)),
        "a tab came back by itself"
    );
    tabs::restore(&b_id);
    soon("all back from minimized", || {
        matches!(state(b.id), Some(State::Normal(_))) && host.strip_is_on(b.id) && together()
    });

    drop(host);
    let back = wait_for(|| (places() == old).then_some(()));
    assert!(back.is_some(), "after a crash: {:?}, not {old:?}", places());
    soon("all buttons back", || on_taskbar() == before + 3);

    // Closing the active tab hands over to its neighbour, then the icon's menu ends it normally.
    let mut host = Host::start(&data, &ids);
    soon("grouped again", || host.strip_is_on(a.id) && together());
    a.close().unwrap();
    soon("the next tab takes over", || host.strip_is_on(b.id));
    host.choose_at_icon(&shortcut, 'q');
    assert_eq!(host.0.wait().unwrap().code(), Some(0));
    soon("the rest in their old places", || {
        [b, c].map(|w| tabs::place(w.id).unwrap()) == [old[1], old[2]]
    });
    soon("their buttons back", || on_taskbar() == before + 2);
}

struct Joined {
    window: WindowId,
    /// Until it lies exactly where the group is.
    in_place: Duration,
    /// Until it is a tab, with the strip in front of it.
    a_tab: Duration,
}

/// Watches for the next Explorer window, and times how it joins the group from the moment it shows.
fn time_joining(host: u32, first: WindowId, group: State) -> Joined {
    let watcher = Watcher::start().unwrap();
    let start = Instant::now();
    let mut seen: Option<(WindowId, Instant)> = None;
    let mut in_place = None;
    while start.elapsed() < Duration::from_secs(5) {
        for (window, signal) in watcher.wait(Duration::from_millis(1)) {
            if signal == Signal::Shown && seen.is_none() && is_explorer(window) {
                seen = Some((window, Instant::now()));
            }
        }
        let Some((window, since)) = seen else {
            continue;
        };
        assert!(state(first) == Some(group), "the group jumped");
        if state(window) != Some(group) || !in_front(window) {
            in_place = None;
            continue;
        }
        let in_place = *in_place.get_or_insert_with(|| since.elapsed());
        // The new window covers the strip until it is a tab.
        if let Some((strip, Some(at))) = strip_of(host)
            && window_at(at.left + at.width / 2, at.top + at.height / 2) == strip
        {
            let a_tab = since.elapsed();
            return Joined {
                window,
                in_place,
                a_tab,
            };
        }
    }
    let window = seen.map(|(window, _)| (state(window), in_front(window)));
    let State::Normal(at) = group else {
        panic!("the group is not at its normal size");
    };
    let cover = window_at(at.left + at.width / 2, at.top + at.height / 2);
    println!("covered by the first tab: {}", cover == first);
    if let (Some((strip, _)), Some((window, _))) = (strip_of(host), seen) {
        // Twice, to tell a stuck order from one that keeps changing.
        for _ in 0..2 {
            println!("order: {:#?}", order(strip, &[first, window], first));
            std::thread::sleep(Duration::from_millis(600));
        }
    }
    panic!(
        "no tab: window {window:?}, group {group:?}, strip {:?}",
        strip_of(host)
    );
}

#[test]
fn opened_folders_become_tabs() {
    let com = Com::start().unwrap();
    let before = settled_taskbar(&com);
    let first = TestWindow::open(&com).unwrap();
    first.move_to(60, 60).unwrap();
    std::thread::sleep(Duration::from_millis(500));
    let group = state(first.id).unwrap();
    let data = DataFolder::new("opened").unwrap();
    let mut host = Host::start(&data, &[first.id]);
    soon("grouped", || host.strip_is_on(first.id));
    let (process, first_id) = (host.0.id(), first.id);

    let times: Vec<Joined> = (0..repeats("TABNEST_OPENINGS", 15))
        .map(|n| {
            let timer = std::thread::spawn(move || time_joining(process, first_id, group));
            // Its watcher must be listening before the window opens.
            std::thread::sleep(Duration::from_millis(100));
            let opened = TestWindow::open(&com).unwrap();
            let Ok(joined) = timer.join() else {
                panic!(
                    "opening {n} failed; TabNest ended: {:?}; the first tab is {:?}",
                    host.0.try_wait(),
                    state(first.id),
                );
            };
            assert!(joined.window == opened.id, "timed another window");
            soon("one button for both", || {
                explorer_windows_on_taskbar(&com) == Ok(before + 1)
            });
            assert!(state(first.id) == Some(group), "the group moved");
            opened.close().unwrap();
            let back = || [in_front(first.id), host.strip_is_on(first.id)];
            assert!(
                wait_for(|| (back() == [true; 2]).then_some(())).is_some(),
                "opening {n}: front, strip: {:?}; {:?}, strips {:?}; {:?} has the focus, {} covers it",
                back(),
                state(first.id),
                strips_of(process),
                focused(),
                covering(first.id)
            );
            joined
        })
        .collect();
    let sorted = |pick: fn(&Joined) -> Duration| {
        let mut all: Vec<_> = times.iter().map(|t| pick(t).as_millis()).collect();
        all.sort_unstable();
        all
    };
    println!("ms until in place: {:?}", sorted(|t| t.in_place));
    println!("ms until a tab: {:?}", sorted(|t| t.a_tab));
}

#[test]
fn control_panel_is_left_alone() {
    let com = Com::start().unwrap();
    let first = TestWindow::open(&com).unwrap();
    first.move_to(60, 60).unwrap();
    std::thread::sleep(Duration::from_millis(500));
    let group = state(first.id).unwrap();
    let data = DataFolder::new("panel").unwrap();
    let host = Host::start(&data, &[first.id]);
    soon("grouped", || host.strip_is_on(first.id));
    let strip = host.strip();

    let watcher = Watcher::start().unwrap();
    let mut opener = Command::new("explorer.exe")
        .arg("shell:ControlPanelFolder")
        .spawn()
        .unwrap();
    // It can stay as long as its window does, so don't wait here.
    std::thread::spawn(move || opener.wait());
    let panel = wait_for(|| {
        let heard = watcher.wait(Duration::from_millis(5));
        let mut new = heard.into_iter().filter(|(_, s)| *s == Signal::Shown);
        new.find(|(w, _)| is_explorer(*w)).map(|(w, _)| w)
    })
    .unwrap();
    let (sender, answer) = std::sync::mpsc::channel();
    ask_for_folder(panel, Duration::from_secs(4), sender);
    let folder = answer.recv().unwrap().1;
    assert!(
        folder.is_none(),
        "a folder opened meanwhile, so it is left open"
    );
    std::thread::sleep(Duration::from_millis(800));
    let place = state(panel);
    tabnest_win::test_hooks::close(panel).unwrap();
    soon("Control Panel closed", || !is_explorer(panel));

    assert!(place != Some(group), "it stayed on top of the group");
    assert!(host.strip() == strip, "the strip changed");
    assert!(state(first.id) == Some(group), "the group moved");
}

/// It opens as a tab, because it takes Explorer a moment to say that it isn't a folder.
#[test]
fn closing_control_panel_at_once_closes_no_folder() {
    let com = Com::start().unwrap();
    let windows = [(); 2].map(|()| TestWindow::open(&com).unwrap());
    let ids = windows.each_ref().map(|w| w.id);
    for window in &windows {
        window.move_to(60, 60).unwrap();
    }
    std::thread::sleep(Duration::from_millis(500));
    let data = DataFolder::new("panel-cross").unwrap();
    let host = Host::start(&data, &ids);
    soon("grouped", || host.has_tabs(2) && host.strip_is_on(ids[0]));
    let strip = host.strip_id().unwrap().0;

    let watcher = Watcher::start().unwrap();
    let mut opener = Command::new("explorer.exe")
        .arg("shell:ControlPanelFolder")
        .spawn()
        .unwrap();
    std::thread::spawn(move || opener.wait());
    let panel = wait_for(|| {
        let heard = watcher.wait(Duration::from_millis(1));
        let mut new = heard.into_iter().filter(|(_, s)| *s == Signal::Shown);
        new.find(|(w, _)| is_explorer(*w)).map(|(w, _)| w)
    })
    .unwrap();
    // Long enough to have become a tab, and too short to have been sent back.
    std::thread::sleep(Duration::from_millis(40));
    click_title_button(strip, panel, TitleButton::Close).unwrap();
    soon("Control Panel closed", || !is_explorer(panel));
    std::thread::sleep(Duration::from_millis(1500));
    assert!(ids.iter().all(|w| is_explorer(*w)), "a folder closed too");
    soon("the folders are tabs", || {
        host.has_tabs(2) && ids.iter().any(|w| host.strip_shows(*w))
    });
}

/// Press the ×, change your mind and let go beside it. Then Alt+F4 closes only one tab, as always.
#[test]
fn a_cancelled_click_on_the_cross_closes_nothing() {
    let com = Com::start().unwrap();
    let windows = [(); 3].map(|()| TestWindow::open(&com).unwrap());
    let ids = windows.each_ref().map(|w| w.id);
    for window in &windows {
        window.move_to(60, 60).unwrap();
    }
    std::thread::sleep(Duration::from_millis(500));
    let data = DataFolder::new("cancel").unwrap();
    let host = Host::start(&data, &ids);
    soon("grouped", || host.has_tabs(3) && host.strip_is_on(ids[0]));
    cancel_cross(host.strip_id().unwrap().0, ids[0]).unwrap();
    std::thread::sleep(Duration::from_millis(1100));
    windows[0].close().unwrap();
    std::thread::sleep(Duration::from_millis(1500));
    assert!(ids[1..].iter().all(|w| is_explorer(*w)), "more closed");
    soon("two tabs are left", || host.has_tabs(2));
}

/// Hidden tabs wait below the screen while their window is dragged. Dragged to the top edge, or minimized
/// right after, they stayed there, and the next one shown took the whole group along.
#[test]
fn no_tab_stays_below_the_screen_after_a_drag() {
    let com = Com::start().unwrap();
    let windows = [(); 3].map(|()| TestWindow::open(&com).unwrap());
    let ids = windows.each_ref().map(|w| w.id);
    for window in &windows {
        window.move_to(60, 60).unwrap();
    }
    std::thread::sleep(Duration::from_millis(500));
    let shortcut = Shortcut::register().unwrap();
    let data = DataFolder::new("below").unwrap();
    let host = Host::start(&data, &ids);
    soon("grouped", || host.has_tabs(3) && host.strip_is_on(ids[0]));

    let is_away = |w: WindowId| tabs::place(w).is_some_and(|p| tabs::is_away(p.area));
    let mut x = 300;
    let mut drag = |active: WindowId| {
        soon("the hidden tabs are away", || {
            x = if x == 300 { 320 } else { 300 };
            shift(active, x, 100).unwrap();
            ids.iter().all(|w| *w == active || is_away(*w))
        });
    };
    let is_minimized = |w: WindowId| state(w) == Some(State::Minimized);
    let choose = |next: WindowId, name: &str| {
        // After this TabNest no longer thinks that Windows chose it.
        std::thread::sleep(Duration::from_millis(900));
        assert!((0..3).any(|_| shortcut.press()));
        alt_tab_to(next);
        soon(name, || in_front(next) && host.strip_shows(next));
        soon("all lined up on the screen", || {
            ids.iter().all(|w| !is_away(*w) && state(*w) == state(next))
        });
    };

    drag(ids[0]);
    tabs::maximize(&windows[0].identity().unwrap());
    soon("maximized", || {
        matches!(state(ids[0]), Some(State::Maximized(_))) && host.strip_is_on(ids[0])
    });
    soon("none is left below", || ids.iter().all(|w| !is_away(*w)));
    tabs::minimize(&windows[0].identity().unwrap());
    soon("minimized", || ids.iter().all(|w| is_minimized(*w)));
    choose(ids[1], "the second shows");

    drag(ids[1]);
    tabs::minimize(&windows[1].identity().unwrap());
    soon("minimized again", || ids.iter().all(|w| is_minimized(*w)));
    assert!(ids.iter().all(|w| !is_away(*w)), "one is still below");
    choose(ids[2], "the third shows");
}

#[test]
fn every_crash_gives_the_windows_back() {
    let com = Com::start().unwrap();
    let before = settled_taskbar(&com);
    let windows = [(); 3].map(|()| TestWindow::open(&com).unwrap());
    let ids = windows.each_ref().map(|w| w.id);
    for (window, at) in windows.iter().zip([60, 160, 260]) {
        window.move_to(at, at).unwrap();
    }
    std::thread::sleep(Duration::from_millis(500));
    let processes = windows.each_ref().map(|w| w.identity().unwrap().process);
    println!(
        "windows share one process: {}",
        processes.iter().all(|p| *p == processes[0])
    );
    let places = || ids.map(|w| tabs::place(w).unwrap());
    let old = places();
    let data = DataFolder::new("crashes").unwrap();
    let crashes = repeats("TABNEST_CRASHES", 5);
    let mut times = Vec::new();
    for n in 0..crashes {
        let mut host = Host::start(&data, &ids);
        soon("grouped", || {
            host.strip_is_on(ids[0]) && ids.iter().all(|w| state(*w) == state(ids[0]))
        });
        soon("one button", || {
            explorer_windows_on_taskbar(&com) == Ok(before + 1)
        });
        host.0.kill().unwrap();
        let start = Instant::now();
        let back = wait_for(|| {
            let buttons = explorer_windows_on_taskbar(&com) == Ok(before + 3);
            (places() == old && buttons).then_some(())
        });
        assert!(back.is_some(), "crash {n}: {:?}, not {old:?}", places());
        times.push(start.elapsed().as_millis());
    }
    times.sort_unstable();
    println!(
        "{crashes} of {crashes} crashes gave everything back; ms: middle {}, longest {}",
        times[crashes / 2],
        times[crashes - 1]
    );
}

/// When a window that isn't one of `known` has become the active tab, with the strip in front of it.
fn when_a_tab(host: u32, known: Vec<WindowId>) -> std::thread::JoinHandle<Option<Instant>> {
    std::thread::spawn(move || {
        let start = Instant::now();
        while start.elapsed() < Duration::from_secs(10) {
            let window = focused();
            if !known.contains(&window)
                && is_explorer(window)
                && let Some((strip, Some(at))) = strip_of(host)
                && window_at(at.left + at.width / 2, at.top + at.height / 2) == strip
                && in_front(window)
            {
                return Some(Instant::now());
            }
            std::thread::sleep(Duration::from_millis(1));
        }
        None
    })
}

/// Opens a folder of this test the way `launch` asks `TabNest` to.
fn new_tab<'a>(com: &'a Com, data: &DataFolder, launch: impl FnOnce()) -> TestWindow<'a> {
    TestWindow::open_with(com, |folder| {
        std::fs::write(
            data.path().join("new-tab.txt"),
            folder.to_string_lossy().as_ref(),
        )?;
        launch();
        // Looking for the window keeps Explorer busy, which would slow down what is being timed.
        std::thread::sleep(Duration::from_millis(1500));
        Ok(())
    })
    .unwrap()
}

#[test]
fn tabs_open_and_close_until_none_is_left() {
    let com = Com::start().unwrap();
    let before = settled_taskbar(&com);
    let shortcut = Shortcut::register().unwrap();
    let data = DataFolder::new("open-close").unwrap();
    // Nothing is open yet, so there is nothing to show.
    let mut host = Host::start(&data, &[]);
    soon("started", || strip_of(host.0.id()).is_some());
    assert!(host.strip().is_none(), "a strip without tabs");

    let first = TestWindow::open(&com).unwrap();
    first.move_to(60, 60).unwrap();
    soon("the first folder gets a strip", || {
        host.strip_is_on(first.id)
    });

    let process = host.0.id();
    let (mut opened, mut timer) = (Instant::now(), None);
    let second = new_tab(&com, &data, || {
        timer = Some(when_a_tab(process, vec![first.id]));
        opened = Instant::now();
        host.click_plus(&shortcut);
    });
    host.soon_active("+", second.id, first.id);
    println!(
        "+ gave a tab in {:?}",
        timer.take().unwrap().join().unwrap().unwrap() - opened
    );
    let third = new_tab(&com, &data, || {
        timer = Some(when_a_tab(process, vec![first.id, second.id]));
        opened = Instant::now();
        assert!(press_claimed(false, T), "Ctrl+T is not claimed");
    });
    host.soon_active("Ctrl+T", third.id, first.id);
    println!(
        "Ctrl+T gave a tab in {:?}",
        timer.take().unwrap().join().unwrap().unwrap() - opened
    );
    soon("one taskbar button", || {
        explorer_windows_on_taskbar(&com) == Ok(before + 1)
    });
    std::thread::sleep(Duration::from_millis(700));
    picture("three-tabs", third.id);

    // The × of a tab at the back closes that one only.
    host.click_cross(&shortcut, 1, 3);
    soon("the second tab closed", || !is_explorer(second.id));
    std::thread::sleep(Duration::from_millis(700));
    assert!(
        is_explorer(first.id) && is_explorer(third.id),
        "another tab closed"
    );
    assert!(
        in_front(third.id) && host.strip_is_on(third.id),
        "the active tab changed"
    );

    // A middle-click on the active one hands over to the other.
    let x = host.tab(1, 2).0 + 15;
    host.click(&shortcut, x, Button::Middle);
    soon("the third tab closed", || !is_explorer(third.id));
    soon("the first tab took over", || {
        focused() == first.id && host.strip_is_on(first.id) && host.has_tabs(1)
    });

    host.click_cross(&shortcut, 0, 1);
    soon("the last tab closed", || !is_explorer(first.id));
    soon("no strip is left", || host.strip().is_none());
    std::thread::sleep(Duration::from_millis(700));
    assert!(host.0.try_wait().unwrap().is_none(), "TabNest ended");
    assert!(!is_claimed(false, T), "Ctrl+T is still claimed");

    let next = TestWindow::open(&com).unwrap();
    soon("the next folder starts a new strip", || {
        host.strip_is_on(next.id)
    });
}

/// Only that ×. Everything else still closes one tab.
#[test]
fn the_windows_own_cross_closes_all_its_tabs() {
    let com = Com::start().unwrap();
    let windows = [(); 4].map(|()| TestWindow::open(&com).unwrap());
    let ids = windows.each_ref().map(|w| w.id);
    for window in &windows {
        window.move_to(60, 60).unwrap();
    }
    std::thread::sleep(Duration::from_millis(500));
    let shortcut = Shortcut::register().unwrap();
    let data = DataFolder::new("cross").unwrap();
    let mut host = Host::start(&data, &ids);
    soon("grouped", || host.has_tabs(4) && host.strip_is_on(ids[0]));

    // The last one gets a window of its own, which must stay.
    host.choose(&shortcut, host.tab(3, 4).0 + 15, 'm');
    soon("a window of its own", || host.on(ids[3]).has_tabs(1));
    host.on(ids[0]).click_tab(&shortcut, 0, 3);
    soon("the first tab has the focus", || focused() == ids[0]);
    let strip = host.on(ids[0]).strip_id().unwrap().0;

    // The button beside it closes nothing, also not when that tab closes in another way right after.
    let normal = state(ids[0]);
    click_title_button(strip, ids[0], TitleButton::Maximize).unwrap();
    soon("maximized", || {
        matches!(state(ids[0]), Some(State::Maximized(_)))
    });
    click_title_button(strip, ids[0], TitleButton::Restore).unwrap();
    soon("back", || state(ids[0]) == normal);
    windows[0].close().unwrap();
    soon("one closed", || !is_explorer(ids[0]));
    std::thread::sleep(Duration::from_millis(1500));
    assert!(ids[1..].iter().all(|w| is_explorer(*w)), "more closed");
    soon("the next took over", || {
        focused() == ids[1] && host.on(ids[1]).has_tabs(2)
    });

    let strip = host.on(ids[1]).strip_id().unwrap().0;
    let start = Instant::now();
    click_title_button(strip, ids[1], TitleButton::Close).unwrap();
    soon("all its tabs closed", || {
        !is_explorer(ids[1]) && !is_explorer(ids[2])
    });
    println!("closed in {:?}", start.elapsed());
    std::thread::sleep(Duration::from_millis(1500));
    assert!(is_explorer(ids[3]), "it closed another window");
    soon("the other window still has its strip", || {
        host.on(ids[3]).strip_shows(ids[3])
    });
    assert!(host.0.try_wait().unwrap().is_none(), "TabNest ended");
}

/// Many people push the pointer into the corner without looking.
#[test]
fn the_cross_works_in_the_corner_of_a_maximized_window() {
    let com = Com::start().unwrap();
    let windows = [(); 3].map(|()| TestWindow::open(&com).unwrap());
    let ids = windows.each_ref().map(|w| w.id);
    std::thread::sleep(Duration::from_millis(500));
    let data = DataFolder::new("corner").unwrap();
    let host = Host::start(&data, &ids);
    soon("grouped", || host.has_tabs(3) && host.strip_is_on(ids[0]));
    let strip = host.strip_id().unwrap().0;
    click_title_button(strip, ids[0], TitleButton::Maximize).unwrap();
    soon("maximized", || {
        matches!(state(ids[0]), Some(State::Maximized(_))) && host.strip_is_on(ids[0])
    });
    click_title_button(strip, ids[0], TitleButton::CloseInCorner).unwrap();
    soon("all closed", || !ids.iter().any(|w| is_explorer(*w)));
    soon("no strip is left", || host.strip().is_none());
}

/// The owner had so many tabs that no × was left.
#[test]
fn the_active_tab_among_many_can_be_closed_with_its_cross() {
    let com = Com::start().unwrap();
    let windows = [(); 5].map(|()| TestWindow::open(&com).unwrap());
    let ids = windows.each_ref().map(|w| w.id);
    for window in &windows {
        window.move_to(60, 60).unwrap();
        // So narrow that five tabs are crowded.
        resize(window.id, 520, 400).unwrap();
    }
    std::thread::sleep(Duration::from_millis(500));
    let shortcut = Shortcut::register().unwrap();
    let data = DataFolder::new("crowded").unwrap();
    let host = Host::start(&data, &ids);
    soon("grouped", || host.has_tabs(5) && host.strip_is_on(ids[0]));
    host.click_tab(&shortcut, 0, 5);
    soon("the first tab has the focus", || focused() == ids[0]);

    // A double-click where the × of the third tab will be.
    let end = host.tab_among(2, 5, 2).1 - 10;
    host.click(&shortcut, end, Button::Left);
    soon("active", || focused() == ids[2] && host.strip_is_on(ids[2]));
    host.click(&shortcut, end, Button::Left);
    std::thread::sleep(Duration::from_millis(900));
    assert!(ids.iter().all(|w| is_explorer(*w)), "a double-click closed");

    host.click(&shortcut, end, Button::Left);
    soon("its × closes it", || !is_explorer(ids[2]));
    std::thread::sleep(Duration::from_millis(700));
    let left = ids.iter().filter(|w| is_explorer(**w)).count();
    assert_eq!(left, 4, "another tab closed");
}

/// The window that shows exactly this folder.
fn showing(com: &Com, folder: &str) -> Option<WindowId> {
    let open = tabnest_win::explorer::open_windows(com).ok()?;
    let mut shows = open
        .into_iter()
        .filter(|w| w.location.parsing_name.eq_ignore_ascii_case(folder));
    shows.next().map(|w| w.id)
}

/// Opens at most four windows at once, and brings its own back with Ctrl+Shift+T.
#[test]
fn closed_tabs_come_back() {
    let com = Com::start().unwrap();
    let mut windows = [(); 3].map(|()| TestWindow::open(&com).unwrap());
    let ids = windows.each_ref().map(|w| w.id);
    for window in &windows {
        window.move_to(60, 60).unwrap();
    }
    std::thread::sleep(Duration::from_millis(500));
    let shortcut = Shortcut::register().unwrap();
    let data = DataFolder::new("reopen").unwrap();
    let host = Host::start(&data, &ids);
    soon("grouped", || host.has_tabs(3) && host.strip_is_on(ids[0]));

    // It comes back where it was last, not where it was opened.
    host.click_tab(&shortcut, 1, 3);
    soon("the second is active", || focused() == ids[1]);
    windows[1].show_inner_folder().unwrap();
    let inner = format!(r"{}\inner", windows[1].folder());
    soon("in the inner folder", || {
        showing(&com, &inner) == Some(ids[1])
    });
    std::thread::sleep(Duration::from_millis(500));
    soon("claimed", || is_claimed(false, W));
    assert!(press_claimed(false, W));
    soon("closed", || !is_explorer(ids[1]) && host.has_tabs(2));
    soon("claimed", || is_claimed(true, T));
    let start = Instant::now();
    assert!(press_claimed(true, T));
    let back = wait_for(|| showing(&com, &inner)).expect("it never came back");
    windows[1].id = back;
    soon("a tab with the focus", || {
        focused() == back && host.has_tabs(3) && host.strip_is_on(back)
    });
    println!("one came back in {:?}", start.elapsed());

    // All tabs of a window come back at once, in their order.
    let folder_of = |id: WindowId| {
        let open = tabnest_win::explorer::open_windows(&com).unwrap();
        let shown = open.into_iter().find(|w| w.id == id);
        shown.map(|w| w.location.parsing_name)
    };
    let folders: Vec<_> = host.order().into_iter().filter_map(folder_of).collect();
    assert_eq!(folders.len(), 3);
    std::thread::sleep(Duration::from_millis(500));
    let strip = host.on(back).strip_id().unwrap().0;
    click_title_button(strip, back, TitleButton::Close).unwrap();
    soon("all closed", || {
        folders.iter().all(|f| showing(&com, f).is_none())
    });
    let fourth = TestWindow::open(&com).unwrap();
    soon("a new strip", || {
        focused() == fourth.id && host.on(fourth.id).has_tabs(1) && is_claimed(true, T)
    });
    let start = Instant::now();
    assert!(press_claimed(true, T));
    let all = wait_for(|| {
        let now: Vec<_> = host
            .on(focused())
            .order()
            .into_iter()
            .filter_map(folder_of)
            .collect();
        (now.len() == 4).then_some(now)
    });
    println!("three came back in {:?}", start.elapsed());
    for window in &mut windows {
        let known = [window.folder(), format!(r"{}\inner", window.folder())];
        let found = known.iter().find_map(|folder| showing(&com, folder));
        window.id = found.expect("one is missing");
    }
    assert!(all.unwrap()[1..] == folders[..], "another order");
    soon("the last one is active", || {
        host.on(focused()).order().last() == Some(&focused()) && host.strip_is_on(focused())
    });

    // Nothing is left to bring back.
    soon("claimed", || is_claimed(true, T));
    assert!(press_claimed(true, T));
    std::thread::sleep(Duration::from_millis(1500));
    assert!(host.has_tabs(4), "something else opened");
}

/// The owner's window shrank at the second **+**, because Windows showed the same window again.
#[test]
fn the_same_folder_opens_in_a_new_tab_every_time() {
    const QUICK_ACCESS: &str = "shell:::{679F85CB-0220-4080-B29B-5540CC05AAB6}";
    let com = Com::start().unwrap();
    let on_it = || {
        let open = tabnest_win::explorer::open_windows(&com).unwrap();
        let shows = open
            .into_iter()
            .filter(|w| w.location.parsing_name.to_uppercase().contains("679F85CB"));
        shows.map(|w| w.id).collect::<Vec<_>>()
    };
    assert_eq!(on_it(), [], "close your own Quick access windows first");
    let shortcut = Shortcut::register().unwrap();
    let data = DataFolder::new("same-folder").unwrap();
    std::fs::write(data.path().join("new-tab.txt"), QUICK_ACCESS).unwrap();
    let first = TestWindow::open(&com).unwrap();
    first.move_to(60, 60).unwrap();
    let host = Host::start(&data, &[first.id]);
    soon("a strip", || host.strip_is_on(first.id));
    tabs::maximize(&first.identity().unwrap());
    // For a moment Windows calls it maximized while it still has its old size.
    let is_maximized =
        |w: WindowId| matches!(state(w), Some(State::Maximized(all)) if all.width > 700);
    soon("maximized", || {
        is_maximized(first.id) && host.strip_is_on(first.id)
    });
    let full = state(first.id);

    let mut results = vec![];
    for count in 2..=3 {
        host.click_plus(&shortcut);
        std::thread::sleep(Duration::from_millis(2500));
        let tab = focused();
        results.push((on_it().len() + 1, host.has_tabs(count), state(tab) == full));
        println!("{count}: {:?}, {:?}", results.last(), state(tab));
    }
    // A place that is no folder on a disk comes back too.
    let closed = focused();
    let claimed = press_claimed(false, W);
    let gone = wait_for(|| (!is_explorer(closed)).then_some(()));
    wait_for(|| is_claimed(true, T).then_some(()));
    let claimed = claimed && press_claimed(true, T);
    let back = wait_for(|| (on_it().len() == 2 && host.has_tabs(3)).then_some(()));
    // Only this test's own can be open, as checked above.
    for window in on_it() {
        tabnest_win::test_hooks::close(window).unwrap();
    }
    soon("closed", || on_it().is_empty());
    assert_eq!(results, [(2, true, true), (3, true, true)]);
    assert!(claimed && gone.is_some(), "the shortcuts");
    assert!(back.is_some(), "Quick access didn't come back");
}

/// Also on another display than the one where Explorer opens them, and two in a row.
#[test]
fn new_tabs_keep_the_window_maximized() {
    let com = Com::start().unwrap();
    let shortcut = Shortcut::register().unwrap();
    let data = DataFolder::new("maximized").unwrap();
    let first = TestWindow::open(&com).unwrap();
    first.move_to(60, 60).unwrap();
    let host = Host::start(&data, &[first.id]);
    soon("a strip", || host.strip_is_on(first.id));
    tabs::maximize(&first.identity().unwrap());
    // For a moment Windows calls it maximized while it still has its old size.
    let is_maximized =
        |w: WindowId| matches!(state(w), Some(State::Maximized(all)) if all.width > 700);
    soon("maximized", || {
        is_maximized(first.id) && host.strip_is_on(first.id)
    });

    let full = state(first.id);
    let stays = |what: &str, tab: WindowId, count: usize| {
        soon(what, || focused() == tab && host.has_tabs(count));
        assert_eq!(state(tab), full, "{what}: another size or display");
        soon("a strip on it", || host.strip_is_on(tab));
    };
    // Each has settled before the next one, because `new_tab` waits.
    let second = new_tab(&com, &data, || host.click_plus(&shortcut));
    stays("the first +", second.id, 2);
    let third = new_tab(&com, &data, || host.click_plus(&shortcut));
    stays("the second +", third.id, 3);

    // The next one is asked for while this one is still on its way.
    let mut last = None;
    let fourth = new_tab(&com, &data, || {
        host.click_plus(&shortcut);
        soon("one more tab", || focused() != third.id);
        last = Some(new_tab(&com, &data, || host.click_plus(&shortcut)));
    });
    // Explorer sometimes shows the later one first. They show the same folder, so either may be in front.
    let last = last.unwrap();
    let pair = [fourth.id, last.id];
    soon("two in a row", || {
        host.has_tabs(5) && pair.contains(&focused())
    });
    let mut seen = Vec::new();
    for place in [3, 4] {
        host.click_tab(&shortcut, place, 5);
        soon("another of the two", || {
            pair.contains(&focused()) && !seen.contains(&focused())
        });
        std::thread::sleep(Duration::from_millis(700));
        let tab = focused();
        assert!(pair.contains(&tab), "the focus went elsewhere");
        stays("one of the two", tab, 5);
        seen.push(tab);
    }
}

/// Watches the middle of a maximized window during a switch between two windows that look the same.
/// Returns how much of it looked like neither, in thousandths, for every picture.
fn odd_pictures(switch: impl FnOnce()) -> Vec<usize> {
    let look = || screen_colours(0, 30, 1200, 600).unwrap();
    let before = look();
    let start = Instant::now();
    switch();
    let mut seen = Vec::new();
    while start.elapsed() < Duration::from_millis(900) {
        seen.push(look());
    }
    let after = look();
    let odd = |picture: &Vec<u32>| {
        let pixels = picture.iter().zip(before.iter().zip(&after));
        let odd = pixels.filter(|(now, (old, new))| now != old && now != new);
        odd.count() * 1000 / picture.len()
    };
    seen.iter().map(odd).collect()
}

/// The owner saw each tab grow from its small size, the first time it was shown after maximizing.
#[test]
fn tabs_do_not_grow_when_first_shown_maximized() {
    let com = Com::start().unwrap();
    let windows = [(); 4].map(|()| TestWindow::open(&com).unwrap());
    let ids = windows.each_ref().map(|w| w.id);
    for window in &windows {
        window.move_to(60, 60).unwrap();
    }
    std::thread::sleep(Duration::from_millis(500));
    let shortcut = Shortcut::register().unwrap();
    let data = DataFolder::new("grow").unwrap();
    let host = Host::start(&data, &ids);
    soon("grouped", || host.has_tabs(4) && host.strip_is_on(ids[0]));
    host.click_tab(&shortcut, 0, 4);
    soon("the first tab has the focus", || focused() == ids[0]);
    tabs::maximize(&windows[0].identity().unwrap());
    // For a moment Windows calls it maximized while it still has its old size.
    let is_maximized =
        |w: WindowId| matches!(state(w), Some(State::Maximized(all)) if all.width > 700);
    soon("maximized", || {
        is_maximized(ids[0]) && host.strip_is_on(ids[0])
    });
    std::thread::sleep(Duration::from_millis(1500));

    let switch = |tab: usize| {
        let odd = odd_pictures(|| host.click_tab(&shortcut, tab, 4));
        soon("switched", || {
            focused() == ids[tab] && is_maximized(ids[tab]) && host.strip_is_on(ids[tab])
        });
        std::thread::sleep(Duration::from_millis(300));
        odd.into_iter().max().unwrap_or(0)
    };
    let first = [1, 2, 3, 0].map(switch);

    // The same after the window was away.
    let active = windows[0].identity().unwrap();
    tabs::minimize(&active);
    soon("all minimized", || {
        ids.iter().all(|w| state(*w) == Some(State::Minimized))
    });
    std::thread::sleep(Duration::from_millis(700));
    tabs::maximize(&active);
    soon("back", || is_maximized(ids[0]) && host.strip_is_on(ids[0]));
    std::thread::sleep(Duration::from_millis(1000));
    let again = [1, 2, 3, 0].map(switch);
    println!("odd parts in thousandths: {first:?}, after minimizing {again:?}");
    // It was 485 or more. A few buttons may light up.
    assert!(first.iter().chain(&again).all(|odd| *odd < 50));
}

#[test]
fn shortcuts_switch_tabs_and_belong_to_them_only() {
    let com = Com::start().unwrap();
    let windows = [(); 3].map(|()| TestWindow::open(&com).unwrap());
    let ids = windows.each_ref().map(|w| w.id);
    for window in &windows {
        window.move_to(60, 60).unwrap();
    }
    std::thread::sleep(Duration::from_millis(500));
    let shortcut = Shortcut::register().unwrap();
    let elsewhere = Elsewhere::open().unwrap();
    let go_elsewhere = || {
        assert!((0..3).any(|_| shortcut.press()));
        assert!(elsewhere.focus(), "the focus did not move");
    };
    go_elsewhere();
    let data = DataFolder::new("shortcuts").unwrap();
    let host = Host::start(&data, &ids);
    soon("grouped", || host.strip_is_on(ids[0]));
    go_elsewhere();
    std::thread::sleep(Duration::from_millis(700));
    assert!(
        !is_claimed(false, T),
        "claimed while another program has the focus"
    );

    host.click_tab(&shortcut, 0, 3);
    let press = |what: &str, shift: bool, key: u16, wanted: usize| {
        soon("claimed", || is_claimed(shift, key));
        let start = Instant::now();
        assert!(press_claimed(shift, key), "{what} is not claimed");
        soon(what, || focused() == ids[wanted] && in_front(ids[wanted]));
        println!("{what}: {:?}", start.elapsed());
        soon("the strip follows", || host.strip_is_on(ids[wanted]));
    };
    press("Ctrl+Tab", false, TAB, 1);
    press("Ctrl+Tab again", false, TAB, 2);
    press("Ctrl+Tab round to the first", false, TAB, 0);
    press("Ctrl+Shift+Tab round to the last", true, TAB, 2);
    press("Ctrl+2", false, 0x32, 1);
    press("Ctrl+9 for the last", false, 0x39, 2);
    press("Ctrl+1", false, 0x31, 0);
    press("Ctrl+7, which has no tab", false, 0x37, 0);

    let mut times: Vec<_> = (0..20)
        .map(|_| {
            host.click_tab(&shortcut, 0, 3);
            soon("claimed again", || is_claimed(false, T));
            go_elsewhere();
            let start = Instant::now();
            while is_claimed(false, T) {
                assert!(start.elapsed() < Duration::from_secs(2), "never given back");
            }
            start.elapsed()
        })
        .collect();
    times.sort_unstable();
    println!(
        "given back after: middle {:?}, longest {:?}",
        times[10], times[19]
    );
    assert!(times[19] < Duration::from_millis(50), "given back too late");

    // Closing hands over to the right neighbour, although the first tab was used last.
    host.click_tab(&shortcut, 0, 3);
    press("Ctrl+2 again", false, 0x32, 1);
    let second = windows[1].identity().unwrap();
    tabs::maximize(&second);
    soon("maximized", || {
        matches!(state(ids[1]), Some(State::Maximized(_))) && host.strip_is_on(ids[1])
    });
    std::thread::sleep(Duration::from_millis(700));
    assert!(
        press_claimed(false, W),
        "Ctrl+W is not claimed; the focus is on {:?} ({}), the tabs are {ids:?}",
        focused(),
        kind(focused())
    );
    let done = wait_for(|| {
        let maximized = matches!(state(ids[2]), Some(State::Maximized(_)));
        (focused() == ids[2] && maximized && host.strip_is_on(ids[2])).then_some(())
    });
    assert!(
        done.is_some(),
        "the right neighbour: focus {}, {:?}; the first tab: focus {}, {:?}; strip {:?}",
        focused() == ids[2],
        state(ids[2]),
        focused() == ids[0],
        state(ids[0]),
        host.strip()
    );
    soon("the second tab closed", || !is_explorer(ids[1]));
    std::thread::sleep(Duration::from_millis(700));
    assert!(is_explorer(ids[0]) && focused() == ids[2], "after closing");

    // Closed by something else, as with Alt+F4: the last tab takes over.
    windows[2].close().unwrap();
    soon("the last tab takes over", || {
        let maximized = matches!(state(ids[0]), Some(State::Maximized(_)));
        focused() == ids[0] && maximized && host.strip_is_on(ids[0])
    });
}

const ENTER: u16 = 0x0D;
const ESC: u16 = 0x1B;

#[test]
fn a_tab_can_show_an_emoji_until_it_closes() {
    let com = Com::start().unwrap();
    let windows = [(); 3].map(|()| TestWindow::open(&com).unwrap());
    let ids = windows.each_ref().map(|w| w.id);
    for window in &windows {
        window.move_to(60, 60).unwrap();
    }
    std::thread::sleep(Duration::from_millis(500));
    let shortcut = Shortcut::register().unwrap();
    let elsewhere = Elsewhere::open().unwrap();
    let data = DataFolder::new("emoji").unwrap();
    let host = Host::start(&data, &ids);
    soon("grouped", || host.has_tabs(3) && host.strip_is_on(ids[0]));
    host.click_tab(&shortcut, 0, 3);
    soon("the first tab has the focus", || focused() == ids[0]);
    let places = ids.map(state);
    let width = |tab| {
        let (left, right) = host.tab(tab, 3);
        right - left
    };
    let named = width(0);

    // Esc and a click elsewhere change nothing.
    let open = host.open_emoji_box(&shortcut, 1, 3);
    // Otherwise Ctrl+T would open a tab instead of reaching the box.
    soon("shortcuts given back", || !is_claimed(false, T));
    answer_emoji_box(open, Some("📚"), ESC).unwrap();
    soon("closed, and the focus is back", || {
        host.has_no_box() && focused() == ids[0]
    });
    host.open_emoji_box(&shortcut, 1, 3);
    assert!((0..3).any(|_| shortcut.press()));
    assert!(elsewhere.focus(), "the focus did not move");
    soon("closed by a click elsewhere", || host.has_no_box());
    std::thread::sleep(Duration::from_millis(300));
    assert!(!ids.contains(&focused()), "it took the focus back");
    assert_eq!(host.emoji(3), [false; 3]);

    // Text is refused, and then an emoji is taken.
    host.click_tab(&shortcut, 0, 3);
    soon("the first tab again", || focused() == ids[0]);
    let open = host.open_emoji_box(&shortcut, 1, 3);
    answer_emoji_box(open, Some("Hello"), ENTER).unwrap();
    std::thread::sleep(Duration::from_millis(300));
    assert_eq!(emoji_box(host.0.id()), Some(open), "text was taken");
    picture("emoji-box", ids[0]);
    answer_emoji_box(open, Some("📚"), ENTER).unwrap();
    soon("the second tab shows it", || {
        host.has_no_box() && focused() == ids[0] && host.emoji(3) == [false, true, false]
    });
    // It is narrower, and the others get the room.
    assert!(width(1) < named / 2 && width(0) > named, "{named}");
    assert_eq!(ids.map(state), places, "a window moved");
    std::thread::sleep(Duration::from_millis(300));
    picture("emoji", ids[0]);
    emoji_stays_with_its_tab(&host, &shortcut, ids);

    // A closed tab takes its emoji along, and the next one starts with its name.
    windows[1].close().unwrap();
    soon("closed", || {
        host.on(focused()).has_tabs(2) && host.emoji(2) == [false; 2]
    });
}

/// If that list took the focus, the box would close before the user could pick anything.
#[test]
fn windows_own_emoji_list_leaves_the_box_open() {
    let com = Com::start().unwrap();
    let window = TestWindow::open(&com).unwrap();
    let shortcut = Shortcut::register().unwrap();
    let data = DataFolder::new("list").unwrap();
    let host = Host::start(&data, &[window.id]);
    soon("one tab", || {
        host.has_tabs(1) && host.strip_is_on(window.id)
    });
    host.click_tab(&shortcut, 0, 1);
    soon("it has the focus", || focused() == window.id);
    // The list doesn't always open. Then the Esc reaches the box and closes it, which says nothing yet.
    let open = (0..5).find_map(|_| {
        let open = host.open_emoji_box(&shortcut, 0, 1);
        assert!(windows_emoji_list(open, true));
        std::thread::sleep(Duration::from_secs(2));
        println!("the focus is on {}", kind(focused()));
        picture("emoji-list", window.id);
        assert_eq!(emoji_box(host.0.id()), Some(open), "the box closed");
        assert!(windows_emoji_list(open, false), "the box lost the focus");
        std::thread::sleep(Duration::from_millis(500));
        // If the list took the Esc, the box is still there.
        (emoji_box(host.0.id()) == Some(open)).then_some(open)
    });
    let open = open.expect("the list never opened");
    answer_emoji_box(open, Some("⭐"), ENTER).unwrap();
    soon("the emoji shows", || host.emoji(1) == [true]);
}

/// Through a switch, a double-click on it, another place, a window of its own and a pause.
fn emoji_stays_with_its_tab(host: &Host, shortcut: &Shortcut, ids: [WindowId; 3]) {
    // Where its × will be. The second click comes at once.
    let end = host.tab(1, 3).1 - 10;
    host.click(shortcut, end, Button::Left);
    soon("active", || focused() == ids[1] && host.strip_is_on(ids[1]));
    host.click(shortcut, end, Button::Left);
    std::thread::sleep(Duration::from_millis(700));
    assert!(is_explorer(ids[1]), "a double-click closed the tab");

    host.drag(shortcut, 1, 3, host.before(0, 3), End::Drop);
    soon("first in the row", || {
        host.order() == [ids[1], ids[0], ids[2]] && host.emoji(3) == [true, false, false]
    });
    host.choose(shortcut, host.tab(0, 3).0 + 15, 'm');
    soon("a window of its own", || {
        host.on(ids[1]).has_tabs(1) && host.emoji(1) == [true]
    });
    host.choose_at_icon(shortcut, 'p');
    soon("paused", || host.strip().is_none());
    host.choose_at_icon(shortcut, 'r');
    let its_place = || host.order().iter().position(|w| *w == ids[1]);
    soon("back after a pause", || {
        host.on(focused()).has_tabs(3)
            && its_place().is_some_and(|at| host.emoji(3)[at])
            && host.emoji(3).iter().filter(|e| **e).count() == 1
    });

    let at = its_place().unwrap();
    let there = host.tab(at, 3).0 + 15;
    host.choose(shortcut, there, 'r');
    soon("removed", || host.emoji(3) == [false; 3]);
    let open = host.open_emoji_box(shortcut, at, 3);
    answer_emoji_box(open, Some("❤️"), ENTER).unwrap();
    soon("another one", || host.emoji(3)[at]);
}

/// Nothing opens there. The menu is only for tabs.
fn right_click_beside_the_tabs(host: &Host, shortcut: &Shortcut) {
    let (left, width) = layout::plus(host.strip().unwrap().width, host.dpi());
    let plus = u16::try_from(left + width / 2).unwrap();
    host.click(shortcut, plus, Button::Right);
    std::thread::sleep(Duration::from_millis(500));
    assert!(!tabnest_win::test_hooks::has_menu(host.0.id()), "a menu");
}

#[test]
fn the_menu_moves_a_tab_out_closes_one_and_quits() {
    let com = Com::start().unwrap();
    let before = settled_taskbar(&com);
    let windows = [(); 3].map(|()| TestWindow::open(&com).unwrap());
    let ids = windows.each_ref().map(|w| w.id);
    // The second one opened right where the tabs will be, the third somewhere else.
    for (window, at) in windows.iter().zip([60, 60, 240]) {
        window.move_to(at, 60).unwrap();
    }
    std::thread::sleep(Duration::from_millis(500));
    let shortcut = Shortcut::register().unwrap();
    let data = DataFolder::new("menu").unwrap();
    let mut host = Host::start(&data, &ids);
    soon("grouped", || {
        host.strip_is_on(ids[0]) && state(ids[0]) == state(ids[2])
    });
    let left = |w: WindowId| match state(w) {
        Some(State::Normal(at)) => at.left,
        _ => i32::MIN,
    };

    // A menu closed without a choice changes nothing and gives the focus back.
    host.click_tab(&shortcut, 0, 3);
    soon("the first tab has the focus", || focused() == ids[0]);
    let x = host.tab(1, 3).0 + 15;
    host.choose(&shortcut, x, '\u{1b}');
    soon("the focus is back", || focused() == ids[0]);
    assert!(host.strip_is_on(ids[0]) && ids.iter().all(|w| is_explorer(*w)));

    right_click_beside_the_tabs(&host, &shortcut);
    assert!(focused() == ids[0], "the focus moved");

    host.choose(&shortcut, x, 'm');
    let out = || [focused() == ids[1], in_front(ids[1]), left(ids[1]) == 100];
    assert!(
        wait_for(|| (out() == [true; 3]).then_some(())).is_some(),
        "moved out: focus, front, place: {:?}; {:?}, tabs {:?}",
        out(),
        state(ids[1]),
        state(ids[0])
    );
    soon("two taskbar buttons", || {
        explorer_windows_on_taskbar(&com) == Ok(before + 2)
    });
    std::thread::sleep(Duration::from_millis(700));
    assert_eq!(left(ids[0]), 60, "the tabs moved");
    assert!(host.strip_is_on(ids[0]), "the tabs lost their strip");
    soon("its own strip and shortcuts", || {
        host.on(ids[1]).has_tabs(1) && is_claimed(false, T) && host.strip_shows(ids[1])
    });
    assert!(host.on(ids[0]).has_tabs(2), "the tabs kept three");

    // It stays on its own, also after it was away for a while.
    let own = windows[1].identity().unwrap();
    tabs::minimize(&own);
    soon("minimized alone", || {
        state(ids[1]) == Some(State::Minimized) && left(ids[0]) == 60
    });
    tabs::restore(&own);
    soon("back", || left(ids[1]) == 100);
    std::thread::sleep(Duration::from_millis(700));
    assert_eq!(explorer_windows_on_taskbar(&com), Ok(before + 2));

    // The active one, maximized, goes back to where it was. The other tab takes over, maximized.
    host.on(ids[0]).click_tab(&shortcut, 1, 2);
    soon("the third tab is active", || {
        focused() == ids[2] && host.strip_is_on(ids[2])
    });
    host.on(ids[2]);
    tabs::maximize(&windows[2].identity().unwrap());
    soon("maximized", || {
        matches!(state(ids[2]), Some(State::Maximized(_))) && host.strip_is_on(ids[2])
    });
    let x = host.tab(1, 2).0 + 15;
    host.choose(&shortcut, x, 'm');
    let back = || [focused() == ids[2], left(ids[2]) == 240];
    assert!(
        wait_for(|| (back() == [true; 2]).then_some(())).is_some(),
        "the third: focus, place: {:?}; front {:?} of {ids:?}, strip {:?}; {:?}, tabs {:?}",
        back(),
        focused(),
        host.strip(),
        state(ids[2]),
        state(ids[0])
    );
    soon("the first took over", || {
        matches!(state(ids[0]), Some(State::Maximized(_)))
            && host.strip_is_on(ids[0])
            && host.on(ids[0]).has_tabs(1)
    });
    soon("three buttons", || {
        explorer_windows_on_taskbar(&com) == Ok(before + 3)
    });

    host.choose(&shortcut, 15, 'c');
    soon("the first closed", || {
        !is_explorer(ids[0]) && strips_of(host.0.id()).len() == 2
    });
    assert!(
        is_explorer(ids[1]) && is_explorer(ids[2]),
        "another one closed"
    );

    let next = TestWindow::open(&com).unwrap();
    soon("a new folder still becomes a tab", || {
        host.strip_is_on(next.id) && host.on(next.id).has_tabs(2)
    });
    host.choose_at_icon(&shortcut, 'q');
    assert!(host.0.wait().unwrap().success());
    assert!(is_explorer(next.id), "quitting closed a folder");
}

/// Two windows with tabs side by side: each keeps to its own.
#[test]
fn every_window_with_tabs_has_its_own_strip() {
    let com = Com::start().unwrap();
    let before = settled_taskbar(&com);
    let windows = [(); 3].map(|()| TestWindow::open(&com).unwrap());
    let ids = windows.each_ref().map(|w| w.id);
    for (window, at) in windows.iter().zip([20, 20, 320]) {
        window.move_to(at, at).unwrap();
    }
    std::thread::sleep(Duration::from_millis(500));
    let shortcut = Shortcut::register().unwrap();
    let data = DataFolder::new("strips").unwrap();
    let mut host = Host::start(&data, &ids);
    soon("grouped", || {
        host.strip_is_on(ids[0]) && state(ids[0]) == state(ids[2])
    });

    let x = host.tab(2, 3).0 + 15;
    host.choose(&shortcut, x, 'm');
    soon("the third has its own strip", || {
        focused() == ids[2] && host.on(ids[2]).has_tabs(1) && host.on(ids[0]).has_tabs(2)
    });

    // A folder opened from elsewhere joins the window used last.
    let fourth = TestWindow::open(&com).unwrap();
    soon("it joined the third", || {
        host.strip_is_on(fourth.id)
            && state(fourth.id) == state(ids[2])
            && host.on(fourth.id).has_tabs(2)
    });
    assert!(host.on(ids[0]).has_tabs(2), "the first window changed");

    // The + belongs to the strip it is on, although the other one was used last.
    host.on(ids[0]);
    let fifth = new_tab(&com, &data, || host.click_plus(&shortcut));
    soon("the + opened a tab in the first window", || {
        state(fifth.id) == state(ids[0]) && host.on(fifth.id).has_tabs(3)
    });
    assert!(host.on(fourth.id).has_tabs(2), "the second window changed");
    assert_eq!(explorer_windows_on_taskbar(&com), Ok(before + 2));

    // The shortcuts go round within the window that has the focus.
    let press = |key: u16, wanted: WindowId| {
        soon("claimed", || is_claimed(false, key));
        assert!(press_claimed(false, key));
        soon("the next tab", || focused() == wanted && in_front(wanted));
    };
    press(TAB, ids[0]);
    press(TAB, ids[1]);
    host.on(fourth.id).click_tab(&shortcut, 0, 2);
    soon("the other window", || {
        focused() == ids[2] && in_front(ids[2])
    });
    soon("both strips can be seen", || {
        host.strip_shows(ids[2]) && host.strip_shows(ids[1])
    });
    std::thread::sleep(Duration::from_millis(700));
    assert!(
        host.strip_shows(ids[2]) && host.strip_shows(ids[1]),
        "one went away"
    );
    press(TAB, fourth.id);
    press(TAB, ids[2]);

    // Its strip goes with its last tab, and the other one stays.
    soon("claimed", || is_claimed(false, W));
    assert!(press_claimed(false, W));
    soon("one closed", || {
        !is_explorer(ids[2]) && host.on(fourth.id).has_tabs(1)
    });
    soon("claimed", || is_claimed(false, W));
    assert!(press_claimed(false, W));
    soon("its strip went", || {
        !is_explorer(fourth.id) && strips_of(host.0.id()).len() == 1
    });
    assert!(host.on(ids[1]).has_tabs(3));
    assert_eq!(explorer_windows_on_taskbar(&com), Ok(before + 1));

    host.0.kill().unwrap();
    soon("a crash gives all back", || {
        explorer_windows_on_taskbar(&com) == Ok(before + 3)
    });
}

#[test]
fn pausing_gives_every_window_back() {
    let com = Com::start().unwrap();
    let before = settled_taskbar(&com);
    let windows = [(); 3].map(|()| TestWindow::open(&com).unwrap());
    let ids = windows.each_ref().map(|w| w.id);
    for (window, at) in windows.iter().zip([20, 120, 320]) {
        window.move_to(at, at / 2).unwrap();
    }
    std::thread::sleep(Duration::from_millis(500));
    let places = ids.map(state);
    let shortcut = Shortcut::register().unwrap();
    let data = DataFolder::new("pause").unwrap();
    let mut host = Host::start(&data, &ids);
    let grouped = || {
        host.has_tabs(3)
            && host.strip_shows(ids[0])
            && ids.iter().all(|w| state(*w) == places[0])
            && explorer_windows_on_taskbar(&com) == Ok(before + 1)
    };
    let given_back = || {
        ids.map(state) == places
            && host.strip().is_none()
            && !is_claimed(false, TAB)
            && explorer_windows_on_taskbar(&com) == Ok(before + 3)
    };
    for round in 0..10 {
        soon(&format!("grouped, round {round}"), grouped);
        host.choose_at_icon(&shortcut, 'p');
        soon(&format!("given back, round {round}"), given_back);
        if round == 9 {
            break;
        }
        host.choose_at_icon(&shortcut, 'r');
    }

    // A folder opened during a pause is left alone.
    let fourth = TestWindow::open(&com).unwrap();
    std::thread::sleep(Duration::from_millis(700));
    assert!(host.strip().is_none(), "a strip appeared during the pause");
    fourth.close().unwrap();

    // A closed window doesn't come back as a tab.
    windows[2].close().unwrap();
    host.choose_at_icon(&shortcut, 'r');
    soon("grouped without the closed one", || host.has_tabs(2));
    host.choose_at_icon(&shortcut, 'p');
    let two = [ids[0], ids[1]];
    let back = || two.map(state) == [places[0], places[1]];
    soon("given back once more", back);
    host.0.kill().unwrap();
    std::thread::sleep(Duration::from_millis(700));
    assert!(back(), "a crash during the pause moved a window");
    assert_eq!(explorer_windows_on_taskbar(&com), Ok(before + 2));
}

#[test]
fn another_copy_can_ask_it_to_quit() {
    let com = Com::start().unwrap();
    let before = settled_taskbar(&com);
    let windows = [(); 2].map(|()| TestWindow::open(&com).unwrap());
    let ids = windows.each_ref().map(|w| w.id);
    windows[0].move_to(20, 20).unwrap();
    windows[1].move_to(300, 200).unwrap();
    std::thread::sleep(Duration::from_millis(500));
    let places = ids.map(state);
    let shortcut = Shortcut::register().unwrap();
    let data = DataFolder::new("quit").unwrap();
    let mut host = Host::start(&data, &ids);
    soon("grouped", || host.has_tabs(2) && state(ids[1]) == places[0]);

    let first = running(&data.name()).unwrap();
    first.hello();
    std::thread::sleep(Duration::from_millis(300));
    assert!(host.has_tabs(2), "a second start changed something");

    // An open menu must not keep it waiting.
    assert!((0..3).any(|_| shortcut.press()));
    tabnest_win::test_hooks::click_tray(host.0.id()).unwrap();
    soon("a menu", || tabnest_win::test_hooks::has_menu(host.0.id()));
    let start = Instant::now();
    assert!(first.quit(Duration::from_secs(10)), "it didn't quit");
    println!("ms to quit: {}", start.elapsed().as_millis());
    assert!(host.0.wait().unwrap().success());
    // Everything is done by then, also the guard: its lock file can go.
    std::fs::remove_file(data.path().join("tabnest.lock")).unwrap();
    // Explorer moves its windows itself, a moment after it was asked.
    let late = soon("every window is back", || {
        ids.map(state) == places && explorer_windows_on_taskbar(&com) == Ok(before + 2)
    });
    println!("ms until the windows were back: {}", late.as_millis());
    assert!(late < Duration::from_secs(1), "too late: {late:?}");
    assert!(running(&data.name()).is_none());

    // Closing only the strip would hide the other tab, so that quits as well.
    let mut host = Host::start(&data, &ids);
    soon("grouped again", || {
        host.has_tabs(2) && state(ids[1]) == places[0]
    });
    let (strip, _) = host.strip_id().unwrap();
    tabnest_win::test_hooks::close(strip).unwrap();
    soon("it quits", || host.0.try_wait().unwrap().is_some());
    soon("every window is back again", || {
        ids.map(state) == places && explorer_windows_on_taskbar(&com) == Ok(before + 2)
    });
}

#[test]
fn opened_folders_can_stay_windows_of_their_own() {
    let com = Com::start().unwrap();
    let before = settled_taskbar(&com);
    let first = TestWindow::open(&com).unwrap();
    first.move_to(20, 20).unwrap();
    std::thread::sleep(Duration::from_millis(500));
    let shortcut = Shortcut::register().unwrap();
    let data = DataFolder::new("setting").unwrap();
    let host = Host::start(&data, &[first.id]);
    soon("grouped", || host.on(first.id).has_tabs(1));
    host.choose_at_icon(&shortcut, 'o');
    let file = data.path().join("settings.txt");
    soon("saved", || {
        std::fs::read_to_string(&file).is_ok_and(|text| text.contains(": no"))
    });

    let second = TestWindow::open(&com).unwrap();
    second.move_to(400, 250).unwrap();
    soon("it has a strip of its own", || {
        host.on(second.id).has_tabs(1) && host.on(first.id).has_tabs(1)
    });
    assert_eq!(explorer_windows_on_taskbar(&com), Ok(before + 2));

    // The + still makes a tab in its own window.
    host.on(first.id);
    let third = new_tab(&com, &data, || host.click_plus(&shortcut));
    soon("the + made a tab", || {
        state(third.id) == state(first.id) && host.on(third.id).has_tabs(2)
    });
    assert!(host.on(second.id).has_tabs(1), "it joined the wrong window");

    host.choose_at_icon(&shortcut, 'o');
    soon("saved again", || {
        std::fs::read_to_string(&file).is_ok_and(|text| text.contains(": yes"))
    });
    let fourth = TestWindow::open(&com).unwrap();
    soon("folders become tabs again", || {
        host.on(fourth.id).has_tabs(3)
    });
}

/// Dragged with messages, so the owner's mouse pointer stays where it is.
#[test]
fn tabs_can_be_dragged() {
    let com = Com::start().unwrap();
    let before = settled_taskbar(&com);
    let windows = [(); 3].map(|()| TestWindow::open(&com).unwrap());
    let ids = windows.each_ref().map(|w| w.id);
    for window in &windows {
        window.move_to(20, 20).unwrap();
    }
    std::thread::sleep(Duration::from_millis(500));
    let shortcut = Shortcut::register().unwrap();
    let data = DataFolder::new("drag").unwrap();
    let mut host = Host::start(&data, &ids);
    soon("grouped", || {
        host.strip_is_on(ids[0]) && host.order() == ids
    });

    // Within the strip. The dragged tab is shown, as after a click.
    let (left, y) = host.before(0, 3);
    let after_all = (left + 3 * i32::from(host.tab(0, 3).1) - 20, y);
    host.drag(&shortcut, 0, 3, after_all, End::Drop);
    let moved = [ids[1], ids[2], ids[0]];
    soon("the first tab went last", || {
        host.order() == moved && focused() == ids[0]
    });

    // Esc takes it back, and letting go after that does nothing. Nothing moves before the drop.
    host.drag(&shortcut, 2, 3, (left + 40, y), End::Hold);
    std::thread::sleep(Duration::from_millis(300));
    picture("dragging", ids[0]);
    assert_eq!(host.order(), moved, "it moved before the drop");
    assert!(press_claimed_escape(), "Esc wasn't claimed");
    soon("Esc given back", || !is_escape_claimed());
    let_go(host.strip_id().unwrap().0).unwrap();
    std::thread::sleep(Duration::from_millis(300));
    assert_eq!(host.order(), moved, "Esc didn't stop it");
    assert_eq!(explorer_windows_on_taskbar(&com), Ok(before + 1));

    // Out of the strip: a window of its own, where it was dropped and with the same size.
    host.drag(&shortcut, 1, 3, (500, 300), End::Drop);
    soon("it has its own strip", || {
        focused() == ids[2]
            && host.on(ids[2]).has_tabs(1)
            && host.strip_shows(ids[2])
            && host.on(ids[1]).order() == [ids[1], ids[0]]
    });
    let Some(State::Normal(own)) = state(ids[2]) else {
        panic!("not a normal window")
    };
    assert_eq!((own.width, own.height), (700, 450));
    assert!(
        (own.left..own.left + 200).contains(&500),
        "not at the pointer: {own:?}"
    );
    assert_eq!(left_of(ids[0]), 20, "the others moved");
    soon("two buttons", || {
        explorer_windows_on_taskbar(&com) == Ok(before + 2)
    });

    // Its only tab takes the window along, also to another display.
    let other = [-600, 1500].into_iter().find(|x| {
        room_at(*x, 300).is_some_and(|room| (room.left..room.left + room.width).contains(x))
    });
    let x = other.unwrap_or(560);
    println!("another display: {}", other.is_some());
    host.on(ids[2]).drag(&shortcut, 0, 1, (x, 250), End::Drop);
    soon("the window came along", || {
        (x - 200..x).contains(&left_of(ids[2])) && host.strip_is_on(ids[2])
    });
    assert!(host.has_tabs(1));

    // Into the other strip, between its two tabs.
    let to = host.on(ids[1]).before(1, 2);
    host.on(ids[2]).drag(&shortcut, 0, 1, to, End::Drop);
    soon("it joined between them", || {
        host.on(ids[2]).order() == [ids[1], ids[2], ids[0]]
            && focused() == ids[2]
            && state(ids[2]) == state(ids[0])
            && host.strip_shows(ids[2])
    });
    assert_eq!(strips_of(host.0.id()).len(), 1, "an empty strip stayed");
    soon("one button", || {
        explorer_windows_on_taskbar(&com) == Ok(before + 1)
    });

    // A crash in the middle of a drag still gives everything back.
    host.drag(&shortcut, 0, 3, (500, 300), End::Hold);
    soon("dragging", is_escape_claimed);
    host.0.kill().unwrap();
    soon("a crash gives all back", || {
        explorer_windows_on_taskbar(&com) == Ok(before + 3)
    });
}

/// Resizes `active` in many small steps, as a drag at its corner does. Returns how long the steps took in
/// microseconds, sorted, and in how many of them another tab stuck out.
fn drag_the_corner(active: WindowId, others: &[WindowId]) -> (Vec<u128>, usize) {
    let mut stuck_out = 0;
    let mut times: Vec<_> = (0..100)
        .map(|step: i32| {
            let smaller = 10 * (50 - (step - 50).abs());
            let start = Instant::now();
            resize(active, 1200 - smaller, 640 - smaller / 2).unwrap();
            let time = start.elapsed().as_micros();
            // A mouse reports about this often.
            std::thread::sleep(Duration::from_millis(8));
            let Some(State::Normal(front)) = state(active) else {
                panic!("not at its normal size");
            };
            stuck_out +=
                usize::from(others.iter().any(
                    |w| matches!(state(*w), Some(State::Normal(at)) if overhang(front, at) > 0),
                ));
            time
        })
        .collect();
    times.sort_unstable();
    (times, stuck_out)
}

/// How many pixels of `back` show beyond the edges of `front`. None if it is below the screen.
fn overhang(front: Area, back: Area) -> i32 {
    if back.top >= screen_bottom() {
        return 0;
    }
    [
        front.left - back.left,
        front.top - back.top,
        back.left + back.width - front.left - front.width,
        back.top + back.height - front.top - front.height,
    ]
    .into_iter()
    .max()
    .unwrap()
    .max(0)
}

/// Drags `active` around in 120 fast steps. Returns how long each step took in microseconds, sorted, how
/// often another tab stuck out when looking all the time, in percent, and how far at most.
fn drag_the_window(active: WindowId, others: &[WindowId]) -> (Vec<u128>, usize, i32) {
    let (mut looks, mut seen, mut most) = (0, 0, 0);
    let mut times = vec![];
    for step in 0..120 {
        // Round in a circle, 40 pixels at a time.
        let angle = f64::from(step) * std::f64::consts::TAU / 40.0;
        #[allow(clippy::cast_possible_truncation, reason = "a few hundred pixels")]
        let at = |from: f64, part: f64| (from + 255.0 * part).round() as i32;
        let start = Instant::now();
        shift(active, at(300.0, angle.sin()), at(270.0, -angle.cos())).unwrap();
        times.push(start.elapsed().as_micros());
        // Until the next picture on the screen.
        while start.elapsed() < Duration::from_millis(16) {
            let Some(State::Normal(front)) = state(active) else {
                panic!("not at its normal size");
            };
            let out = others.iter().filter_map(|w| match state(*w) {
                Some(State::Normal(back)) => Some(overhang(front, back)),
                _ => None,
            });
            let out = out.max().unwrap_or(0);
            looks += 1;
            seen += usize::from(out > 0);
            most = most.max(out);
            std::thread::sleep(Duration::from_micros(500));
        }
    }
    times.sort_unstable();
    (times, seen * 100 / looks, most)
}

#[test]
fn hidden_tabs_never_trail_behind_a_dragged_window() {
    let com = Com::start().unwrap();
    let windows = [(); 5].map(|()| TestWindow::open(&com).unwrap());
    let ids = windows.each_ref().map(|w| w.id);
    for window in &windows {
        window.move_to(40, 40).unwrap();
    }
    std::thread::sleep(Duration::from_millis(1500));
    let show = |what: &str, (times, seen, most): &(Vec<u128>, usize, i32)| {
        let (middle, slow, worst) = (times[60], times[108], times[119]);
        println!("{what}: middle {middle} us, slow {slow} us, worst {worst} us");
        println!("   a hidden tab stuck out {seen}% of the time, at most {most} px");
    };
    let old = ids.map(|w| tabs::place(w).unwrap());
    let data = DataFolder::new("trail").unwrap();
    let alone = drag_the_window(ids[0], &[]);
    show("without TabNest", &alone);
    std::thread::sleep(Duration::from_millis(300));
    let mut host = Host::start(&data, &ids);
    let lined_up = || ids.iter().all(|w| state(*w) == state(ids[0]));
    soon("grouped", || {
        host.has_tabs(5) && host.strip_is_on(ids[0]) && lined_up()
    });
    std::thread::sleep(Duration::from_millis(700));
    let grouped = drag_the_window(ids[0], &ids[1..]);
    show("five tabs", &grouped);
    let late = soon("lined up", || lined_up() && host.strip_is_on(ids[0]));
    println!("lined up after {late:?}");
    // When they followed every step, it was 80% of the time, and seven times as slow.
    assert!(grouped.1 <= 10, "hidden tabs show");
    assert!(grouped.0[108] < alone.0[108] * 3, "dragging is slow");

    // The guard has to bring them back from below the screen.
    let away = || {
        ids[1..]
            .iter()
            .all(|w| matches!(state(*w), Some(State::Normal(at)) if at.top >= screen_bottom()))
    };
    let mut x = 300;
    soon("the hidden tabs are away", || {
        x = if x == 300 { 320 } else { 300 };
        shift(ids[0], x, 100).unwrap();
        away()
    });
    host.0.kill().unwrap();
    soon("the hidden tabs are back in their places", || {
        (1..5).all(|n| tabs::place(ids[n]) == Some(old[n]))
    });
}

#[test]
fn resizing_stays_smooth_with_many_tabs() {
    let com = Com::start().unwrap();
    let windows = [(); 5].map(|()| TestWindow::open(&com).unwrap());
    let ids = windows.each_ref().map(|w| w.id);
    for window in &windows {
        window.move_to(40, 40).unwrap();
    }
    resize(ids[0], 1200, 640).unwrap();
    std::thread::sleep(Duration::from_millis(1500));
    let old = ids.map(|w| tabs::place(w).unwrap());
    let show = |what: &str, times: &[u128]| {
        let (middle, slow, worst) = (times[50], times[90], times[99]);
        println!("{what}: middle {middle} us, slow {slow} us, worst {worst} us");
    };
    let (alone, _) = drag_the_corner(ids[0], &[]);
    show("without TabNest", &alone);

    let data = DataFolder::new("resize").unwrap();
    let mut host = Host::start(&data, &ids);
    let lined_up = || ids.iter().all(|w| state(*w) == state(ids[0]));
    soon("grouped", || {
        host.has_tabs(5) && host.strip_is_on(ids[0]) && lined_up()
    });
    std::thread::sleep(Duration::from_millis(700));
    let (grouped, stuck_out) = drag_the_corner(ids[0], &ids[1..]);
    show("five tabs", &grouped);
    println!("another tab stuck out in {stuck_out} of 100 steps");
    let late = soon("lined up", || lined_up() && host.strip_is_on(ids[0]));
    println!("lined up after {late:?}");
    // It was more than four times as slow when every tab was resized at every step.
    assert!(grouped[90] < alone[90] * 2, "resizing is slow");
    assert!(stuck_out < 25, "stuck out in {stuck_out} steps");

    // The guard has to know where the hidden tabs belong, also while they are out of the way.
    for step in 1..=10 {
        resize(ids[0], 1200 - 40 * step, 640 - 20 * step).unwrap();
    }
    assert!(!lined_up(), "too late for a crash during a resize");
    host.0.kill().unwrap();
    soon("the hidden tabs are back in their places", || {
        (1..5).all(|n| tabs::place(ids[n]) == Some(old[n]))
    });
}

fn left_of(window: WindowId) -> i32 {
    match state(window) {
        Some(State::Normal(at)) => at.left,
        _ => i32::MIN,
    }
}

/// Average use of one processor core in percent, and memory in MB, of `TabNest` and its guard while
/// nothing happens.
fn idle_use(process: u32) -> (f64, f64) {
    const ASK: &str = "$ids = @([int]$env:TABNEST_ID) + @(Get-CimInstance Win32_Process -Filter \
        \"ParentProcessId=$env:TABNEST_ID AND Name='test-host.exe'\" | ForEach-Object ProcessId); \
        function Get-Use { (Get-Process -Id $ids | ForEach-Object { \
        $_.TotalProcessorTime.TotalMilliseconds } | Measure-Object -Sum).Sum }; \
        $w = [Diagnostics.Stopwatch]::StartNew(); $a = Get-Use; Start-Sleep 15; $b = Get-Use; \
        $m = (Get-Process -Id $ids | Measure-Object WorkingSet64 -Sum).Sum; \
        [string]::Format([Globalization.CultureInfo]::InvariantCulture, '{0} {1} {2}', \
        $ids.Count, (($b - $a) * 100 / $w.ElapsedMilliseconds), ($m / 1MB))";
    let out = Command::new("powershell.exe")
        .args(["-NoProfile", "-Command", ASK])
        .env("TABNEST_ID", process.to_string())
        .output()
        .unwrap();
    let text = String::from_utf8_lossy(&out.stdout);
    let numbers: Vec<f64> = text
        .split_whitespace()
        .map(|n| n.parse().unwrap())
        .collect();
    assert!(
        (numbers[0] - 2.0).abs() < 0.1,
        "TabNest and its guard: {text}"
    );
    (numbers[1], numbers[2])
}

/// How many Explorer processes there are, and the memory in MB that only they use. Reads two numbers
/// about each, and nothing about what the owner has open.
fn explorer_use() -> (f64, f64) {
    const ASK: &str = "$all = @(Get-Process explorer); \
        $m = ($all | Measure-Object PrivateMemorySize64 -Sum).Sum; \
        [string]::Format([Globalization.CultureInfo]::InvariantCulture, '{0} {1}', \
        $all.Count, ($m / 1MB))";
    let out = Command::new("powershell.exe")
        .args(["-NoProfile", "-Command", ASK])
        .output()
        .unwrap();
    let text = String::from_utf8_lossy(&out.stdout);
    let numbers: Vec<f64> = text
        .split_whitespace()
        .map(|n| n.parse().unwrap())
        .collect();
    (numbers[0], numbers[1])
}

/// The owner uses about ten at a time. Opens many windows, so only with the owner's yes each time.
#[test]
#[ignore = "opens 10 windows; ask the owner first"]
fn ten_tabs_stay_usable() {
    const MANY: usize = 10;
    let com = Com::start().unwrap();
    let before = settled_taskbar(&com);
    let (processes, without) = explorer_use();
    let first = TestWindow::open(&com).unwrap();
    first.move_to(60, 60).unwrap();
    std::thread::sleep(Duration::from_millis(500));
    let shortcut = Shortcut::register().unwrap();
    let data = DataFolder::new("many").unwrap();
    let mut host = Host::start(&data, &[first.id]);
    soon("the first is a tab", || host.strip_is_on(first.id));

    let mut windows = vec![first];
    while windows.len() < MANY {
        let next = TestWindow::open(&com).unwrap();
        soon("it became a tab", || host.strip_is_on(next.id));
        windows.push(next);
    }
    let ids: Vec<_> = windows.iter().map(|w| w.id).collect();
    soon("all in one place", || {
        ids.iter().all(|w| state(*w) == state(ids[0]))
    });
    soon("one button", || {
        explorer_windows_on_taskbar(&com) == Ok(before + 1)
    });

    // Every tab can be hit, also the narrow ones, wherever the active one is.
    let mut active = MANY - 1;
    let mut clicks = Vec::new();
    for wanted in [0, 1, 5, 9, 8, 4, 3] {
        let (left, right) = host.tab_among(wanted, MANY, active);
        let start = Instant::now();
        host.click(&shortcut, u16::midpoint(left, right), Button::Left);
        soon("the clicked tab is active", || {
            focused() == ids[wanted] && in_front(ids[wanted])
        });
        clicks.push(start.elapsed().as_millis());
        soon("the strip follows", || host.strip_is_on(ids[wanted]));
        std::thread::sleep(Duration::from_millis(150));
        active = wanted;
    }
    println!("ms to switch with a click: {clicks:?}");
    picture("many", ids[active]);

    let mut turns = Vec::new();
    for _ in 0..MANY {
        active = (active + 1) % MANY;
        soon("claimed", || is_claimed(false, TAB));
        let start = Instant::now();
        assert!(press_claimed(false, TAB));
        soon("Ctrl+Tab", || {
            focused() == ids[active] && in_front(ids[active])
        });
        turns.push(start.elapsed().as_millis());
        soon("the strip follows", || host.strip_is_on(ids[active]));
    }
    turns.sort_unstable();
    println!(
        "ms to switch with Ctrl+Tab: middle {}, longest {}",
        turns[MANY / 2],
        turns[MANY - 1]
    );

    tabs::maximize(&windows[active].identity().unwrap());
    soon("maximized", || {
        matches!(state(ids[active]), Some(State::Maximized(_))) && host.strip_is_on(ids[active])
    });
    std::thread::sleep(Duration::from_millis(700));
    tabs::restore(&windows[active].identity().unwrap());
    soon("back to normal", || {
        matches!(state(ids[active]), Some(State::Normal(_))) && host.strip_is_on(ids[active])
    });

    let (processor, memory) = idle_use(host.0.id());
    println!("idle: {processor:.2}% of one core, {memory:.1} MB");
    let (processes_now, with) = explorer_use();
    println!(
        "Explorer: {without:.0} MB in {processes} processes before, {with:.0} MB in {processes_now} with \
         {MANY} more windows, so {:.1} MB each",
        (with - without) / 10.0
    );

    // A middle-click closes only the tab it hits.
    let (left, right) = host.tab_among(6, MANY, active);
    host.click(&shortcut, u16::midpoint(left, right), Button::Middle);
    soon("the 7th closed", || !is_explorer(ids[6]));
    std::thread::sleep(Duration::from_millis(700));
    assert_eq!(ids.iter().filter(|w| is_explorer(**w)).count(), MANY - 1);

    // A crash gives every one of them back.
    host.0.kill().unwrap();
    let start = Instant::now();
    soon("every window has its button again", || {
        explorer_windows_on_taskbar(&com) == Ok(before + MANY - 1)
    });
    println!("all back after a crash: {} ms", start.elapsed().as_millis());

    assert!(processor < 0.5, "too busy while idle: {processor}%");
    assert!(memory < 60.0, "too much memory: {memory} MB");
}

/// Only opens Explorer's default folder and looks at it. No strip is running.
#[test]
fn the_default_folder_opens() {
    let com = Com::start().unwrap();
    let watcher = Watcher::start().unwrap();
    launch::open_default_folder().unwrap();
    let new = wait_for(|| {
        let heard = watcher.wait(Duration::from_millis(5));
        let mut new = heard.into_iter().filter(|(_, s)| *s == Signal::Shown);
        new.find(|(w, _)| is_explorer(*w)).map(|(w, _)| w)
    })
    .unwrap();
    let shown = wait_for(|| {
        let open = tabnest_win::explorer::open_windows(&com).ok()?;
        open.into_iter().find(|w| w.id == new)
    })
    .unwrap();
    // Quick access or This PC, and not a folder the owner happened to open just now.
    let name = shown.location.parsing_name.to_uppercase();
    let is_default = ["679F85CB", "20D04FE0"].iter().any(|id| name.contains(id));
    assert!(is_default, "another folder opened, so it is left open");
    tabnest_win::test_hooks::close(new).unwrap();
    soon("closed", || !is_explorer(new));
}
