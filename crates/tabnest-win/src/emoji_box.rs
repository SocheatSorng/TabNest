//! The small text box that asks for a tab's emoji. It is a window of our own below the tab, and the only
//! one of them that takes the focus, because the user types in it.

use crate::theme::{self, Colour, Palette};
use crate::titlebar::{in_front, room_at};
use std::cell::RefCell;
use std::marker::PhantomData;
use std::sync::Once;
use tabnest_core::emoji::Emoji;
use tabnest_core::explorer::WindowId;
use tabnest_core::layout::{Area, fit, scaled};
use windows::Win32::Foundation::{E_ACCESSDENIED, HWND, LPARAM, LRESULT, RECT, WPARAM};
use windows::Win32::Graphics::Gdi::{
    BeginPaint, CreateSolidBrush, DT_CENTER, DT_LEFT, DT_NOPREFIX, DT_SINGLELINE, DT_VCENTER,
    DeleteObject, DrawTextW, EndPaint, FillRect, FrameRect, HBRUSH, HDC, HFONT, InvalidateRect,
    PAINTSTRUCT, SelectObject, SetBkColor, SetBkMode, SetTextColor, TRANSPARENT,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Controls::{DRAWITEMSTRUCT, EM_SETLIMITTEXT, EM_SETSEL, ODS_FOCUS};
use windows::Win32::UI::Input::KeyboardAndMouse::SetFocus;
use windows::Win32::UI::WindowsAndMessaging::{
    BS_OWNERDRAW, CreateWindowExW, DefWindowProcW, DestroyWindow, ES_AUTOHSCROLL, ES_CENTER,
    GetClientRect, GetParent, GetWindowTextW, HMENU, HWND_TOPMOST, IDC_ARROW, IDCANCEL, IDOK,
    IsDialogMessageW, LoadCursorW, MSG, RegisterClassW, SWP_NOMOVE, SWP_NOSIZE, SWP_SHOWWINDOW,
    SendMessageW, SetForegroundWindow, SetWindowPos, WA_INACTIVE, WINDOW_EX_STYLE, WINDOW_STYLE,
    WM_ACTIVATE, WM_CLOSE, WM_COMMAND, WM_CTLCOLOREDIT, WM_DRAWITEM, WM_PAINT, WM_SETFOCUS,
    WM_SETFONT, WNDCLASSW, WS_CHILD, WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_POPUP, WS_TABSTOP,
    WS_VISIBLE,
};
use windows::core::{HSTRING, PCWSTR, Result, w};

/// The box's window class, so tests can find it.
pub(crate) const CLASS: PCWSTR = w!("TabNestEmoji");
/// The text field's own number. **OK** and Esc have Windows' usual ones.
const FIELD: i32 = 10;

const HINT: &str = "Press Win + . to pick one";
const REFUSED: &str = "That isn't one emoji. Try again";

/// Sizes at 100% scale.
const WIDTH: i32 = 220;
const HEIGHT: i32 = 70;
const EDGE: i32 = 10;
const LINE: i32 = 18;
const ROW: i32 = 28;
const OK_WIDTH: i32 = 56;

/// How it ended.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Answer {
    Chosen(Emoji),
    /// Esc. The focus should go back.
    Cancelled,
    /// The user clicked somewhere else, and has the focus there.
    Left,
}

struct Shared {
    field: HWND,
    dpi: i32,
    palette: Palette,
    fill: HBRUSH,
    refused: bool,
    answer: Option<Answer>,
}

thread_local! {
    /// The state of the box that is open. There is never more than one.
    static SHARED: RefCell<Option<Shared>> = const { RefCell::new(None) };
}

fn with<T: Default>(act: impl FnOnce(&mut Shared) -> T) -> T {
    SHARED.with_borrow_mut(|shared| shared.as_mut().map_or_default(act))
}

/// Open while it exists. Belongs to the thread that made it.
pub struct EmojiBox {
    window: HWND,
    fill: HBRUSH,
    fonts: [HFONT; 2],
    thread_bound: PhantomData<*const ()>,
}

impl EmojiBox {
    /// Opens the box with its left upper corner here, or as near as the display allows. Drop the one that
    /// was open before.
    ///
    /// # Errors
    /// If Windows can't create it, or doesn't give it the focus.
    pub fn open(x: i32, y: i32, dpi: i32, now: Option<&Emoji>) -> Result<Self> {
        static CLASS_MADE: Once = Once::new();
        // SAFETY: asks for this program's own handle.
        let program = unsafe { GetModuleHandleW(None) }?;
        // SAFETY: loads a cursor that is part of Windows.
        let cursor = unsafe { LoadCursorW(None, IDC_ARROW) }?;
        CLASS_MADE.call_once(|| {
            let class = WNDCLASSW {
                lpfnWndProc: Some(on_message),
                hInstance: program.into(),
                hCursor: cursor,
                lpszClassName: CLASS,
                ..Default::default()
            };
            // SAFETY: `class` is live, and its function lives as long as the program.
            unsafe { RegisterClassW(&raw const class) };
        });
        let px = |size| scaled(size, dpi);
        let wanted = Area {
            left: x,
            top: y,
            width: px(WIDTH),
            height: px(HEIGHT),
        };
        let area = room_at(x, y).map_or(wanted, |room| fit(wanted, room));
        // SAFETY: the class name and the title are fixed text, and no extra data is passed.
        let window = unsafe {
            CreateWindowExW(
                WS_EX_TOOLWINDOW | WS_EX_TOPMOST,
                CLASS,
                w!("Choose an emoji"),
                WS_POPUP,
                area.left,
                area.top,
                area.width,
                area.height,
                None,
                None,
                Some(program.into()),
                None,
            )
        }?;
        let palette = theme::current();
        // SAFETY: takes a plain number. Deleted once, in `drop`.
        let fill = unsafe { CreateSolidBrush(palette.active.gdi()) };
        // From here on `drop` cleans up, also after an error.
        let this = Self {
            window,
            fill,
            fonts: [font(16, dpi), crate::ghost::font(dpi)],
            thread_bound: PhantomData,
        };
        let field = this.child(
            w!("EDIT"),
            &now.map_or_else(HSTRING::new, |emoji| HSTRING::from(emoji.as_str())),
            (ES_CENTER | ES_AUTOHSCROLL).cast_unsigned(),
            FIELD,
            field_area(dpi),
        )?;
        this.child(
            w!("BUTTON"),
            &HSTRING::from("OK"),
            BS_OWNERDRAW.cast_unsigned(),
            IDOK.0,
            ok_area(dpi),
        )?;
        SHARED.set(Some(Shared {
            field,
            dpi,
            palette,
            fill,
            refused: false,
            answer: None,
        }));
        let [large, _] = this.fonts;
        let font = WPARAM(large.0 as usize);
        // SAFETY: our own live window, and a font that outlives it.
        unsafe { SendMessageW(field, WM_SETFONT, Some(font), None) };
        // Room for the longest emoji. What counts as one is checked later.
        // SAFETY: our own live window and plain numbers.
        unsafe { SendMessageW(field, EM_SETLIMITTEXT, Some(WPARAM(64)), None) };
        let flags = SWP_SHOWWINDOW | SWP_NOMOVE | SWP_NOSIZE;
        // SAFETY: only plain values are passed.
        unsafe { SetWindowPos(window, Some(HWND_TOPMOST), 0, 0, 0, 0, flags) }?;
        // Allowed, because the user has just chosen this in our menu.
        // SAFETY: our own live window.
        let _ = unsafe { SetForegroundWindow(window) };
        if in_front() != WindowId(window.0 as isize) {
            // The user is somewhere else already. Without the focus it would never hear that, and stay on top.
            return Err(E_ACCESSDENIED.into());
        }
        this.start_typing();
        Ok(this)
    }

    /// How it ended, once it has.
    #[must_use]
    pub fn answer(&self) -> Option<Answer> {
        with(|shared| shared.answer.take())
    }

    fn start_typing(&self) {
        let field = with(|shared| Some(shared.field));
        // SAFETY: our own live windows.
        let _ = unsafe { SetFocus(field.or(Some(self.window))) };
        select_all();
    }

    fn child(&self, kind: PCWSTR, text: &HSTRING, style: u32, id: i32, area: Area) -> Result<HWND> {
        let style = WS_CHILD | WS_VISIBLE | WS_TABSTOP | WINDOW_STYLE(style);
        let id = HMENU(std::ptr::without_provenance_mut(
            usize::try_from(id).unwrap_or(0),
        ));
        // SAFETY: a class that is part of Windows, live text, and our own live window as the parent, which
        // destroys it. For a child, the menu is only a number.
        unsafe {
            CreateWindowExW(
                WINDOW_EX_STYLE::default(),
                kind,
                text,
                style,
                area.left,
                area.top,
                area.width,
                area.height,
                Some(self.window),
                Some(id),
                None,
                None,
            )
        }
    }
}

impl Drop for EmojiBox {
    fn drop(&mut self) {
        // First, so nothing that happens while closing counts as an answer.
        SHARED.set(None);
        // SAFETY: our own window, destroyed once on the thread that made it, together with its children.
        let _ = unsafe { DestroyWindow(self.window) };
        for font in self.fonts {
            // SAFETY: made in `open`, deleted once, and no longer in use.
            let _ = unsafe { DeleteObject(font.into()) };
        }
        // SAFETY: made in `open`, deleted once, and no longer in use.
        let _ = unsafe { DeleteObject(self.fill.into()) };
    }
}

/// Lets the box handle Enter, Esc and Tab. Returns whether the message was for it.
pub(crate) fn takes(message: &MSG) -> bool {
    let Some(field) = with(|shared| Some(shared.field)) else {
        return false;
    };
    // SAFETY: takes a plain window number.
    let window = unsafe { GetParent(field) };
    // Nothing is borrowed here, because this calls `on_message`.
    // SAFETY: our own live window and a live message.
    window.is_ok_and(|window| unsafe { IsDialogMessageW(window, message) }.as_bool())
}

fn field_area(dpi: i32) -> Area {
    let px = |size| scaled(size, dpi);
    // One pixel inside the frame that `paint` draws, and in the middle of it.
    let inset = px(1).max(1);
    Area {
        left: px(EDGE) + inset,
        top: px(EDGE + LINE + 4) + px(3),
        width: px(WIDTH - 3 * EDGE - OK_WIDTH) - 2 * inset,
        height: px(ROW) - px(5),
    }
}

fn ok_area(dpi: i32) -> Area {
    let px = |size| scaled(size, dpi);
    Area {
        left: px(WIDTH - EDGE - OK_WIDTH),
        top: px(EDGE + LINE + 4),
        width: px(OK_WIDTH),
        height: px(ROW),
    }
}

fn font(size: i32, dpi: i32) -> HFONT {
    crate::ghost::font_named(w!("Segoe UI Emoji"), scaled(size, dpi))
}

fn select_all() {
    if let Some(field) = with(|shared| Some(shared.field)) {
        // SAFETY: our own live window and plain numbers.
        unsafe { SendMessageW(field, EM_SETSEL, Some(WPARAM(0)), Some(LPARAM(-1))) };
    }
}

/// Takes the emoji, or says that it isn't one.
fn accept(window: HWND) {
    let Some(field) = with(|shared| Some(shared.field)) else {
        return;
    };
    let mut text = [0; 80];
    // SAFETY: our own live window and a live buffer whose length Windows gets.
    let length = usize::try_from(unsafe { GetWindowTextW(field, &mut text) }).unwrap_or(0);
    let text = String::from_utf16_lossy(text.get(..length).unwrap_or_default());
    let emoji = Emoji::new(&text);
    let refused = emoji.is_none();
    with(|shared| {
        shared.refused = refused;
        shared.answer = emoji.map(Answer::Chosen);
    });
    if refused {
        // SAFETY: our own live window.
        let _ = unsafe { InvalidateRect(Some(window), None, false) };
        // SAFETY: our own live window.
        let _ = unsafe { SetFocus(Some(field)) };
        select_all();
    }
}

extern "system" fn on_message(window: HWND, message: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    let low = i32::try_from(w.0 & 0xFFFF).unwrap_or(0);
    let end = |answer: Answer| {
        with(|shared| {
            shared.answer.get_or_insert(answer);
        });
    };
    match message {
        WM_PAINT => paint(window),
        WM_COMMAND if low == IDOK.0 => accept(window),
        WM_COMMAND if low == IDCANCEL.0 => end(Answer::Cancelled),
        WM_CLOSE => end(Answer::Cancelled),
        WM_ACTIVATE if low.cast_unsigned() == WA_INACTIVE => end(Answer::Left),
        WM_SETFOCUS => {
            let field = with(|shared| Some(shared.field));
            // SAFETY: our own live window, or none.
            let _ = unsafe { SetFocus(field) };
        }
        WM_CTLCOLOREDIT => {
            let Some((palette, fill)) = with(|shared| Some((shared.palette, shared.fill))) else {
                return LRESULT(0);
            };
            let canvas = HDC(std::ptr::with_exposed_provenance_mut(w.0));
            // SAFETY: Windows passes a live canvas with this message.
            unsafe { SetTextColor(canvas, palette.active_text.gdi()) };
            // SAFETY: as above.
            unsafe { SetBkColor(canvas, palette.active.gdi()) };
            return LRESULT(fill.0 as isize);
        }
        WM_DRAWITEM => {
            let item = std::ptr::with_exposed_provenance::<DRAWITEMSTRUCT>(l.0.cast_unsigned());
            // SAFETY: Windows passes a live structure, or nothing, with this message to its owner.
            if let Some(item) = unsafe { item.as_ref() } {
                draw_ok(item.hDC, item.rcItem, item.itemState.0 & ODS_FOCUS.0 != 0);
            }
            return LRESULT(1);
        }
        // SAFETY: passes on exactly what Windows gave us.
        _ => return unsafe { DefWindowProcW(window, message, w, l) },
    }
    LRESULT(0)
}

fn paint(window: HWND) {
    let mut job = PAINTSTRUCT::default();
    let mut all = RECT::default();
    // SAFETY: called for WM_PAINT on our own window, and `job` is live until EndPaint.
    let canvas = unsafe { BeginPaint(window, &raw mut job) };
    // SAFETY: our own live window and a live rectangle.
    let _ = unsafe { GetClientRect(window, &raw mut all) };
    if let Some((dpi, palette, refused)) = with(|s| Some((s.dpi, s.palette, s.refused))) {
        draw(canvas, all, dpi, palette, refused);
    }
    // SAFETY: ends the BeginPaint above.
    let _ = unsafe { EndPaint(window, &raw const job) };
}

/// Everything but the text field and the button.
fn draw(canvas: HDC, all: RECT, dpi: i32, palette: Palette, refused: bool) {
    let px = |size| scaled(size, dpi);
    fill(canvas, all, palette.back);
    frame(canvas, all, palette.line);
    let field = field_area(dpi);
    let ok = ok_area(dpi);
    let field = RECT {
        left: px(EDGE),
        top: ok.top,
        right: field.left + field.width + px(1).max(1),
        bottom: ok.top + ok.height,
    };
    fill(canvas, field, palette.active);
    // The colour alone doesn't say it, the words do.
    let edge = if refused { palette.mark } else { palette.line };
    frame(canvas, field, edge);
    let line = RECT {
        left: px(EDGE),
        top: px(EDGE) - px(2),
        right: all.right - px(4),
        bottom: px(EDGE + LINE),
    };
    let text = if refused { REFUSED } else { HINT };
    write(canvas, text, line, dpi, palette.text, false);
}

fn draw_ok(canvas: HDC, area: RECT, has_focus: bool) {
    let Some((dpi, palette)) = with(|shared| Some((shared.dpi, shared.palette))) else {
        return;
    };
    ok_button(canvas, area, dpi, palette, has_focus);
}

fn ok_button(canvas: HDC, area: RECT, dpi: i32, palette: Palette, has_focus: bool) {
    fill(canvas, area, palette.button);
    let edge = if has_focus {
        palette.mark
    } else {
        palette.line
    };
    frame(canvas, area, edge);
    // In high contrast the button has the background's colour, so the plain text colour fits both.
    let ink = if palette.button == palette.back {
        palette.text
    } else {
        palette.hover_text
    };
    write(canvas, "OK", area, dpi, ink, true);
}

fn fill(canvas: HDC, area: RECT, colour: Colour) {
    // SAFETY: takes a plain number. Deleted below.
    let brush = unsafe { CreateSolidBrush(colour.gdi()) };
    // SAFETY: everything passed is live.
    unsafe { FillRect(canvas, &raw const area, brush) };
    // SAFETY: made above, and not used again.
    let _ = unsafe { DeleteObject(brush.into()) };
}

fn frame(canvas: HDC, area: RECT, colour: Colour) {
    // SAFETY: takes a plain number. Deleted below.
    let brush = unsafe { CreateSolidBrush(colour.gdi()) };
    // SAFETY: everything passed is live.
    unsafe { FrameRect(canvas, &raw const area, brush) };
    // SAFETY: made above, and not used again.
    let _ = unsafe { DeleteObject(brush.into()) };
}

fn write(canvas: HDC, text: &str, mut area: RECT, dpi: i32, colour: Colour, centred: bool) {
    let mut text: Vec<u16> = text.encode_utf16().collect();
    let place = if centred { DT_CENTER } else { DT_LEFT };
    let font = crate::ghost::font(dpi);
    // SAFETY: both are live.
    let before = unsafe { SelectObject(canvas, font.into()) };
    // SAFETY: the canvas is live.
    unsafe { SetBkMode(canvas, TRANSPARENT) };
    // SAFETY: the canvas is live.
    unsafe { SetTextColor(canvas, colour.gdi()) };
    let how = DT_SINGLELINE | DT_VCENTER | DT_NOPREFIX | place;
    // SAFETY: the canvas, the text, which is never empty, and `area` are live.
    unsafe { DrawTextW(canvas, &mut text, &raw mut area, how) };
    // SAFETY: puts back what was there, so the font can be deleted.
    unsafe { SelectObject(canvas, before) };
    // SAFETY: made above, and not used again.
    let _ = unsafe { DeleteObject(font.into()) };
}

/// The box as a picture, without the text in the field: its width, and its pixels.
#[cfg(feature = "test-hooks")]
pub(crate) fn picture(dpi: i32, palette: Palette, refused: bool) -> Result<(i32, Vec<u32>)> {
    let (right, bottom) = (scaled(WIDTH, dpi), scaled(HEIGHT, dpi));
    let canvas = crate::look::Canvas::new(right, bottom)?;
    let all = RECT {
        left: 0,
        top: 0,
        right,
        bottom,
    };
    draw(canvas.dc, all, dpi, palette, refused);
    let ok = ok_area(dpi);
    let ok = RECT {
        left: ok.left,
        top: ok.top,
        right: ok.left + ok.width,
        bottom: ok.top + ok.height,
    };
    ok_button(canvas.dc, ok, dpi, palette, false);
    Ok((right, canvas.pixels()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn everything_fits_in_the_box_at_every_scale() {
        for dpi in [96, 120, 144, 168, 192] {
            let (field, ok) = (field_area(dpi), ok_area(dpi));
            assert!(
                field.left > 0 && field.left + field.width < ok.left,
                "{dpi}"
            );
            assert!(ok.left + ok.width < scaled(WIDTH, dpi), "{dpi}");
            assert!(ok.top + ok.height < scaled(HEIGHT, dpi), "{dpi}");
            assert!(field.top >= ok.top, "{dpi}");
            assert!(field.top + field.height <= ok.top + ok.height, "{dpi}");
        }
    }
}
