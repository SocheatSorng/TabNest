//! Reads the list of open windows. Opens, changes and prints nothing.
#![cfg(windows)]

use tabnest_win::com::Com;
use tabnest_win::explorer::{is_explorer, open_windows};
use tabnest_win::test_hooks::explorer_windows_on_taskbar;

#[test]
fn open_windows_can_be_listed() {
    let com = Com::start().unwrap();
    let windows = open_windows(&com).unwrap();
    assert!(windows.iter().all(|w| is_explorer(w.id)));
    assert!(windows.iter().all(|w| !w.location.parsing_name.is_empty()));
    println!("{} folder windows open", windows.len());
}

#[test]
fn the_taskbar_can_be_read() {
    let com = Com::start().unwrap();
    let count = explorer_windows_on_taskbar(&com).unwrap();
    println!("{count} folder windows on the taskbar");
}
