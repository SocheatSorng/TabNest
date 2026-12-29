//! Opens real Explorer windows. Ask the owner before running this.
#![cfg(windows)]

use std::time::{Duration, Instant};
use tabnest_core::explorer::{Change, Tracker};
use tabnest_e2e::kit::{PATIENCE, TestWindow, wait_for, windows};
use tabnest_win::com::Com;
use tabnest_win::events::Watcher;
use tabnest_win::explorer::is_explorer;
use tabnest_win::titlebar::{State, state};

/// Listens until `wanted` happens to the window `is_it` accepts.
fn hear(
    watcher: &Watcher,
    tracker: &mut Tracker,
    wanted: Change,
    is_it: impl Fn(tabnest_core::explorer::WindowId) -> bool,
) -> bool {
    let start = Instant::now();
    while start.elapsed() < PATIENCE {
        for (id, signal) in watcher.wait(Duration::from_millis(50)) {
            let change = tracker.handle(id, signal, || is_explorer(id));
            if change == Some(wanted) && is_it(id) {
                return true;
            }
        }
    }
    false
}

#[test]
fn a_window_is_noticed_opening_moving_changing_folder_and_closing() {
    let com = Com::start().unwrap();
    let mut tracker = Tracker::new(windows(&com).iter().map(|w| w.id));
    let watcher = Watcher::start().unwrap();

    let window = TestWindow::open(&com).unwrap();
    let is_it = |id| id == window.id;
    assert!(
        hear(&watcher, &mut tracker, Change::Opened, is_it),
        "opened"
    );

    // Explorer opens a window where the last one closed, and only a real move is reported.
    let there = matches!(state(window.id), Some(State::Normal(at)) if at.left == 60);
    println!("already at the first place: {there}");
    window.move_to(if there { 160 } else { 60 }, 60).unwrap();
    assert!(hear(&watcher, &mut tracker, Change::Moved, is_it), "moved");

    window.show_inner_folder().unwrap();
    assert!(
        hear(&watcher, &mut tracker, Change::Renamed, is_it),
        "renamed"
    );
    let inner = format!(r"{}\inner", window.folder());
    let shown = wait_for(|| {
        windows(&com)
            .into_iter()
            .find(|w| w.id == window.id && w.location.parsing_name.eq_ignore_ascii_case(&inner))
    });
    assert_eq!(
        shown.map(|w| w.location.display_name).as_deref(),
        Some("inner")
    );

    window.close().unwrap();
    assert!(
        hear(&watcher, &mut tracker, Change::Closed, is_it),
        "closed"
    );
}

#[test]
fn the_kit_refuses_windows_it_did_not_open() {
    let com = Com::start().unwrap();
    let others = windows(&com);
    let first = TestWindow::open(&com).unwrap();
    let second = TestWindow::open(&com).unwrap();

    assert!(first.check_mine(first.id).is_ok());
    assert!(first.check_mine(second.id).is_err());
    for other in &others {
        assert!(first.check_mine(other.id).is_err());
    }
    first.close().unwrap();
    let left = windows(&com);
    assert!(left.iter().any(|w| w.id == second.id));
    assert!(
        others.iter().all(|old| left.contains(old)),
        "another window changed"
    );
}
