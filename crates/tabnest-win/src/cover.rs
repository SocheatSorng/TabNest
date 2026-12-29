//! Keeps showing one window for a moment while another one, that takes its place, still draws itself.
//!
//! Windows itself shows the picture, so `TabNest` never reads what is in a window. The cover is a window of
//! our own, so it is gone with the program, whatever happens.

use crate::explorer::handle;
use crate::titlebar::{State, state};
use std::sync::Once;
use tabnest_core::explorer::WindowId;
use tabnest_core::layout::Area;
use windows::Win32::Foundation::{COLORREF, HWND, LPARAM, LRESULT, RECT, WPARAM};
use windows::Win32::Graphics::Dwm::{
    DWM_THUMBNAIL_PROPERTIES, DWM_TNP_RECTDESTINATION, DWM_TNP_RECTSOURCE, DWM_TNP_VISIBLE,
    DwmFlush, DwmRegisterThumbnail, DwmUnregisterThumbnail, DwmUpdateThumbnailProperties,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, LWA_ALPHA, RegisterClassW, SW_SHOWNOACTIVATE,
    SetLayeredWindowAttributes, ShowWindow, WNDCLASSW, WS_EX_LAYERED, WS_EX_NOACTIVATE,
    WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_EX_TRANSPARENT, WS_POPUP,
};
use windows::core::{Result, w};

/// Gone when dropped. The mouse goes right through it.
pub struct Cover {
    window: HWND,
    picture: isize,
}

impl Cover {
    /// Covers `room`, the part of the display that a maximized window fills, with the live picture of that
    /// window. `skip` is how much of the top stays free, for the strip.
    ///
    /// # Errors
    /// If Windows can't show it. The switch works without it.
    pub fn over(maximized: WindowId, room: Area, skip: i32) -> Result<Option<Self>> {
        static CLASS_MADE: Once = Once::new();
        let Some(State::Maximized(all)) = state(maximized) else {
            return Ok(None);
        };
        // SAFETY: asks for this program's own handle.
        let program = unsafe { GetModuleHandleW(None) }?;
        CLASS_MADE.call_once(|| {
            let class = WNDCLASSW {
                lpfnWndProc: Some(on_message),
                hInstance: program.into(),
                lpszClassName: w!("TabNestCover"),
                ..Default::default()
            };
            // SAFETY: `class` is live, and its function lives as long as the program.
            unsafe { RegisterClassW(&raw const class) };
        });
        let style =
            WS_EX_LAYERED | WS_EX_TRANSPARENT | WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE;
        let (top, height) = (room.top + skip, room.height - skip);
        // SAFETY: the class name is fixed text, and the rest are plain values.
        let window = unsafe {
            CreateWindowExW(
                style,
                w!("TabNestCover"),
                None,
                WS_POPUP,
                room.left,
                top,
                room.width,
                height,
                None,
                None,
                Some(program.into()),
                None,
            )
        }?;
        let mut cover = Self { window, picture: 0 };
        // SAFETY: our own live window and plain values.
        unsafe { SetLayeredWindowAttributes(window, COLORREF(0), 255, LWA_ALPHA) }?;
        // SAFETY: our own live window, and a plain number for the other.
        cover.picture = unsafe { DwmRegisterThumbnail(window, handle(maximized)) }?;
        let (x, y) = (room.left - all.left, top - all.top);
        let how = DWM_THUMBNAIL_PROPERTIES {
            dwFlags: DWM_TNP_RECTDESTINATION | DWM_TNP_RECTSOURCE | DWM_TNP_VISIBLE,
            rcDestination: RECT {
                left: 0,
                top: 0,
                right: room.width,
                bottom: height,
            },
            rcSource: RECT {
                left: x,
                top: y,
                right: x + room.width,
                bottom: y + height,
            },
            fVisible: true.into(),
            ..Default::default()
        };
        // SAFETY: the picture was made above, and `how` is live.
        unsafe { DwmUpdateThumbnailProperties(cover.picture, &raw const how) }?;
        // SAFETY: our own live window.
        let _ = unsafe { ShowWindow(window, SW_SHOWNOACTIVATE) };
        // Two, because the first may already be on its way without it.
        for _ in 0..2 {
            // SAFETY: only waits until the display shows the last change.
            let _ = unsafe { DwmFlush() };
        }
        Ok(Some(cover))
    }
}

impl Drop for Cover {
    fn drop(&mut self) {
        if self.picture != 0 {
            // SAFETY: registered once, and ended once.
            let _ = unsafe { DwmUnregisterThumbnail(self.picture) };
        }
        // SAFETY: our own window, destroyed once on the thread that made it.
        let _ = unsafe { DestroyWindow(self.window) };
    }
}

extern "system" fn on_message(window: HWND, message: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    // SAFETY: passes on exactly what Windows gave us.
    unsafe { DefWindowProcW(window, message, w, l) }
}
