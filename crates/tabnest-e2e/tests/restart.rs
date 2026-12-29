//! Checks two running strips through a restart of Explorer. The owner restarts it, with Task Manager's
//! Restart button, while the test waits. The test never does it: Windows doesn't bring Explorer
//! back after a forced end, and an Explorer started from here would inherit the test's environment.
//! Without `TABNEST_RESTART=wait` it is only a rehearsal.
#![cfg(windows)]
#![allow(
    clippy::unwrap_used,
    clippy::panic,
    reason = "in the helpers too, a panic is a failed test"
)]

use std::process::{Child, Command};
use std::thread::sleep;
use std::time::{Duration, Instant};
use tabnest_core::explorer::WindowId;
use tabnest_core::recovery::Identity;
use tabnest_e2e::kit::{DataFolder, TestWindow, wait_for};
use tabnest_win::com::Com;
use tabnest_win::tabs;
use tabnest_win::taskbar::Taskbar;
use tabnest_win::test_hooks::{
    announce_taskbar, close, explorer_windows_on_taskbar, files_are_being_moved, has_icon,
    shell_process, strip_of,
};
use tabnest_win::titlebar::state;
use tabnest_win::tray::running;

/// How long the owner has to restart Explorer.
const OWNER: Duration = Duration::from_secs(600);

struct Host(Child);

impl Drop for Host {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

impl Host {
    fn start(data: &DataFolder, windows: &[WindowId]) -> Self {
        let host = Self(
            Command::new(env!("CARGO_BIN_EXE_test-host"))
                .arg("--strip")
                .arg(data.path())
                .args(windows.iter().map(|w| w.0.to_string()))
                .spawn()
                .unwrap(),
        );
        soon("grouped", || host.has_strip());
        soon("an icon", || has_icon(host.0.id()));
        host
    }

    fn has_strip(&self) -> bool {
        strip_of(self.0.id()).is_some_and(|(_, at)| at.is_some())
    }
}

/// Closes our windows even if the restarted Explorer no longer lists them.
struct CloseAtEnd(Vec<Identity>);

impl Drop for CloseAtEnd {
    fn drop(&mut self) {
        for window in self.0.iter().filter(|i| tabs::still_exists(i)) {
            let _ = close(window.window);
            wait_for(|| (!tabs::still_exists(window)).then_some(()));
        }
    }
}

fn soon(what: &str, mut check: impl FnMut() -> bool) {
    assert!(
        wait_for(|| check().then_some(())).is_some(),
        "never: {what}"
    );
}

/// The folder windows on the taskbar, once that number has stopped changing.
fn settled_taskbar(com: &Com) -> usize {
    let (mut last, mut since, start) = (None, Instant::now(), Instant::now());
    while start.elapsed() < Duration::from_secs(20) {
        let now = explorer_windows_on_taskbar(com).ok();
        if now != last {
            (last, since) = (now, Instant::now());
        }
        if let Some(count) = last
            && since.elapsed() > Duration::from_secs(1)
        {
            return count;
        }
        sleep(Duration::from_millis(50));
    }
    panic!("the taskbar never settled");
}

#[test]
#[ignore = "the owner has to restart Explorer while it waits"]
fn strips_survive_an_explorer_restart() {
    let real = std::env::var("TABNEST_RESTART").is_ok_and(|v| v == "wait");
    assert!(!files_are_being_moved(), "files are being copied or moved");
    let com = Com::start().unwrap();
    let old_shell = shell_process().unwrap();

    let apart = [(); 2].map(|()| TestWindow::open(&com).unwrap());
    let inside = TestWindow::open_in_shell(&com).unwrap();
    for (window, at) in apart.iter().chain([&inside]).zip([60, 100, 300]) {
        window.move_to(at, at).unwrap();
    }
    sleep(Duration::from_millis(500));
    let apart_ids = apart.each_ref().map(|w| w.identity().unwrap());
    let inside_id = inside.identity().unwrap();
    assert!(inside_id.process == old_shell, "not in the main process");
    assert!(apart_ids.iter().all(|i| i.process != old_shell));
    let _cleanup = CloseAtEnd(vec![apart_ids[0], apart_ids[1], inside_id]);

    let data = [(); 2].map(|()| DataFolder::new(&format!("restart{}", unique())).unwrap());
    let mut survivor = Host::start(&data[0], &apart_ids.map(|i| i.window));
    let mut orphan = Host::start(&data[1], &[inside_id.window]);

    if real {
        println!("READY: restart Explorer in Task Manager now. Its main process is {old_shell}");
        let start = Instant::now();
        while shell_process().is_none_or(|p| p == old_shell) {
            assert!(start.elapsed() < OWNER, "Explorer was not restarted");
            sleep(Duration::from_millis(100));
        }
        println!("Explorer was restarted");
    } else {
        inside.close().unwrap();
        // A new taskbar gives every window a button again.
        Taskbar::connect()
            .unwrap()
            .add(apart_ids[1].window)
            .unwrap();
        announce_taskbar(survivor.0.id()).unwrap();
    }

    // Its only tab went down with Explorer, so this one must wait without a strip.
    soon("no stray strip is left", || !orphan.has_strip());
    assert!(orphan.0.try_wait().unwrap().is_none(), "TabNest ended");

    for host in [&survivor, &orphan] {
        soon("the icon is on the taskbar", || has_icon(host.0.id()));
    }
    println!("both icons are on the taskbar");

    let alive = apart_ids.map(|i| tabs::still_exists(&i));
    println!("windows in processes of their own survived: {alive:?}");
    if alive == [false, false] {
        soon("no stray strip is left", || !survivor.has_strip());
        assert!(survivor.0.try_wait().unwrap().is_none(), "TabNest ended");
        return;
    }
    assert_eq!(alive, [true, true]);
    let grouped = settled_taskbar(&com);
    assert!(survivor.0.try_wait().unwrap().is_none(), "TabNest ended");
    assert!(survivor.has_strip(), "the strip is gone");
    assert_eq!(state(apart_ids[0].window), state(apart_ids[1].window));

    // Asked like the uninstaller does. A key press never arrived in a real run, probably because Task
    // Manager had the focus: Windows keeps keys from programs with fewer rights away from it.
    let copy = running(&data[0].name()).unwrap();
    assert!(copy.quit(Duration::from_secs(20)), "it didn't quit");
    let ended = survivor.0.try_wait().unwrap();
    assert!(ended.is_some_and(|s| s.success()), "ended: {ended:?}");
    assert!(!has_icon(survivor.0.id()), "its icon stayed");
    let normal = settled_taskbar(&com);
    println!("taskbar buttons: {grouped} with tabs, {normal} after quitting");
    assert_eq!(normal, grouped + 1, "the group had more than one button");
}

fn unique() -> u32 {
    use std::sync::atomic::{AtomicU32, Ordering};
    static NEXT: AtomicU32 = AtomicU32::new(0);
    NEXT.fetch_add(1, Ordering::Relaxed)
}
