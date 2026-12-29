//! Runs the real strip on its own three windows and checks that everything stays lined up.
//! Opens real Explorer windows. Ask the owner before running this.
#![cfg(windows)]
#![allow(
    clippy::unwrap_used,
    clippy::panic,
    clippy::indexing_slicing,
    reason = "in the helpers too, a panic is a failed test"
)]

use std::process::{Child, Command};
use std::time::{Duration, Instant};
use tabnest_core::explorer::{Signal, WindowId};
use tabnest_core::layout::{Area, Place};
use tabnest_e2e::kit::{DataFolder, TestWindow, repeats, wait_for};
use tabnest_win::com::Com;
use tabnest_win::events::Watcher;
use tabnest_win::explorer::{ask_if_folder, is_explorer};
use tabnest_win::tabs;
use tabnest_win::test_hooks::{
    Shortcut, click_strip, explorer_windows_on_taskbar, order, screen_colours, strip_of, window_at,
};
use tabnest_win::titlebar::{State, state};

/// Ended with the test, whatever happens. Its guard then puts the windows back.
struct Host(Child);

impl Drop for Host {
    fn drop(&mut self) {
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
        )
    }

    fn strip(&self) -> Option<Area> {
        strip_of(self.0.id())?.1
    }

    /// Whether the strip lies in this window's title bar.
    fn strip_is_on(&self, window: WindowId) -> bool {
        let (Some(strip), Some(State::Normal(on) | State::Maximized(on))) =
            (self.strip(), state(window))
        else {
            return false;
        };
        strip.width > 60
            && strip.left > on.left
            && strip.left + strip.width < on.left + on.width - 100
            && strip.top >= on.top
            && strip.top + strip.height < on.top + 50
    }

    /// Clicks the middle of a tab, wherever it is at the strip's width right now.
    fn click_tab(&self, shortcut: &Shortcut, index: i32, count: i32) {
        let tab = self.strip().unwrap().width / count;
        let x = u16::try_from(index * tab + tab / 2).unwrap();
        self.click(shortcut, x, false);
    }

    fn click(&self, shortcut: &Shortcut, x: u16, right_button: bool) {
        assert!(
            (0..3).any(|_| shortcut.press()),
            "the shortcut never arrived"
        );
        click_strip(self.0.id(), x, right_button).unwrap();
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
    soon("back to the second tab", || in_front(b.id));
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

    // Closing the active tab hands over to its neighbour, then a right-click ends normally.
    let mut host = Host::start(&data, &ids);
    soon("grouped again", || host.strip_is_on(a.id) && together());
    a.close().unwrap();
    soon("the next tab takes over", || host.strip_is_on(b.id));
    host.click(&shortcut, 5, true);
    assert!(host.0.wait().unwrap().success());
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
            soon("the first tab is back", || {
                in_front(first.id) && host.strip_is_on(first.id)
            });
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
    ask_if_folder(panel, Duration::from_secs(4), sender);
    let is_folder = answer.recv().unwrap().1;
    assert!(!is_folder, "a folder opened meanwhile, so it is left open");
    std::thread::sleep(Duration::from_millis(800));
    let place = state(panel);
    tabnest_win::test_hooks::close(panel).unwrap();
    soon("Control Panel closed", || !is_explorer(panel));

    assert!(place != Some(group), "it stayed on top of the group");
    assert!(host.strip() == strip, "the strip changed");
    assert!(state(first.id) == Some(group), "the group moved");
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
