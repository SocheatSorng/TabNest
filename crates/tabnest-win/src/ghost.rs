//! A small label with a tab's name: beside the pointer while the tab is dragged, and below the tab
//! while it is pointed at.

use crate::theme::{self, Palette};
use crate::titlebar::room_at;
use std::sync::Once;
use tabnest_core::layout::{Area, fit, scaled};
use windows::Win32::Foundation::{COLORREF, HWND, LPARAM, LRESULT, RECT, WPARAM};
use windows::Win32::Graphics::Gdi::{
    BeginPaint, CLEARTYPE_QUALITY, CLIP_DEFAULT_PRECIS, CreateCompatibleDC, CreateFontW,
    CreateSolidBrush, DEFAULT_CHARSET, DRAW_TEXT_FORMAT, DT_CALCRECT, DT_EDITCONTROL,
    DT_END_ELLIPSIS, DT_NOPREFIX, DT_SINGLELINE, DT_WORDBREAK, DeleteDC, DeleteObject, DrawTextW,
    EndPaint, FW_NORMAL, FillRect, FrameRect, HDC, HFONT, OUT_DEFAULT_PRECIS, PAINTSTRUCT,
    SelectObject, SetBkMode, SetTextColor, TRANSPARENT,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, GWLP_USERDATA, GetClientRect,
    GetWindowLongPtrW, GetWindowTextW, HWND_TOPMOST, LWA_ALPHA, RegisterClassW, SWP_NOACTIVATE,
    SWP_NOSIZE, SWP_SHOWWINDOW, SetLayeredWindowAttributes, SetWindowLongPtrW, SetWindowPos,
    WM_PAINT, WNDCLASSW, WS_EX_LAYERED, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_EX_TOPMOST,
    WS_EX_TRANSPARENT, WS_POPUP,
};
use windows::core::{HSTRING, PCWSTR, Result, w};

const CLASS: PCWSTR = w!("TabNestLabel");
const DRAGGED: DRAW_TEXT_FORMAT = DRAW_TEXT_FORMAT(DT_SINGLELINE.0 | DT_END_ELLIPSIS.0);
/// The whole name, on as many lines as it needs. A name without spaces breaks anywhere.
const WHOLE: DRAW_TEXT_FORMAT = DRAW_TEXT_FORMAT(DT_WORDBREAK.0 | DT_EDITCONTROL.0);

/// The label with a whole name is never wider than this, at 100% scale.
const WIDEST: i32 = 400;

/// Gone when dropped. The mouse goes right through it.
pub struct Ghost {
    window: HWND,
    size: (i32, i32),
    dpi: i32,
}

impl Ghost {
    /// The label for a dragged tab, on one line.
    ///
    /// # Errors
    /// If Windows can't create the window. Dragging works without it.
    pub fn new(name: &str, dpi: i32) -> Result<Self> {
        Self::create(name, dpi, DRAGGED, 180)
    }

    /// The label with a tab's whole name.
    ///
    /// # Errors
    /// If Windows can't create the window.
    pub fn whole_name(name: &str, dpi: i32) -> Result<Self> {
        Self::create(name, dpi, WHOLE, WIDEST)
    }

    fn create(name: &str, dpi: i32, how: DRAW_TEXT_FORMAT, widest: i32) -> Result<Self> {
        static CLASS_MADE: Once = Once::new();
        // SAFETY: asks for this program's own handle.
        let program = unsafe { GetModuleHandleW(None) }?;
        CLASS_MADE.call_once(|| {
            let class = WNDCLASSW {
                lpfnWndProc: Some(on_message),
                hInstance: program.into(),
                lpszClassName: CLASS,
                ..Default::default()
            };
            // SAFETY: `class` is live, and its function lives as long as the program.
            unsafe { RegisterClassW(&raw const class) };
        });
        let (width, height) = measure(name, dpi, how, scaled(widest, dpi));
        let style =
            WS_EX_LAYERED | WS_EX_TRANSPARENT | WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE;
        // SAFETY: the class name is fixed text, and the name is live during the call.
        let window = unsafe {
            CreateWindowExW(
                style,
                CLASS,
                &HSTRING::from(name),
                WS_POPUP,
                0,
                0,
                width,
                height,
                None,
                None,
                Some(program.into()),
                None,
            )
        }?;
        let ghost = Self {
            window,
            size: (width, height),
            dpi,
        };
        // SAFETY: our own live window, and a plain number that only `on_message` reads.
        unsafe { SetWindowLongPtrW(window, GWLP_USERDATA, pack(dpi, how)) };
        let solid = if how == DRAGGED { 235 } else { 255 };
        // SAFETY: our own live window and plain values.
        unsafe { SetLayeredWindowAttributes(window, COLORREF(0), solid, LWA_ALPHA) }?;
        Ok(ghost)
    }

    /// Shows the label beside a point on the screen.
    pub fn follow(&self, x: i32, y: i32) {
        let beside = scaled(14, self.dpi);
        self.show(x + beside, y + beside);
    }

    /// Shows the label with its left upper corner here, or as near as the display allows.
    pub fn show(&self, x: i32, y: i32) {
        let wanted = Area {
            left: x,
            top: y,
            width: self.size.0,
            height: self.size.1,
        };
        let area = room_at(x, y).map_or(wanted, |room| fit(wanted, room));
        let (x, y) = (area.left, area.top);
        let flags = SWP_NOACTIVATE | SWP_NOSIZE | SWP_SHOWWINDOW;
        // SAFETY: only plain values are passed.
        let _ = unsafe { SetWindowPos(self.window, Some(HWND_TOPMOST), x, y, 0, 0, flags) };
    }
}

impl Drop for Ghost {
    fn drop(&mut self) {
        // SAFETY: our own window, destroyed once on the thread that made it.
        let _ = unsafe { DestroyWindow(self.window) };
    }
}

fn pack(dpi: i32, how: DRAW_TEXT_FORMAT) -> isize {
    isize::try_from(dpi).unwrap_or(96) * 2 + isize::from(how == WHOLE)
}

/// The space around the name: at the sides, and above and below.
fn margins(dpi: i32) -> (i32, i32) {
    (scaled(9, dpi), scaled(6, dpi))
}

fn measure(name: &str, dpi: i32, how: DRAW_TEXT_FORMAT, widest: i32) -> (i32, i32) {
    let (side, above) = margins(dpi);
    // SAFETY: takes nothing. Deleted below.
    let canvas = unsafe { CreateCompatibleDC(None) };
    let mut area = RECT {
        right: widest - 2 * side,
        ..Default::default()
    };
    write(canvas, name, &mut area, dpi, how | DT_CALCRECT);
    // SAFETY: made above.
    let _ = unsafe { DeleteDC(canvas) };
    let width = (area.right + 2 * side).min(widest);
    (width, area.bottom + 2 * above)
}

/// The font for names. Whoever asks for it deletes it.
pub(crate) fn font(dpi: i32) -> HFONT {
    font_named(w!("Segoe UI"), scaled(12, dpi))
}

/// Any font, by its fixed name. Whoever asks for it deletes it.
pub(crate) fn font_named(name: PCWSTR, size: i32) -> HFONT {
    // SAFETY: only plain values and fixed text.
    unsafe {
        CreateFontW(
            -size,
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
            name,
        )
    }
}

#[allow(
    clippy::multiple_unsafe_ops_per_block,
    reason = "one drawing sequence with one shared safety argument"
)]
fn write(canvas: HDC, name: &str, area: &mut RECT, dpi: i32, how: DRAW_TEXT_FORMAT) {
    let mut name: Vec<u16> = name.encode_utf16().collect();
    // An empty list points nowhere, and Windows reads it all the same, which is a crash.
    if name.is_empty() {
        name.push(u16::from(b' '));
    }
    // SAFETY: the canvas, the name and `area` are live. The font is deleted once, after its last use.
    unsafe {
        let font = font(dpi);
        let before = SelectObject(canvas, font.into());
        DrawTextW(canvas, &mut name, area, how | DT_NOPREFIX);
        SelectObject(canvas, before);
        let _ = DeleteObject(font.into());
    }
}

#[allow(
    clippy::multiple_unsafe_ops_per_block,
    reason = "one drawing sequence with one shared safety argument"
)]
fn draw(canvas: HDC, name: &str, all: RECT, dpi: i32, how: DRAW_TEXT_FORMAT, colours: Palette) {
    // SAFETY: the canvas is live, and both brushes are deleted once, after their last use.
    unsafe {
        let back = CreateSolidBrush(colours.back.gdi());
        let line = CreateSolidBrush(colours.line.gdi());
        FillRect(canvas, &raw const all, back);
        FrameRect(canvas, &raw const all, line);
        let _ = DeleteObject(back.into());
        let _ = DeleteObject(line.into());
        SetBkMode(canvas, TRANSPARENT);
        SetTextColor(canvas, colours.text.gdi());
    }
    let (side, above) = margins(dpi);
    let mut area = RECT {
        left: all.left + side,
        top: all.top + above,
        right: all.right - side,
        bottom: all.bottom,
    };
    write(canvas, name, &mut area, dpi, how);
}

/// The label with a whole name as a picture: its width, and its pixels.
#[cfg(feature = "test-hooks")]
pub(crate) fn picture(name: &str, dpi: i32, colours: Palette) -> Result<(i32, Vec<u32>)> {
    let (right, bottom) = measure(name, dpi, WHOLE, scaled(WIDEST, dpi));
    let canvas = crate::look::Canvas::new(right, bottom)?;
    let all = RECT {
        left: 0,
        top: 0,
        right,
        bottom,
    };
    draw(canvas.dc, name, all, dpi, WHOLE, colours);
    Ok((right, canvas.pixels()))
}

extern "system" fn on_message(window: HWND, message: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    if message == WM_PAINT {
        paint(window);
        return LRESULT(0);
    }
    // SAFETY: passes on exactly what Windows gave us.
    unsafe { DefWindowProcW(window, message, w, l) }
}

#[allow(
    clippy::multiple_unsafe_ops_per_block,
    reason = "one drawing sequence with one shared safety argument"
)]
fn paint(window: HWND) {
    let mut name = [0u16; 260];
    let mut job = PAINTSTRUCT::default();
    let mut area = RECT::default();
    // SAFETY: called for WM_PAINT on our own window. Everything passed is live, and both brushes are
    // deleted once, after their last use.
    unsafe {
        let canvas = BeginPaint(window, &raw mut job);
        let length = usize::try_from(GetWindowTextW(window, &mut name)).unwrap_or(0);
        let packed = GetWindowLongPtrW(window, GWLP_USERDATA);
        let _ = GetClientRect(window, &raw mut area);
        let dpi = i32::try_from(packed / 2).unwrap_or(96);
        let how = if packed % 2 == 1 { WHOLE } else { DRAGGED };
        let name = String::from_utf16_lossy(name.get(..length).unwrap_or_default());
        draw(canvas, &name, area, dpi, how, theme::current());
        let _ = EndPaint(window, &raw const job);
    }
}
