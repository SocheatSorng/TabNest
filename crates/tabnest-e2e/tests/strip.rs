//! Runs the real strip on its own three windows and checks that everything stays lined up.
//! Opens real Explorer windows. Ask the owner before running this.
#![cfg(windows)]
#![allow(
    clippy::unwrap_used,
    clippy::panic,
    reason = "in the helpers too, a panic is a failed test"
)]

use std::process::{Child, Command};
use std::time::{Duration, Instant};
use tabnest_core::explorer::WindowId;
use tabnest_core::layout::{Area, Place};
use tabnest_e2e::kit::{DataFolder, TestWindow, wait_for};
use tabnest_win::com::Com;
use tabnest_win::tabs;
use tabnest_win::test_hooks::{
    Shortcut, click_strip, explorer_windows_on_taskbar, screen_colours, strip_of, window_at,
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
    let before = on_taskbar();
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
