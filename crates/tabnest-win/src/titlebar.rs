//! Reads an Explorer window's state and the free part of its title bar. Changes nothing.

use crate::explorer::handle;
use tabnest_core::explorer::WindowId;
use tabnest_core::layout::Area;
use windows::Win32::Foundation::{LPARAM, POINT, RECT, WPARAM};
use windows::Win32::Graphics::Dwm::{
    DWMWA_CAPTION_BUTTON_BOUNDS, DWMWA_EXTENDED_FRAME_BOUNDS, DWMWINDOWATTRIBUTE,
    DwmGetWindowAttribute,
};
use windows::Win32::Graphics::Gdi::{
    GetMonitorInfoW, MONITOR_DEFAULTTONEAREST, MONITORINFO, MonitorFromPoint,
};
use windows::Win32::UI::HiDpi::{
    DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2, GetDpiForWindow, SetProcessDpiAwarenessContext,
};
use windows::Win32::UI::WindowsAndMessaging::{
    GA_ROOT, GetAncestor, GetForegroundWindow, GetWindowRect, GetWindowTextW, HTCAPTION, IsIconic,
    IsWindowVisible, IsZoomed, SMTO_ABORTIFHUNG, SendMessageTimeoutW, WM_NCHITTEST,
    WindowFromPoint,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum State {
    Normal(Area),
    Maximized(Area),
    Minimized,
}

/// How a window is shown now. `None` if it is gone.
#[must_use]
pub fn state(window: WindowId) -> Option<State> {
    let mut rect = RECT::default();
    // SAFETY: `rect` is a live out-pointer.
    unsafe { GetWindowRect(handle(window), &raw mut rect) }.ok()?;
    // SAFETY: takes a plain window number.
    if unsafe { IsIconic(handle(window)) }.as_bool() {
        return Some(State::Minimized);
    }
    // SAFETY: takes a plain window number.
    let maximized = unsafe { IsZoomed(handle(window)) }.as_bool();
    Some(if maximized {
        State::Maximized(area(rect))
    } else {
        State::Normal(area(rect))
    })
}

fn area(rect: RECT) -> Area {
    Area {
        left: rect.left,
        top: rect.top,
        width: rect.right - rect.left,
        height: rect.bottom - rect.top,
    }
}

/// The window that has the focus, of any program.
#[must_use]
pub fn in_front() -> WindowId {
    // SAFETY: takes nothing. There may be none, which gives 0.
    WindowId(unsafe { GetForegroundWindow() }.0 as isize)
}

/// The top-level window at a point of the screen.
#[must_use]
pub fn window_at(x: i32, y: i32) -> WindowId {
    // SAFETY: takes a plain point.
    let window = unsafe { WindowFromPoint(POINT { x, y }) };
    // SAFETY: takes a plain window number, and returns no window for no window.
    WindowId(unsafe { GetAncestor(window, GA_ROOT) }.0 as isize)
}

/// The part of the display at a point, or of the nearest one, that the taskbar leaves free.
#[must_use]
pub fn room_at(x: i32, y: i32) -> Option<Area> {
    // SAFETY: takes a plain point.
    let display = unsafe { MonitorFromPoint(POINT { x, y }, MONITOR_DEFAULTTONEAREST) };
    let mut info = MONITORINFO {
        cbSize: u32::try_from(size_of::<MONITORINFO>()).ok()?,
        ..Default::default()
    };
    // SAFETY: `info` is live and states its own size.
    let known = unsafe { GetMonitorInfoW(display, &raw mut info) }.as_bool();
    let room = info.rcWork;
    known.then_some(Area {
        left: room.left,
        top: room.top,
        width: room.right - room.left,
        height: room.bottom - room.top,
    })
}

/// Whether a window is shown at all. A closing window is hidden first, a minimized one is not.
#[must_use]
pub fn is_shown(window: WindowId) -> bool {
    // SAFETY: takes a plain window number. A stale one is not visible.
    unsafe { IsWindowVisible(handle(window)) }.as_bool()
}

/// The window's title.
#[must_use]
pub fn title(window: WindowId) -> String {
    let mut buffer = [0u16; 260];
    // SAFETY: the buffer is live and its length is passed with it.
    let length = unsafe { GetWindowTextW(handle(window), &mut buffer) };
    let text = usize::try_from(length).ok().and_then(|n| buffer.get(..n));
    String::from_utf16_lossy(text.unwrap_or_default())
}

/// Makes every position mean real screen pixels, also on scaled displays. Call once, at the start.
pub fn use_real_pixels() {
    // SAFETY: takes a fixed value. It fails harmlessly if the choice was already made.
    let _ = unsafe { SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2) };
}

#[must_use]
pub fn dpi(window: WindowId) -> i32 {
    // SAFETY: takes a plain window number.
    let dpi = unsafe { GetDpiForWindow(handle(window)) };
    i32::try_from(dpi)
        .ok()
        .filter(|d| *d > 0)
        .unwrap_or(tabnest_core::layout::NORMAL_DPI)
}

/// The empty part of a window's title bar: after its small toolbar, before its three buttons.
/// The result is relative to the window's own corner, so it stays right while the window moves.
///
/// `None` if there is no such part, or Explorer doesn't answer quickly.
#[must_use]
pub fn free_space(window: WindowId) -> Option<Area> {
    let mut rect = RECT::default();
    // SAFETY: `rect` is a live out-pointer.
    unsafe { GetWindowRect(handle(window), &raw mut rect) }.ok()?;
    let frame = bounds(window, DWMWA_EXTENDED_FRAME_BOUNDS)?;
    let buttons = bounds(window, DWMWA_CAPTION_BUTTON_BOUNDS)?;
    // A maximized window reaches past the screen's edge. Its visible part starts at `frame`.
    let top = frame.top.max(rect.top);
    let height = rect.top + buttons.bottom - top;
    let middle = top + height / 2;
    // Explorer itself says what each point is, whatever toolbar buttons the user has added.
    let step = 4;
    let right = buttons.left;
    let mut left = right;
    while left - step > 0 && is_empty_title(window, rect.left + left - step, middle)? {
        left -= step;
    }
    (left < right).then_some(Area {
        left,
        top: top - rect.top,
        width: right - left,
        height,
    })
}

fn is_empty_title(window: WindowId, x: i32, y: i32) -> Option<bool> {
    let point = (y << 16) | (x & 0xFFFF);
    let mut answer = 0;
    // SAFETY: the message carries only a point, and `answer` is a live out-pointer. The limit
    // keeps a stuck Explorer from blocking us.
    let answered = unsafe {
        SendMessageTimeoutW(
            handle(window),
            WM_NCHITTEST,
            WPARAM(0),
            LPARAM(point as isize),
            SMTO_ABORTIFHUNG,
            100,
            Some(&raw mut answer),
        )
    };
    (answered.0 != 0).then_some(u32::try_from(answer) == Ok(HTCAPTION))
}

fn bounds(window: WindowId, which: DWMWINDOWATTRIBUTE) -> Option<RECT> {
    let mut rect = RECT::default();
    let size = u32::try_from(size_of::<RECT>()).ok()?;
    // SAFETY: both attributes are read into a RECT, which `rect` is, and `size` is its size.
    unsafe { DwmGetWindowAttribute(handle(window), which, (&raw mut rect).cast(), size) }.ok()?;
    Some(rect)
}
