//! Recognises Explorer's windows, and lines them up as tabs.

use crate::explorer::{handle, is_explorer};
use tabnest_core::explorer::WindowId;
use tabnest_core::recovery::Identity;
use windows::Win32::Foundation::{CloseHandle, FILETIME, RECT};
use windows::Win32::System::Threading::{
    GetProcessTimes, OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION,
};
use windows::Win32::UI::WindowsAndMessaging::{
    GetWindowRect, GetWindowThreadProcessId, SWP_ASYNCWINDOWPOS, SWP_NOACTIVATE,
    SetForegroundWindow, SetWindowPos,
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

/// Puts `new` at the same place and size as `old`, behind it. Doesn't wait for Explorer, so a stuck
/// window can't freeze `TabNest`.
pub fn place_behind(new: &Identity, old: &Identity) {
    if !still_exists(new) || !still_exists(old) {
        return;
    }
    let mut place = RECT::default();
    // SAFETY: `place` is a live out-pointer.
    if unsafe { GetWindowRect(handle(old.window), &raw mut place) }.is_err() {
        return;
    }
    let (width, height) = (place.right - place.left, place.bottom - place.top);
    // SAFETY: only plain values are passed.
    let _ = unsafe {
        SetWindowPos(
            handle(new.window),
            Some(handle(old.window)),
            place.left,
            place.top,
            width,
            height,
            SWP_ASYNCWINDOWPOS | SWP_NOACTIVATE,
        )
    };
}

/// Gives a window the focus and brings it to the front.
///
/// Returns false if Windows refuses, which it does unless the user's last click or key came to us.
#[must_use]
pub fn focus(recorded: &Identity) -> bool {
    // SAFETY: takes a plain window number.
    still_exists(recorded) && unsafe { SetForegroundWindow(handle(recorded.window)) }.as_bool()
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
