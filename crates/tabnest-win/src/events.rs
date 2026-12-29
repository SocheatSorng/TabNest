//! Hears about windows opening, closing, moving, changing title and getting the focus.
//!
//! Windows queues these events and delivers them to our own thread, so nothing of ours runs
//! inside another program.

use std::cell::{Cell, RefCell};
use std::marker::PhantomData;
use std::time::Duration;
use tabnest_core::explorer::{Signal, WindowId};
use windows::Win32::Foundation::HWND;
use windows::Win32::UI::Accessibility::{HWINEVENTHOOK, SetWinEventHook, UnhookWinEvent};
use windows::Win32::UI::WindowsAndMessaging::{
    CHILDID_SELF, DispatchMessageW, EVENT_OBJECT_DESTROY, EVENT_OBJECT_LOCATIONCHANGE,
    EVENT_OBJECT_NAMECHANGE, EVENT_OBJECT_SHOW, EVENT_SYSTEM_CAPTUREEND, EVENT_SYSTEM_CAPTURESTART,
    EVENT_SYSTEM_FOREGROUND, MSG, MsgWaitForMultipleObjects, OBJID_WINDOW, PM_REMOVE, PeekMessageW,
    QS_ALLINPUT, WINEVENT_OUTOFCONTEXT, WINEVENT_SKIPOWNPROCESS,
};
use windows::core::{Error, Result};

thread_local! {
    static HEARD: RefCell<Vec<(WindowId, Signal)>> = const { RefCell::new(Vec::new()) };
    /// The window whose × the mouse button went down on, until it is let go.
    static PRESSED: Cell<Option<WindowId>> = const { Cell::new(None) };
}

/// Listens while it exists. Belongs to the thread that started it.
pub struct Watcher {
    hooks: Vec<HWINEVENTHOOK>,
    thread_bound: PhantomData<*const ()>,
}

impl Watcher {
    /// # Errors
    /// If Windows refuses to report events.
    pub fn start() -> Result<Self> {
        let mut watcher = Self {
            hooks: Vec::new(),
            thread_bound: PhantomData,
        };
        for (first, last) in [
            (EVENT_SYSTEM_FOREGROUND, EVENT_SYSTEM_FOREGROUND),
            (EVENT_SYSTEM_CAPTURESTART, EVENT_SYSTEM_CAPTUREEND),
            (EVENT_OBJECT_DESTROY, EVENT_OBJECT_SHOW),
            (EVENT_OBJECT_LOCATIONCHANGE, EVENT_OBJECT_NAMECHANGE),
        ] {
            let flags = WINEVENT_OUTOFCONTEXT | WINEVENT_SKIPOWNPROCESS;
            // SAFETY: `on_event` has the required signature and lives as long as the program.
            let hook = unsafe { SetWinEventHook(first, last, None, Some(on_event), 0, 0, flags) };
            if hook.is_invalid() {
                return Err(Error::from_thread());
            }
            watcher.hooks.push(hook);
        }
        Ok(watcher)
    }

    /// Waits up to `limit` for something to happen, then returns everything heard so far.
    #[must_use]
    pub fn wait(&self, limit: Duration) -> Vec<(WindowId, Signal)> {
        if HEARD.with_borrow(Vec::is_empty) {
            let millis = u32::try_from(limit.as_millis()).unwrap_or(u32::MAX - 1);
            // SAFETY: no handles are passed, so there is nothing to keep alive.
            unsafe { MsgWaitForMultipleObjects(None, false, millis, QS_ALLINPUT) };
        }
        let mut message = MSG::default();
        // SAFETY: `message` is live and writable. Events are delivered during this call.
        while unsafe { PeekMessageW(&raw mut message, None, 0, 0, PM_REMOVE) }.as_bool() {
            if crate::emoji_box::takes(&message) {
                continue;
            }
            // SAFETY: `message` was just filled in by PeekMessageW.
            unsafe { DispatchMessageW(&raw const message) };
        }
        HEARD.take()
    }
}

impl Drop for Watcher {
    fn drop(&mut self) {
        for hook in self.hooks.drain(..) {
            // SAFETY: the hook came from SetWinEventHook on this thread and is removed once.
            let _ = unsafe { UnhookWinEvent(hook) };
        }
        HEARD.take();
    }
}

/// Only notes the event. The work happens later, outside Windows' callback.
extern "system" fn on_event(
    _hook: HWINEVENTHOOK,
    event: u32,
    window: HWND,
    object: i32,
    child: i32,
    _thread: u32,
    _time: u32,
) {
    // Everything smaller than a window (buttons, the mouse pointer) reports here too.
    if object != OBJID_WINDOW.0 || child != CHILDID_SELF.cast_signed() || window.is_invalid() {
        return;
    }
    let id = WindowId(window.0 as isize);
    let signal = match event {
        EVENT_OBJECT_SHOW => Signal::Shown,
        EVENT_OBJECT_DESTROY => Signal::Destroyed,
        EVENT_OBJECT_LOCATIONCHANGE => Signal::Moved,
        EVENT_OBJECT_NAMECHANGE => Signal::Renamed,
        EVENT_SYSTEM_FOREGROUND => Signal::Focused,
        // A title bar button holds on to the mouse until it is let go. Asked now, because the pointer
        // moves on, and forgotten unless it is on a ×.
        EVENT_SYSTEM_CAPTURESTART | EVENT_SYSTEM_CAPTUREEND => {
            let on_cross = crate::titlebar::pointer_is_on_cross(id);
            let goes_down = event == EVENT_SYSTEM_CAPTURESTART;
            let was_down = PRESSED.replace((on_cross && goes_down).then_some(id)) == Some(id);
            match (on_cross, was_down) {
                (true, _) => Signal::OnCross,
                (false, true) => Signal::BesideCross,
                (false, false) => return,
            }
        }
        _ => return,
    };
    HEARD.with_borrow_mut(|heard| heard.push((id, signal)));
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Instant;

    #[test]
    fn waiting_ends_at_the_limit() {
        let watcher = Watcher::start().unwrap();
        let start = Instant::now();
        while start.elapsed() < Duration::from_millis(50) {
            let _ = watcher.wait(Duration::from_millis(10));
        }
        assert!(start.elapsed() < Duration::from_secs(2));
    }
}
