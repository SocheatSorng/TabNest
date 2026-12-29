//! Crashes a stand-in for `TabNest` and checks that every taskbar button comes back.
//! Opens real Explorer windows. Ask the owner before running this.
#![cfg(windows)]
#![allow(
    clippy::unwrap_used,
    reason = "in the helpers too, a panic is a failed test"
)]

use std::io::{BufRead, BufReader};
use std::process::{Child, Command, Stdio};
use std::time::Duration;
use tabnest::session::quit;
use tabnest_core::explorer::WindowId;
use tabnest_e2e::kit::{DataFolder, TestWindow, wait_for};
use tabnest_win::com::Com;
use tabnest_win::test_hooks::explorer_windows_on_taskbar;

/// Starts the stand-in and waits until it has grouped `windows`. Also returns its guard's number.
fn start(data: &DataFolder, windows: &[WindowId]) -> (Child, u32) {
    let mut host = Command::new(env!("CARGO_BIN_EXE_test-host"))
        .arg(data.path())
        .args(windows.iter().map(|w| w.0.to_string()))
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    let mut line = String::new();
    BufReader::new(host.stdout.take().unwrap())
        .read_line(&mut line)
        .unwrap();
    (host, line.trim().parse().unwrap())
}

/// Force-ends this test's own guard.
fn end(guard: u32) {
    let ended = Command::new("taskkill")
        .args(["/F", "/PID", &guard.to_string()])
        .stdout(Stdio::null())
        .status()
        .unwrap();
    assert!(ended.success());
}

/// Waits until the taskbar shows exactly `count` Explorer windows.
fn taskbar_shows(com: &Com, count: usize) -> bool {
    wait_for(|| (explorer_windows_on_taskbar(com) == Ok(count)).then_some(())).is_some()
}

/// One pair of windows is used for every way of ending, to open as few as possible.
#[test]
fn buttons_come_back_however_tabnest_ends() {
    let com = Com::start().unwrap();
    let before = explorer_windows_on_taskbar(&com).unwrap();
    let (first, second) = (
        TestWindow::open(&com).unwrap(),
        TestWindow::open(&com).unwrap(),
    );
    let windows = [first.id, second.id];
    let (grouped, normal) = (before + 1, before + 2);
    assert!(taskbar_shows(&com, normal), "two buttons at first");
    let data = DataFolder::new("ends").unwrap();

    for round in 0..5 {
        let (mut host, _) = start(&data, &windows);
        assert!(taskbar_shows(&com, grouped), "round {round}: one button");
        host.kill().unwrap();
        host.wait().unwrap();
        assert!(
            taskbar_shows(&com, normal),
            "round {round}: back after a crash"
        );
    }

    let (mut host, _) = start(&data, &windows);
    assert!(taskbar_shows(&com, grouped));
    drop(host.stdin.take());
    assert!(host.wait().unwrap().success());
    assert!(taskbar_shows(&com, normal), "back after a normal end");

    let (mut host, guard) = start(&data, &windows);
    assert!(taskbar_shows(&com, grouped));
    end(guard);
    host.kill().unwrap();
    host.wait().unwrap();
    std::thread::sleep(Duration::from_millis(300));
    assert!(taskbar_shows(&com, grouped), "nothing left to repair");
    // The uninstaller asks this before it deletes the record, and nothing is running any more.
    assert!(quit(&data.name(), data.path(), Duration::from_secs(5)));
    assert!(taskbar_shows(&com, normal), "back before uninstalling");

    let (mut host, guard) = start(&data, &windows);
    assert!(taskbar_shows(&com, grouped));
    end(guard);
    host.kill().unwrap();
    host.wait().unwrap();
    let (mut host, _) = start(&data, &[]);
    assert!(taskbar_shows(&com, normal), "back at the next start");
    drop(host.stdin.take());
    host.wait().unwrap();
}
