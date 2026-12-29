//! Crashes a stand-in for `TabNest` and checks that every taskbar button comes back.
//! Opens real Explorer windows. Ask the owner before running this.
#![cfg(windows)]
#![allow(
    clippy::unwrap_used,
    reason = "in the helpers too, a panic is a failed test"
)]

use std::io::{BufRead, BufReader};
use std::path::PathBuf;
use std::process::{Child, Command, Stdio};
use tabnest_core::explorer::WindowId;
use tabnest_e2e::kit::{TestWindow, wait_for};
use tabnest_win::com::Com;
use tabnest_win::test_hooks::explorer_windows_on_taskbar;

/// The stand-in's own data folder, so the real one is never used.
struct DataFolder(PathBuf);

impl DataFolder {
    fn new(name: &str) -> Self {
        let name = format!("tabnest-data-{}-{name}", std::process::id());
        let path = std::env::temp_dir().join(name);
        std::fs::create_dir(&path).unwrap();
        Self(path)
    }
}

impl Drop for DataFolder {
    fn drop(&mut self) {
        // A guard may still be letting go of its lock file.
        wait_for(|| {
            for file in ["recovery.txt", "recovery.tmp", "tabnest.lock"] {
                let _ = std::fs::remove_file(self.0.join(file));
            }
            std::fs::remove_dir(&self.0).ok()
        });
    }
}

/// Starts the stand-in and waits until it has grouped `windows`. Also returns its guard's number.
fn start(data: &DataFolder, windows: &[WindowId]) -> (Child, u32) {
    let mut host = Command::new(env!("CARGO_BIN_EXE_test-host"))
        .arg(&data.0)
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
    let data = DataFolder::new("ends");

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
    let ended = Command::new("taskkill")
        .args(["/F", "/PID", &guard.to_string()])
        .stdout(Stdio::null())
        .status()
        .unwrap();
    assert!(ended.success());
    host.kill().unwrap();
    host.wait().unwrap();
    std::thread::sleep(std::time::Duration::from_millis(300));
    assert!(taskbar_shows(&com, grouped), "nothing left to repair");
    let (mut host, _) = start(&data, &[]);
    assert!(taskbar_shows(&com, normal), "back at the next start");
    drop(host.stdin.take());
    host.wait().unwrap();
}
