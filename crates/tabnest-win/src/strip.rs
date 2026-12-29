//! The rough tab strip: a small window of our own that lies over Explorer's title bar. It never
//! takes the focus, and only ever sees clicks on itself.

use crate::explorer::handle;
use std::cell::RefCell;
use std::marker::PhantomData;
use std::sync::OnceLock;
use tabnest_core::explorer::WindowId;
use tabnest_core::layout::{Area, scaled, tab_at, tabs};
use windows::Win32::Foundation::{COLORREF, HWND, LPARAM, LRESULT, RECT, WPARAM};
use windows::Win32::Graphics::Gdi::{
    BeginPaint, CLEARTYPE_QUALITY, CLIP_DEFAULT_PRECIS, CreateFontW, CreateSolidBrush,
    DEFAULT_CHARSET, DT_END_ELLIPSIS, DT_NOPREFIX, DT_SINGLELINE, DT_VCENTER, DeleteObject,
    DrawTextW, EndPaint, FW_NORMAL, FillRect, HDC, InvalidateRect, OUT_DEFAULT_PRECIS, PAINTSTRUCT,
    SelectObject, SetBkMode, SetTextColor, TRANSPARENT,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, GW_HWNDPREV, GWL_EXSTYLE, GetForegroundWindow,
    GetWindow, GetWindowLongPtrW, HWND_NOTOPMOST, HWND_TOPMOST, IDC_ARROW, IsWindowVisible,
    LoadCursorW, MA_NOACTIVATE, RegisterClassW, RegisterWindowMessageW, SW_HIDE, SWP_NOACTIVATE,
    SWP_NOMOVE, SWP_NOSIZE, SWP_NOZORDER, SWP_SHOWWINDOW, SetWindowPos, ShowWindow, WM_LBUTTONDOWN,
    WM_MOUSEACTIVATE, WM_PAINT, WM_RBUTTONUP, WNDCLASSW, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW,
    WS_EX_TOPMOST, WS_POPUP,
};
use windows::core::{PCWSTR, Result, w};

/// The strip's window class, so tests can find it.
pub const CLASS: PCWSTR = w!("TabNestStrip");

const BACK: COLORREF = COLORREF(0x00D8_D8D8);
const ACTIVE: COLORREF = COLORREF(0x00FF_FFFF);
const TEXT: COLORREF = COLORREF(0x0020_2020);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Click {
    Tab(usize),
    /// A right-click, which stops the rough version.
    Stop,
}

/// What the strip shows.
#[derive(Clone, Default, PartialEq, Eq)]
pub struct View {
    pub names: Vec<String>,
    pub active: usize,
    pub dpi: i32,
}

#[derive(Default)]
struct Shared {
    view: View,
    width: i32,
    clicks: Vec<Click>,
    new_taskbar: bool,
}

thread_local! {
    static SHARED: RefCell<Shared> = RefCell::default();
}

/// Belongs to the thread that made it.
pub struct Strip {
    window: HWND,
    thread_bound: PhantomData<*const ()>,
}

impl Strip {
    /// # Errors
    /// If Windows can't create the window.
    pub fn create() -> Result<Self> {
        // SAFETY: asks for this program's own handle.
        let program = unsafe { GetModuleHandleW(None) }?;
        // SAFETY: loads a cursor that is part of Windows.
        let cursor = unsafe { LoadCursorW(None, IDC_ARROW) }?;
        let class = WNDCLASSW {
            lpfnWndProc: Some(on_message),
            hInstance: program.into(),
            hCursor: cursor,
            lpszClassName: CLASS,
            ..Default::default()
        };
        // SAFETY: `class` is live, and its function lives as long as the program. Registering it a
        // second time fails harmlessly.
        unsafe { RegisterClassW(&raw const class) };
        // SAFETY: the class name is fixed text, and no extra data is passed.
        let window = unsafe {
            CreateWindowExW(
                WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE,
                CLASS,
                w!(""),
                WS_POPUP,
                0,
                0,
                0,
                0,
                None,
                None,
                Some(program.into()),
                None,
            )
        }?;
        Ok(Self {
            window,
            thread_bound: PhantomData,
        })
    }

    /// Shows the strip at `area`, just in front of `explorer`.
    pub fn show(&self, area: Area, view: &View, explorer: WindowId) {
        let changed = SHARED.with_borrow_mut(|shared| {
            let changed = shared.view != *view || shared.width != area.width;
            shared.view.clone_from(view);
            shared.width = area.width;
            changed
        });
        let after = self.lift_over(handle(explorer));
        let mut flags = SWP_NOACTIVATE | SWP_SHOWWINDOW;
        if after.is_none() {
            flags |= SWP_NOZORDER;
        }
        // SAFETY: only plain values are passed.
        let _ = unsafe {
            SetWindowPos(
                self.window,
                after,
                area.left,
                area.top,
                area.width,
                area.height,
                flags,
            )
        };
        if changed {
            // SAFETY: our own live window.
            let _ = unsafe { InvalidateRect(Some(self.window), None, false) };
        }
    }

    /// What to put the strip behind, so that it lies in front of Explorer. `None` if it already does.
    ///
    /// While Explorer has the focus nothing may cover the strip. Otherwise it goes right in front
    /// of Explorer, so other programs' windows still cover both.
    fn lift_over(&self, explorer: HWND) -> Option<HWND> {
        // SAFETY: takes nothing.
        if unsafe { GetForegroundWindow() } == explorer {
            return Some(HWND_TOPMOST);
        }
        let above = visible_above(explorer);
        if above == Some(self.window) {
            return None;
        }
        // Windows can silently refuse to raise a window while another program has the focus. It
        // never refuses the very top, and going down from there is always allowed.
        let flags = SWP_NOACTIVATE | SWP_NOMOVE | SWP_NOSIZE;
        // SAFETY: only plain values are passed.
        let _ = unsafe { SetWindowPos(self.window, Some(HWND_TOPMOST), 0, 0, 0, 0, flags) };
        Some(above.filter(|w| !is_topmost(*w)).unwrap_or(HWND_NOTOPMOST))
    }

    pub fn hide(&self) {
        // SAFETY: our own live window.
        let _ = unsafe { ShowWindow(self.window, SW_HIDE) };
    }

    /// Whether Explorer has restarted and made a new taskbar since the last call.
    #[must_use]
    pub fn taskbar_is_new(&self) -> bool {
        SHARED.with_borrow_mut(|shared| std::mem::take(&mut shared.new_taskbar))
    }

    /// The clicks since the last call.
    #[must_use]
    pub fn clicks(&self) -> Vec<Click> {
        SHARED.with_borrow_mut(|shared| std::mem::take(&mut shared.clicks))
    }
}

/// The nearest visible window in front of this one.
fn visible_above(mut window: HWND) -> Option<HWND> {
    // The order can change while we walk it, so stop at some point.
    for _ in 0..1000 {
        // SAFETY: takes a plain window number. A stale one, or the front window, returns an error.
        window = unsafe { GetWindow(window, GW_HWNDPREV) }.ok()?;
        // SAFETY: takes a plain window number.
        if unsafe { IsWindowVisible(window) }.as_bool() {
            return Some(window);
        }
    }
    None
}

pub(crate) fn is_topmost(window: HWND) -> bool {
    // SAFETY: reads one number, and a stale window number returns 0.
    let style = unsafe { GetWindowLongPtrW(window, GWL_EXSTYLE) };
    style & isize::try_from(WS_EX_TOPMOST.0).unwrap_or(0) != 0
}

/// Windows sends this message to every program when Explorer has made a new taskbar.
pub(crate) fn taskbar_message() -> u32 {
    static MESSAGE: OnceLock<u32> = OnceLock::new();
    // SAFETY: takes fixed text. Every program gets the same number for it.
    *MESSAGE.get_or_init(|| unsafe { RegisterWindowMessageW(w!("TaskbarCreated")) })
}

impl Drop for Strip {
    fn drop(&mut self) {
        // SAFETY: our own window, destroyed once on the thread that made it.
        let _ = unsafe { DestroyWindow(self.window) };
    }
}

extern "system" fn on_message(window: HWND, message: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    match message {
        WM_PAINT => paint(window),
        WM_MOUSEACTIVATE => return LRESULT(isize::try_from(MA_NOACTIVATE).unwrap_or_default()),
        WM_LBUTTONDOWN => {
            // The low 16 bits hold the horizontal position, which is never negative inside us.
            let x = i32::try_from(l.0 & 0xFFFF).unwrap_or(-1);
            SHARED.with_borrow_mut(|shared| {
                if let Some(tab) = tab_at(x, shared.width, shared.view.names.len()) {
                    shared.clicks.push(Click::Tab(tab));
                }
            });
        }
        WM_RBUTTONUP => SHARED.with_borrow_mut(|shared| shared.clicks.push(Click::Stop)),
        other if other != 0 && other == taskbar_message() => {
            SHARED.with_borrow_mut(|shared| shared.new_taskbar = true);
        }
        // SAFETY: passes on exactly what Windows gave us.
        _ => return unsafe { DefWindowProcW(window, message, w, l) },
    }
    LRESULT(0)
}

fn paint(window: HWND) {
    let mut job = PAINTSTRUCT::default();
    // SAFETY: called for WM_PAINT on our own window, and `job` is live until EndPaint.
    let canvas = unsafe { BeginPaint(window, &raw mut job) };
    SHARED.with_borrow(|shared| draw(canvas, shared, job.rcPaint.bottom));
    // SAFETY: ends the BeginPaint above.
    let _ = unsafe { EndPaint(window, &raw const job) };
}

#[allow(
    clippy::multiple_unsafe_ops_per_block,
    reason = "one drawing sequence with one shared safety argument"
)]
fn draw(canvas: HDC, shared: &Shared, height: i32) {
    let view = &shared.view;
    let gap = scaled(1, view.dpi);
    let margin = scaled(10, view.dpi);
    // SAFETY: `canvas` is live for the whole call. Every brush and the font are deleted once, after
    // their last use, and each text buffer outlives its drawing call.
    unsafe {
        let (back, active) = (CreateSolidBrush(BACK), CreateSolidBrush(ACTIVE));
        let font = CreateFontW(
            -scaled(12, view.dpi),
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
        );
        let old_font = SelectObject(canvas, font.into());
        SetBkMode(canvas, TRANSPARENT);
        SetTextColor(canvas, TEXT);
        let places = tabs(shared.width, view.names.len());
        for (index, (name, (left, width))) in view.names.iter().zip(places).enumerate() {
            let mut box_ = RECT {
                left,
                top: 0,
                right: left + width - gap,
                bottom: height,
            };
            let brush = if index == view.active { active } else { back };
            FillRect(canvas, &raw const box_, brush);
            box_.left += margin;
            box_.right -= margin;
            let mut text: Vec<u16> = name.encode_utf16().collect();
            let style = DT_SINGLELINE | DT_VCENTER | DT_END_ELLIPSIS | DT_NOPREFIX;
            DrawTextW(canvas, &mut text, &raw mut box_, style);
        }
        SelectObject(canvas, old_font);
        let _ = DeleteObject(font.into());
        let _ = DeleteObject(back.into());
        let _ = DeleteObject(active.into());
    }
}
