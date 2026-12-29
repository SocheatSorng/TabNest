//! Reads the list of open windows. Opens, changes and prints nothing.
#![cfg(windows)]

use tabnest_win::com::Com;
use tabnest_win::explorer::{is_explorer, open_windows};

#[test]
fn open_windows_can_be_listed() {
    let com = Com::start().unwrap();
    let windows = open_windows(&com).unwrap();
    assert!(windows.iter().all(|w| is_explorer(w.id)));
    assert!(windows.iter().all(|w| !w.location.parsing_name.is_empty()));
    println!("{} folder windows open", windows.len());
}
