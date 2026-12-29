//! Recognises Explorer's windows, and lines them up as tabs.

use crate::explorer::{handle, is_explorer};
use std::time::Duration;
use tabnest_core::explorer::WindowId;
use tabnest_core::layout::{Area, Place, Shown};
use tabnest_core::recovery::Identity;
use windows::Win32::Foundation::{CloseHandle, FILETIME, HWND, LPARAM, RECT, WPARAM};
use windows::Win32::Graphics::Dwm::{DWMWA_TRANSITIONS_FORCEDISABLED, DwmSetWindowAttribute};
use windows::Win32::System::Threading::{
    GetProcessTimes, OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION,
};
use windows::Win32::UI::WindowsAndMessaging::{
    GW_HWNDPREV, GetWindow, GetWindowPlacement, GetWindowRect, GetWindowThreadProcessId,
    HWND_BOTTOM, HWND_TOP, PostMessageW, SHOW_WINDOW_CMD, SMTO_ABORTIFHUNG, SW_SHOWMAXIMIZED,
    SW_SHOWMINIMIZED, SW_SHOWMINNOACTIVE, SW_SHOWNOACTIVATE, SWP_ASYNCWINDOWPOS, SWP_NOACTIVATE,
    SWP_NOMOVE, SWP_NOSIZE, SWP_NOZORDER, SendMessageTimeoutW, SetForegroundWindow,
    SetWindowPlacement, SetWindowPos, ShowWindowAsync, WINDOWPLACEMENT, WM_CLOSE, WM_NULL,
    WPF_ASYNCWINDOWPLACEMENT,
};
use windows::core::BOOL;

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
    line_up(new, old, Some(handle(old.window)));
}

/// Puts `back` behind `front` without moving either.
///
/// Windows can report success and still leave them as they are, so check the order afterwards.
pub fn put_behind(back: &Identity, front: &Identity) {
    if still_exists(front) {
        reorder(back, handle(front.window));
    }
}

/// Puts a window in front of the others. Only for one that already has the focus.
pub fn raise(recorded: &Identity) {
    reorder(recorded, HWND_TOP);
}

/// Puts a window behind all others.
pub fn lower(recorded: &Identity) {
    reorder(recorded, HWND_BOTTOM);
}

fn reorder(recorded: &Identity, after: HWND) {
    if still_exists(recorded) {
        let flags = SWP_ASYNCWINDOWPOS | SWP_NOACTIVATE | SWP_NOMOVE | SWP_NOSIZE;
        // SAFETY: only plain values are passed.
        let _ = unsafe { SetWindowPos(handle(recorded.window), Some(after), 0, 0, 0, 0, flags) };
    }
}

/// Every window that lies in front of this one, the nearest first.
#[must_use]
pub fn in_front_of(window: WindowId) -> Vec<WindowId> {
    let mut found = Vec::new();
    let mut next = handle(window);
    // The order can change while we walk it, so stop at some point.
    while found.len() < 1000 {
        // SAFETY: takes a plain window number. A stale one, or the front window, returns an error.
        let Ok(above) = (unsafe { GetWindow(next, GW_HWNDPREV) }) else {
            break;
        };
        found.push(WindowId(above.0 as isize));
        next = above;
    }
    found
}

/// Puts `new` at the same place and size as `old`, without changing which is in front.
pub fn place_at(new: &Identity, old: &Identity) {
    line_up(new, old, None);
}

fn line_up(new: &Identity, old: &Identity, behind: Option<HWND>) {
    if !still_exists(new) || !still_exists(old) {
        return;
    }
    let mut place = RECT::default();
    // SAFETY: `place` is a live out-pointer.
    if unsafe { GetWindowRect(handle(old.window), &raw mut place) }.is_err() {
        return;
    }
    let (width, height) = (place.right - place.left, place.bottom - place.top);
    let mut flags = SWP_ASYNCWINDOWPOS | SWP_NOACTIVATE;
    if behind.is_none() {
        flags |= SWP_NOZORDER;
    }
    // SAFETY: only plain values are passed.
    let _ = unsafe {
        SetWindowPos(
            handle(new.window),
            behind,
            place.left,
            place.top,
            width,
            height,
            flags,
        )
    };
}

/// Where a window is and how it is shown, so it can be put back later. `None` if it is gone.
#[must_use]
pub fn place(window: WindowId) -> Option<Place> {
    let mut found = WINDOWPLACEMENT {
        length: u32::try_from(size_of::<WINDOWPLACEMENT>()).ok()?,
        ..Default::default()
    };
    // SAFETY: `found` is a live out-pointer that states its own size.
    unsafe { GetWindowPlacement(handle(window), &raw mut found) }.ok()?;
    let shown = match SHOW_WINDOW_CMD(found.showCmd.cast_signed()) {
        SW_SHOWMAXIMIZED => Shown::Maximized,
        SW_SHOWMINIMIZED => Shown::Minimized,
        _ => Shown::Normal,
    };
    let mut rect = found.rcNormalPosition;
    if shown == Shown::Normal {
        // Unlike the other, this one is also right for a window snapped to a screen edge.
        // SAFETY: `rect` is a live out-pointer.
        unsafe { GetWindowRect(handle(window), &raw mut rect) }.ok()?;
    }
    Some(Place {
        shown,
        area: Area {
            left: rect.left,
            top: rect.top,
            width: rect.right - rect.left,
            height: rect.bottom - rect.top,
        },
    })
}

/// Puts a window back where `place` found it, without waiting for Explorer.
pub fn put_back(recorded: &Identity, to: Place) {
    // In case TabNest crashed in the middle of a switch.
    animate(recorded, true);
    if !still_exists(recorded) || place(recorded.window) == Some(to) {
        return;
    }
    if to.shown == Shown::Normal {
        restore(recorded);
        move_to(recorded, to.area);
        return;
    }
    set_placement(recorded, to.area, how_to(to.shown));
}

/// Whether Windows shows how this window grows and shrinks. Off only while a tab takes over from another,
/// because then it looks like a small window that opens.
pub fn animate(recorded: &Identity, on: bool) {
    if !still_exists(recorded) {
        return;
    }
    let off = BOOL::from(!on);
    // SAFETY: `off` is live and its size is passed with it. A failure only leaves the animation on.
    let _ = unsafe {
        DwmSetWindowAttribute(
            handle(recorded.window),
            DWMWA_TRANSITIONS_FORCEDISABLED,
            (&raw const off).cast(),
            4,
        )
    };
}

/// Moves and resizes a window at its normal size, without waiting for Explorer.
pub fn move_to(recorded: &Identity, to: Area) {
    let Area {
        left,
        top,
        width,
        height,
    } = to;
    if still_exists(recorded) {
        let flags = SWP_ASYNCWINDOWPOS | SWP_NOACTIVATE | SWP_NOZORDER;
        // SAFETY: only plain values are passed.
        let _ = unsafe {
            SetWindowPos(
                handle(recorded.window),
                None,
                left,
                top,
                width,
                height,
                flags,
            )
        };
    }
}

fn how_to(shown: Shown) -> SHOW_WINDOW_CMD {
    match shown {
        Shown::Maximized => SW_SHOWMAXIMIZED,
        Shown::Minimized => SW_SHOWMINNOACTIVE,
        Shown::Normal => SW_SHOWNOACTIVATE,
    }
}

/// Changes how a window is shown, together with the place it has at its normal size.
fn set_placement(recorded: &Identity, to: Area, shown: SHOW_WINDOW_CMD) {
    let Area {
        left,
        top,
        width,
        height,
    } = to;
    let old = WINDOWPLACEMENT {
        length: u32::try_from(size_of::<WINDOWPLACEMENT>()).unwrap_or_default(),
        flags: WPF_ASYNCWINDOWPLACEMENT,
        showCmd: shown.0.cast_unsigned(),
        rcNormalPosition: RECT {
            left,
            top,
            right: left.saturating_add(width),
            bottom: top.saturating_add(height),
        },
        ..Default::default()
    };
    // SAFETY: `old` is live and states its own size.
    let _ = unsafe { SetWindowPlacement(handle(recorded.window), &raw const old) };
}

/// Changes how a window is shown, without waiting for Explorer.
fn show_as(recorded: &Identity, how: SHOW_WINDOW_CMD) {
    if still_exists(recorded) {
        // SAFETY: only plain values are passed.
        let _ = unsafe { ShowWindowAsync(handle(recorded.window), how) };
    }
}

pub fn minimize(recorded: &Identity) {
    show_as(recorded, SW_SHOWMINNOACTIVE);
}

pub fn maximize(recorded: &Identity) {
    show_as(recorded, SW_SHOWMAXIMIZED);
}

/// Maximizes `new` on the display where `old` is maximized. By itself it would fill the display it is on.
pub fn maximize_like(new: &Identity, old: &Identity) {
    match place(old.window) {
        Some(to) if to.shown == Shown::Maximized && still_exists(new) && still_exists(old) => {
            if place(new.window).is_some_and(|now| now.shown == Shown::Maximized) {
                // Already maximized on another display, it wouldn't move.
                restore(new);
            }
            set_placement(new, to.area, SW_SHOWMAXIMIZED);
        }
        _ => maximize(new),
    }
}

/// Back to its normal size, from minimized or maximized.
pub fn restore(recorded: &Identity) {
    show_as(recorded, SW_SHOWNOACTIVATE);
}

/// Asks a window to close, like clicking its own ×. It may still ask the user something first.
///
/// Only for a tab the user asked to close. Returns false if the window is gone, or if its number now
/// belongs to another window.
#[must_use]
pub fn close(recorded: &Identity) -> bool {
    if !still_exists(recorded) {
        return false;
    }
    let window = Some(handle(recorded.window));
    // SAFETY: a posted WM_CLOSE carries no pointers.
    unsafe { PostMessageW(window, WM_CLOSE, WPARAM(0), LPARAM(0)) }.is_ok()
}

/// Waits until a window has finished what it is doing, but never longer than `patience`.
pub fn wait_until_done(recorded: &Identity, patience: Duration) {
    if !still_exists(recorded) {
        return;
    }
    let patience = u32::try_from(patience.as_millis()).unwrap_or_default();
    // SAFETY: an empty message without pointers. It gives up on a stuck window.
    let _ = unsafe {
        SendMessageTimeoutW(
            handle(recorded.window),
            WM_NULL,
            WPARAM(0),
            LPARAM(0),
            SMTO_ABORTIFHUNG,
            patience,
            None,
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
    fn a_window_that_is_not_the_recorded_one_is_never_closed() {
        let gone = Identity {
            window: WindowId(0),
            process: 1,
            started: 1,
        };
        assert!(!close(&gone));
    }

    #[test]
    fn a_missing_window_has_no_identity() {
        assert_eq!(identity(WindowId(0)), None);
    }
}
