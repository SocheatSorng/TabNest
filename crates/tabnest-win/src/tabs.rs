//! Hides and shows Explorer's windows. None of these calls wait for Explorer, so a stuck window
//! can't freeze `TabNest`.

use crate::explorer::{handle, is_explorer};
use tabnest_core::explorer::WindowId;
use tabnest_core::recovery::Identity;
use windows::Win32::Foundation::{CloseHandle, FILETIME};
use windows::Win32::System::Threading::{
    GetProcessTimes, OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION,
};
use windows::Win32::UI::WindowsAndMessaging::{
    GetWindowThreadProcessId, IsWindowVisible, SW_HIDE, SW_SHOWNA, ShowWindowAsync,
};

/// What tells this Explorer window from any other. `None` if it isn't an Explorer window.
#[must_use]
pub fn identity(window: WindowId) -> Option<Identity> {
    if !is_explorer(window) {
        return None;
    }
    let mut process = 0;
    // SAFETY: `process` is a live out-pointer. A stale window number returns 0.
    if unsafe { GetWindowThreadProcessId(handle(window), Some(&raw mut process)) } == 0 {
        return None;
    }
    let started = process_start(process)?;
    Some(Identity {
        window,
        process,
        started,
    })
}

fn process_start(process: u32) -> Option<u64> {
    // SAFETY: only asks for the right to read basic facts, and passes plain values.
    let open = unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, process) }.ok()?;
    let (mut start, mut end, mut kernel, mut user) =
        <(FILETIME, FILETIME, FILETIME, FILETIME)>::default();
    // SAFETY: `open` is a live handle and all four pointers are to live values.
    let read = unsafe {
        GetProcessTimes(
            open,
            &raw mut start,
            &raw mut end,
            &raw mut kernel,
            &raw mut user,
        )
    };
    // SAFETY: `open` came from OpenProcess and is closed once.
    let _ = unsafe { CloseHandle(open) };
    read.ok()?;
    Some(u64::from(start.dwHighDateTime) << 32 | u64::from(start.dwLowDateTime))
}

/// Whether the recorded window is still that same window.
#[must_use]
pub fn still_exists(recorded: &Identity) -> bool {
    identity(recorded.window).as_ref() == Some(recorded)
}

#[must_use]
pub fn is_visible(window: WindowId) -> bool {
    // SAFETY: takes a plain window number. A stale one returns false.
    unsafe { IsWindowVisible(handle(window)) }.as_bool()
}

/// Asks for the window to be hidden. Does nothing if it is no longer the same window.
pub fn hide(recorded: &Identity) {
    if still_exists(recorded) {
        // SAFETY: only plain values are passed.
        let _ = unsafe { ShowWindowAsync(handle(recorded.window), SW_HIDE) };
    }
}

/// Asks for the window to be shown as it was: same size and place, without taking the focus.
pub fn show(recorded: &Identity) {
    if still_exists(recorded) {
        // SAFETY: only plain values are passed.
        let _ = unsafe { ShowWindowAsync(handle(recorded.window), SW_SHOWNA) };
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_process_has_one_steady_start_time() {
        let me = std::process::id();
        assert!(process_start(me).unwrap() > 0);
        assert_eq!(process_start(me), process_start(me));
    }

    #[test]
    fn a_missing_window_has_no_identity() {
        assert_eq!(identity(WindowId(0)), None);
    }
}
