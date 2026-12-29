//! The small label with a tab's name that follows the pointer while the tab is dragged.

use tabnest_core::layout::scaled;
use windows::Win32::Foundation::{COLORREF, HWND, LPARAM, WPARAM};
use windows::Win32::Graphics::Gdi::{
    CLEARTYPE_QUALITY, CLIP_DEFAULT_PRECIS, CreateFontW, DEFAULT_CHARSET, DeleteObject, FW_NORMAL,
    HFONT, OUT_DEFAULT_PRECIS,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DestroyWindow, HWND_TOPMOST, LWA_ALPHA, SWP_NOACTIVATE, SWP_NOSIZE,
    SWP_SHOWWINDOW, SendMessageW, SetLayeredWindowAttributes, SetWindowPos, WINDOW_STYLE,
    WM_SETFONT, WS_BORDER, WS_EX_LAYERED, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_EX_TOPMOST,
    WS_EX_TRANSPARENT, WS_POPUP,
};
use windows::core::{HSTRING, Result, w};

/// One line in the middle, `&` shown as it is, and dots if the name is too long.
const LABEL: WINDOW_STYLE = WINDOW_STYLE(0x0001 | 0x0080 | 0x0200 | 0x4000);

/// Gone when dropped. The mouse goes right through it.
pub struct Ghost {
    window: HWND,
    font: HFONT,
    dpi: i32,
}

impl Ghost {
    /// # Errors
    /// If Windows can't create the window. Dragging works without it.
    pub fn new(name: &str, dpi: i32) -> Result<Self> {
        let style =
            WS_EX_LAYERED | WS_EX_TRANSPARENT | WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE;
        // SAFETY: a label is part of Windows, and the name is live during the call.
        let window = unsafe {
            CreateWindowExW(
                style,
                w!("STATIC"),
                &HSTRING::from(name),
                WS_POPUP | WS_BORDER | LABEL,
                0,
                0,
                scaled(180, dpi),
                scaled(28, dpi),
                None,
                None,
                None,
                None,
            )
        }?;
        // SAFETY: only plain values and fixed text. Deleted once, after the window.
        let font = unsafe {
            CreateFontW(
                -scaled(12, dpi),
                0,
                0,
                0,
                FW_NORMAL.0.cast_signed(),
                0,
                0,
                0,
                DEFAULT_CHARSET,
                OUT_DEFAULT_PRECIS,
                CLIP_DEFAULT_PRECIS,
                CLEARTYPE_QUALITY,
                0,
                w!("Segoe UI"),
            )
        };
        let font_number = WPARAM(font.0 as usize);
        // SAFETY: our own live window, and a font that outlives it.
        unsafe { SendMessageW(window, WM_SETFONT, Some(font_number), Some(LPARAM(0))) };
        // SAFETY: our own live window and plain values.
        let _ = unsafe { SetLayeredWindowAttributes(window, COLORREF(0), 225, LWA_ALPHA) };
        Ok(Self { window, font, dpi })
    }

    /// Shows the label beside a point on the screen.
    pub fn follow(&self, x: i32, y: i32) {
        let beside = scaled(14, self.dpi);
        let flags = SWP_NOACTIVATE | SWP_NOSIZE | SWP_SHOWWINDOW;
        let (x, y) = (x + beside, y + beside);
        // SAFETY: only plain values are passed.
        let _ = unsafe { SetWindowPos(self.window, Some(HWND_TOPMOST), x, y, 0, 0, flags) };
    }
}

impl Drop for Ghost {
    fn drop(&mut self) {
        // SAFETY: our own window, destroyed once on the thread that made it.
        let _ = unsafe { DestroyWindow(self.window) };
        // SAFETY: made above, and its only window is gone.
        let _ = unsafe { DeleteObject(self.font.into()) };
    }
}
