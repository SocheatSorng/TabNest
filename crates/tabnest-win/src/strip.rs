//! The rough tab strip: a small window of our own that lies over Explorer's title bar. It never
//! takes the focus, and only ever sees clicks on itself.

use crate::explorer::handle;
use crate::shortcuts::{ESCAPE, Shortcuts, asked, claim_escape};
use std::cell::RefCell;
use std::collections::HashMap;
use std::marker::PhantomData;
use std::sync::OnceLock;
use tabnest_core::explorer::WindowId;
use tabnest_core::group::Pick;
use tabnest_core::layout::{Area, Spot, is_roomy, plus, scaled, spot_at, tabs};
use windows::Win32::Foundation::{COLORREF, HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
use windows::Win32::Graphics::Gdi::{
    BeginPaint, CLEARTYPE_QUALITY, CLIP_DEFAULT_PRECIS, ClientToScreen, CreateFontW,
    CreateSolidBrush, DEFAULT_CHARSET, DRAW_TEXT_FORMAT, DT_CENTER, DT_END_ELLIPSIS, DT_LEFT,
    DT_NOPREFIX, DT_SINGLELINE, DT_VCENTER, DeleteObject, DrawTextW, EndPaint, FW_NORMAL, FillRect,
    HDC, InvalidateRect, OUT_DEFAULT_PRECIS, PAINTSTRUCT, SelectObject, SetBkMode, SetTextColor,
    TRANSPARENT,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Input::KeyboardAndMouse::{ReleaseCapture, SetCapture};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, GW_HWNDPREV, GWL_EXSTYLE, GetForegroundWindow,
    GetSystemMetrics, GetWindow, GetWindowLongPtrW, HWND_NOTOPMOST, HWND_TOPMOST, IDC_ARROW,
    IsWindowVisible, LoadCursorW, MA_NOACTIVATE, RegisterClassW, RegisterWindowMessageW, SM_CXDRAG,
    SM_CYDRAG, SW_HIDE, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, SWP_NOZORDER, SWP_SHOWWINDOW,
    SetWindowPos, ShowWindow, WM_CAPTURECHANGED, WM_HOTKEY, WM_LBUTTONDOWN, WM_LBUTTONUP,
    WM_MBUTTONDOWN, WM_MBUTTONUP, WM_MOUSEACTIVATE, WM_MOUSEMOVE, WM_PAINT, WM_RBUTTONUP,
    WNDCLASSW, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_POPUP,
};
use windows::core::{PCWSTR, Result, w};

/// The strip's window class, so tests can find it.
pub const CLASS: PCWSTR = w!("TabNestStrip");

/// Answers a desktop test with the number of tabs drawn.
#[cfg(feature = "test-hooks")]
pub(crate) const COUNT_TABS: u32 = windows::Win32::UI::WindowsAndMessaging::WM_APP + 1;

const BACK: COLORREF = COLORREF(0x00D8_D8D8);
/// The lines between tabs.
const LINE: COLORREF = COLORREF(0x00B0_B0B0);
const ACTIVE: COLORREF = COLORREF(0x00FF_FFFF);
/// In a mouse message: the left button is down.
pub(crate) const LEFT_HELD: usize = 1;

/// Windows 10's usual blue, for the line where a dragged tab lands.
const MARK: COLORREF = COLORREF(0x00D4_7800);
const TEXT: COLORREF = COLORREF(0x0020_2020);

/// What the user asked for. It names the window that was drawn there, never a position, so a tab that
/// closes meanwhile can't shift a click onto its neighbour.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Ask {
    Show(WindowId),
    Close(WindowId),
    /// The **+** or Ctrl+T.
    New,
    /// A shortcut for another tab.
    Pick(Pick),
    /// A right-click at this point of the screen, on a tab or on the rest of the strip.
    Menu(Option<WindowId>, i32, i32),
    /// The tab gets a window of its own.
    MoveOut(WindowId),
    /// The tab is being dragged, and the pointer is at this point of the screen.
    Drag(WindowId, i32, i32),
    /// The tab was let go here.
    Drop(WindowId, i32, i32),
    /// The drag ended without a drop.
    CancelDrag,
    Stop,
}

/// What the strip shows.
#[derive(Clone, Default, PartialEq, Eq)]
pub struct View {
    /// Each tab's window and name.
    pub tabs: Vec<(WindowId, String)>,
    pub active: usize,
    pub dpi: i32,
}

#[derive(Default)]
struct Shared {
    view: View,
    width: i32,
    height: i32,
    asks: Vec<Ask>,
    /// What happens if the button is let go in the same spot.
    pressed: Option<Ask>,
    new_taskbar: bool,
    held: Option<Held>,
    /// Where to draw the line that shows where a dragged tab lands.
    mark: Option<i32>,
}

/// A tab with the left button held down on it.
struct Held {
    window: WindowId,
    /// Where the button went down, on the screen.
    from: (i32, i32),
    /// Moved far enough to be a drag. Before that it's a click.
    dragging: bool,
}

impl Shared {
    fn spot(&self, point: LPARAM) -> Option<Spot> {
        let (x, y) = position(point);
        let inside = (0..self.height).contains(&y);
        let count = self.view.tabs.len();
        inside
            .then(|| spot_at(x, self.width, count, self.view.active, self.view.dpi))
            .flatten()
    }

    fn window(&self, index: usize) -> Option<WindowId> {
        self.view.tabs.get(index).map(|(window, _)| *window)
    }

    fn has(&self, window: WindowId) -> bool {
        self.view.tabs.iter().any(|(tab, _)| *tab == window)
    }

    /// The pointer moved while the button is held. Returns whether a drag starts now.
    fn moved(&mut self, (x, y): (i32, i32), (far_x, far_y): (i32, i32)) -> bool {
        let Some(held) = &mut self.held else {
            return false;
        };
        let near = (x - held.from.0).abs() < far_x && (y - held.from.1).abs() < far_y;
        if near && !held.dragging {
            return false;
        }
        let starts = !std::mem::replace(&mut held.dragging, true);
        let ask = Ask::Drag(held.window, x, y);
        // Only the last position counts, so a slow moment can't pile up work.
        match self.asks.last_mut() {
            Some(last @ Ask::Drag(..)) => *last = ask,
            _ => self.asks.push(ask),
        }
        starts
    }

    /// Ends a drag, if there is one, with a drop or without. Returns whether there was one.
    fn end_drag(&mut self, drop_at: Option<(i32, i32)>) -> bool {
        let Some(held) = self.held.take().filter(|held| held.dragging) else {
            return false;
        };
        self.asks.push(match drop_at {
            Some((x, y)) => Ask::Drop(held.window, x, y),
            None => Ask::CancelDrag,
        });
        true
    }

    /// Remembers the tab under the button that just went down, but not on its ×.
    fn hold(&mut self, point: LPARAM, from: (i32, i32)) {
        self.held = match self.left(point) {
            Some(Ask::Show(window)) => Some(Held {
                window,
                from,
                dragging: false,
            }),
            _ => None,
        };
    }

    /// What the left button does at a point.
    fn left(&self, point: LPARAM) -> Option<Ask> {
        match self.spot(point)? {
            Spot::Tab(index) => self.window(index).map(Ask::Show),
            Spot::Cross(index) => self.window(index).map(Ask::Close),
            Spot::Plus => Some(Ask::New),
        }
    }

    /// What the middle button does at a point.
    fn middle(&self, point: LPARAM) -> Option<Ask> {
        self.tab_at(point).map(Ask::Close)
    }

    /// The tab at a point, also on its ×.
    fn tab_at(&self, point: LPARAM) -> Option<WindowId> {
        match self.spot(point)? {
            Spot::Tab(index) | Spot::Cross(index) => self.window(index),
            Spot::Plus => None,
        }
    }
}

/// A mouse message's position. It can be negative while the button is held outside the strip.
fn position(point: LPARAM) -> (i32, i32) {
    let half = |bits: isize| {
        let low = u16::try_from(bits & 0xFFFF).unwrap_or_default();
        i32::from(low.cast_signed())
    };
    (half(point.0), half(point.0 >> 16))
}

thread_local! {
    /// Each strip's own state, by its window number.
    static SHARED: RefCell<HashMap<isize, Shared>> = RefCell::default();
}

/// Reads or changes one strip's state. A strip that is just being made or has gone has none.
fn with<T: Default>(strip: HWND, act: impl FnOnce(&mut Shared) -> T) -> T {
    let key = strip.0 as isize;
    SHARED.with_borrow_mut(|all| all.get_mut(&key).map_or_default(act))
}

/// Belongs to the thread that made it.
pub struct Strip {
    window: HWND,
    shortcuts: Shortcuts,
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
        SHARED.with_borrow_mut(|all| all.insert(window.0 as isize, Shared::default()));
        Ok(Self {
            window,
            shortcuts: Shortcuts::new(window),
            thread_bound: PhantomData,
        })
    }

    /// The strip's own window.
    #[must_use]
    pub fn id(&self) -> WindowId {
        WindowId(self.window.0 as isize)
    }

    /// Shows the strip at `area`, just in front of `explorer`. Returns whether something had come
    /// between the two.
    #[must_use]
    pub fn show(&self, area: Area, view: &View, explorer: WindowId) -> bool {
        let changed = with(self.window, |shared| {
            let changed = shared.view != *view || shared.width != area.width;
            shared.view.clone_from(view);
            (shared.width, shared.height) = (area.width, area.height);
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
        after.is_some_and(|after| after != HWND_TOPMOST)
    }

    /// What to put the strip behind, so that it lies in front of Explorer. `None` if it already does.
    ///
    /// While Explorer has the focus nothing may cover the strip. Otherwise it goes right in front
    /// of Explorer, so other programs' windows still cover both.
    fn lift_over(&self, explorer: HWND) -> Option<HWND> {
        // SAFETY: takes nothing.
        let focused = unsafe { GetForegroundWindow() } == explorer;
        if focused && self.is_in_front_of(explorer) {
            return Some(HWND_TOPMOST);
        }
        let above = visible_above(explorer);
        if !focused && above == Some(self.window) {
            return None;
        }
        // From behind Explorer, Windows can silently refuse to put the strip at the very top or right
        // behind another window. Going in front of all normal windows first has always worked, and
        // from there it can go anywhere.
        for step in [HWND_TOPMOST, HWND_NOTOPMOST] {
            let flags = SWP_NOACTIVATE | SWP_NOMOVE | SWP_NOSIZE;
            // SAFETY: only plain values are passed.
            let _ = unsafe { SetWindowPos(self.window, Some(step), 0, 0, 0, 0, flags) };
        }
        if focused {
            return Some(HWND_TOPMOST);
        }
        Some(above.filter(|w| !is_topmost(*w)).unwrap_or(HWND_NOTOPMOST))
    }

    fn is_in_front_of(&self, explorer: HWND) -> bool {
        let mut above = crate::tabs::in_front_of(WindowId(explorer.0 as isize)).into_iter();
        above.any(|window| window == self.id())
    }

    pub fn hide(&self) {
        // SAFETY: our own live window.
        let _ = unsafe { ShowWindow(self.window, SW_HIDE) };
    }

    /// Shows where a dragged tab would land, or stops showing it.
    pub fn mark(&self, line: Option<i32>) {
        let changed = with(self.window, |shared| {
            std::mem::replace(&mut shared.mark, line) != line
        });
        if changed {
            // SAFETY: our own live window.
            let _ = unsafe { InvalidateRect(Some(self.window), None, false) };
        }
    }

    /// Whether Explorer has restarted and made a new taskbar since the last call.
    #[must_use]
    pub fn taskbar_is_new(&self) -> bool {
        with(self.window, |shared| {
            std::mem::take(&mut shared.new_taskbar)
        })
    }

    /// What the user asked for since the last call.
    #[must_use]
    pub fn asks(&self) -> Vec<Ask> {
        with(self.window, |shared| std::mem::take(&mut shared.asks))
    }

    /// Whether the strip has the focus. It only should while its menu is open.
    #[must_use]
    pub fn has_focus(&self) -> bool {
        crate::titlebar::in_front() == self.id()
    }

    /// Shows the right-click menu and waits for a choice.
    #[must_use]
    pub fn menu(&self, tab: Option<WindowId>, x: i32, y: i32) -> Option<Ask> {
        let alone = with(self.window, |shared| shared.view.tabs.len() == 1);
        crate::menu::choose(self.window, tab, alone, x, y)
    }

    /// Claims the tab shortcuts, or gives them back to other programs.
    pub fn claim_shortcuts(&mut self, wanted: bool) {
        if wanted {
            self.shortcuts.claim();
        } else {
            self.shortcuts.release();
        }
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
        self.shortcuts.release();
        // SAFETY: our own window, destroyed once on the thread that made it.
        let _ = unsafe { DestroyWindow(self.window) };
        SHARED.with_borrow_mut(|all| all.remove(&(self.window.0 as isize)));
    }
}

extern "system" fn on_message(window: HWND, message: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    match message {
        WM_PAINT => paint(window),
        WM_MOUSEACTIVATE => return LRESULT(isize::try_from(MA_NOACTIVATE).unwrap_or_default()),
        WM_LBUTTONDOWN => {
            press(window, |shared| shared.left(l));
            let from = on_screen(window, l);
            with(window, |shared| shared.hold(l, from));
        }
        // The button went up without a word to us, for example while a prompt covered the screen.
        WM_MOUSEMOVE if w.0 & LEFT_HELD == 0 => end_drag(window, None),
        WM_MOUSEMOVE => {
            let at = on_screen(window, l);
            if with(window, |shared| shared.moved(at, drag_distance())) {
                claim_escape(window, true);
            }
        }
        WM_MBUTTONDOWN => press(window, |shared| shared.middle(l)),
        WM_LBUTTONUP => {
            // First, because letting go also reports that the mouse was lost, which would cancel it.
            end_drag(window, Some(on_screen(window, l)));
            let_go(window, |shared| shared.left(l));
        }
        WM_MBUTTONUP => let_go(window, |shared| shared.middle(l)),
        WM_CAPTURECHANGED => {
            end_drag(window, None);
            with(window, |shared| shared.pressed = None);
        }
        WM_HOTKEY if w.0 == ESCAPE => {
            end_drag(window, None);
            // SAFETY: takes nothing. It fails harmlessly if nothing was captured.
            let _ = unsafe { ReleaseCapture() };
        }
        WM_HOTKEY => {
            let front = crate::titlebar::in_front();
            shortcut(w.0, front);
        }
        WM_RBUTTONUP => {
            let (x, y) = on_screen(window, l);
            with(window, |shared| {
                let ask = Ask::Menu(shared.tab_at(l), x, y);
                shared.asks.push(ask);
            });
        }
        #[cfg(feature = "test-hooks")]
        COUNT_TABS => {
            // 0 asks how many tabs there are, and 1 or more which window that tab is.
            return LRESULT(with(window, |shared| match w.0.checked_sub(1) {
                None => isize::try_from(shared.view.tabs.len()).unwrap_or(-1),
                Some(tab) => shared.window(tab).map_or(0, |window| window.0),
            }));
        }
        other if other != 0 && other == taskbar_message() => {
            with(window, |shared| shared.new_taskbar = true);
        }
        // SAFETY: passes on exactly what Windows gave us.
        _ => return unsafe { DefWindowProcW(window, message, w, l) },
    }
    LRESULT(0)
}

fn end_drag(window: HWND, drop_at: Option<(i32, i32)>) {
    if with(window, |shared| shared.end_drag(drop_at)) {
        claim_escape(window, false);
    }
}

/// How far the pointer must move with the button down before Windows calls it a drag.
fn drag_distance() -> (i32, i32) {
    // SAFETY: reads one number.
    let far = |which| unsafe { GetSystemMetrics(which) }.max(1);
    (far(SM_CXDRAG), far(SM_CYDRAG))
}

/// A mouse message's position on the screen.
fn on_screen(window: HWND, point: LPARAM) -> (i32, i32) {
    let (x, y) = position(point);
    let mut point = POINT { x, y };
    // SAFETY: our own live window and a live point.
    let _ = unsafe { ClientToScreen(window, &raw mut point) };
    (point.x, point.y)
}

/// The key can reach another of our strips, just after the focus went from one to the other. So it
/// counts for the strip whose tab has the focus. Another program may also have got the focus just
/// before the key was pressed. Then it's ignored.
fn shortcut(number: usize, front: WindowId) {
    SHARED.with_borrow_mut(|all| {
        if let Some(strip) = all.values_mut().find(|strip| strip.has(front)) {
            strip.asks.extend(asked(number, front));
        }
    });
}

/// A tab is shown at once. Closing and opening wait until the button is let go in the same spot.
fn press(window: HWND, find: impl Fn(&Shared) -> Option<Ask>) {
    // SAFETY: our own live window. It then also hears when the button is let go outside it. This and
    // ReleaseCapture call `on_message` again, so nothing may be borrowed here.
    unsafe { SetCapture(window) };
    with(window, |shared| match find(shared) {
        Some(show @ Ask::Show(_)) => shared.asks.push(show),
        other => shared.pressed = other,
    });
}

fn let_go(window: HWND, find: impl Fn(&Shared) -> Option<Ask>) {
    with(window, |shared| {
        let pressed = shared.pressed.take();
        if pressed.is_some() && find(shared) == pressed {
            shared.asks.extend(pressed);
        }
    });
    // SAFETY: takes nothing. It fails harmlessly if nothing was captured.
    let _ = unsafe { ReleaseCapture() };
}

fn paint(window: HWND) {
    let mut job = PAINTSTRUCT::default();
    // SAFETY: called for WM_PAINT on our own window, and `job` is live until EndPaint.
    let canvas = unsafe { BeginPaint(window, &raw mut job) };
    with(window, |shared| draw(canvas, shared, job.rcPaint.bottom));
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
    // SAFETY: `canvas` is live for the whole call. Every brush and the font are deleted once, after
    // their last use, and each text buffer outlives its drawing call.
    unsafe {
        let (back, active) = (CreateSolidBrush(BACK), CreateSolidBrush(ACTIVE));
        let line = CreateSolidBrush(LINE);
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
        let write = |text: &str, mut area: RECT, place: DRAW_TEXT_FORMAT| {
            let mut text: Vec<u16> = text.encode_utf16().collect();
            // An empty list points nowhere, and Windows reads it all the same, which is a crash.
            if !text.is_empty() {
                let style = DT_SINGLELINE | DT_VCENTER | DT_NOPREFIX | place;
                DrawTextW(canvas, &mut text, &raw mut area, style);
            }
        };
        let places = tabs(shared.width, view.tabs.len(), view.active, view.dpi);
        for (index, ((_, name), tab)) in view.tabs.iter().zip(places).enumerate() {
            let (left, width) = (tab.left, tab.width);
            let mut box_ = RECT {
                left,
                top: 0,
                right: left + width - gap,
                bottom: height,
            };
            let brush = if index == view.active { active } else { back };
            FillRect(canvas, &raw const box_, brush);
            let end = RECT {
                left: box_.right,
                right: left + width,
                ..box_
            };
            FillRect(canvas, &raw const end, line);
            if let Some((cross, size)) = tab.cross {
                let area = RECT {
                    left: left + cross,
                    right: left + cross + size - gap,
                    ..box_
                };
                write("×", area, DT_CENTER);
                box_.right = left + cross;
            }
            // On a narrow tab every pixel goes to the name, and none to dots.
            let (margin, end) = if is_roomy(width, view.dpi) {
                (scaled(10, view.dpi), DT_END_ELLIPSIS)
            } else {
                (scaled(3, view.dpi), DT_LEFT)
            };
            if tab.cross.is_none() {
                box_.right -= margin;
            }
            box_.left += margin;
            write(name, box_, end);
        }
        let (left, width) = plus(shared.width, view.dpi);
        let area = RECT {
            left,
            top: 0,
            right: left + width,
            bottom: height,
        };
        FillRect(canvas, &raw const area, back);
        write("+", area, DT_CENTER);
        if let Some(at) = shared.mark {
            let thick = scaled(3, view.dpi);
            let left = (at - thick / 2).clamp(0, (shared.width - thick).max(0));
            let area = RECT {
                left,
                right: left + thick,
                ..area
            };
            let brush = CreateSolidBrush(MARK);
            FillRect(canvas, &raw const area, brush);
            let _ = DeleteObject(brush.into());
        }
        SelectObject(canvas, old_font);
        let _ = DeleteObject(font.into());
        let _ = DeleteObject(back.into());
        let _ = DeleteObject(active.into());
        let _ = DeleteObject(line.into());
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use windows::Win32::Graphics::Gdi::{
        CreateCompatibleBitmap, CreateCompatibleDC, DeleteDC, GetDC, GetPixel, ReleaseDC,
    };

    const A: WindowId = WindowId(11);
    const B: WindowId = WindowId(22);

    /// Two tabs of 200 with their × in the last 24, and the **+** from 400 to 430.
    fn strip() -> Shared {
        Shared {
            view: View {
                tabs: vec![(A, "a".into()), (B, "b".into())],
                active: 0,
                dpi: 96,
            },
            width: 430,
            height: 30,
            ..Shared::default()
        }
    }

    fn at(x: i16, y: i16) -> LPARAM {
        let (x, y) = (x.cast_unsigned(), y.cast_unsigned());
        LPARAM(isize::try_from(u32::from(y) << 16 | u32::from(x)).unwrap())
    }

    #[test]
    fn each_spot_does_one_thing_to_one_window() {
        let strip = strip();
        assert_eq!(strip.left(at(10, 5)), Some(Ask::Show(A)));
        assert_eq!(strip.left(at(190, 5)), Some(Ask::Close(A)));
        assert_eq!(strip.left(at(210, 5)), Some(Ask::Show(B)));
        assert_eq!(strip.left(at(410, 5)), Some(Ask::New));
        assert_eq!(strip.middle(at(10, 5)), Some(Ask::Close(A)));
        assert_eq!(strip.middle(at(390, 5)), Some(Ask::Close(B)));
        assert_eq!(strip.middle(at(410, 5)), None);
    }

    #[test]
    fn a_shortcut_counts_only_while_a_tab_has_the_focus() {
        let other = WindowId(33);
        let mut second = strip();
        second.view.tabs = vec![(other, "c".into())];
        SHARED.set(HashMap::from([(1, strip()), (2, second)]));
        let asks = || SHARED.with_borrow(|all| [1, 2].map(|strip| all[&strip].asks.clone()));
        shortcut(0, WindowId(44));
        assert_eq!(asks(), [vec![], vec![]]);
        // Each strip only gets what was pressed on its own tabs, whichever one claimed the key.
        shortcut(0, B);
        shortcut(1, B);
        shortcut(1, other);
        assert_eq!(
            asks(),
            [vec![Ask::New, Ask::Close(B)], vec![Ask::Close(other)]]
        );
    }

    /// A closing window, or one that has just opened, has no title. Drawing one used to crash.
    #[test]
    fn a_tab_without_a_name_can_be_drawn() {
        let mut strip = strip();
        for (_, name) in &mut strip.view.tabs {
            name.clear();
        }
        // SAFETY: makes a canvas in memory, which is deleted once below.
        let canvas = unsafe { CreateCompatibleDC(None) };
        for _ in 0..50 {
            draw(canvas, &strip, 30);
        }
        // SAFETY: made above, and not used again.
        assert!(unsafe { DeleteDC(canvas) }.as_bool());
    }

    /// The lines between tabs used to keep bits of old names when the tabs shifted.
    #[test]
    #[allow(
        clippy::multiple_unsafe_ops_per_block,
        reason = "one drawing sequence with one shared safety argument"
    )]
    fn drawing_leaves_nothing_of_the_old_picture() {
        const OLD: COLORREF = COLORREF(0x0000_00FF);
        let mut strip = strip();
        strip.view.tabs = vec![(A, "a".into()); 20];
        // SAFETY: every handle made here is let go once at the end, after its last use.
        let left = unsafe {
            let screen = GetDC(None);
            let canvas = CreateCompatibleDC(Some(screen));
            let bitmap = CreateCompatibleBitmap(screen, strip.width, 30);
            let previous = SelectObject(canvas, bitmap.into());
            let red = CreateSolidBrush(OLD);
            let all = RECT {
                left: 0,
                top: 0,
                right: strip.width,
                bottom: 30,
            };
            FillRect(canvas, &raw const all, red);
            draw(canvas, &strip, 30);
            let left: Vec<_> = (0..strip.width)
                .filter(|x| GetPixel(canvas, *x, 1) == OLD)
                .collect();
            SelectObject(canvas, previous);
            let _ = DeleteObject(red.into());
            let _ = DeleteObject(bitmap.into());
            let _ = DeleteDC(canvas);
            ReleaseDC(None, screen);
            left
        };
        assert_eq!(left, [], "old pixels");
    }

    #[test]
    fn a_shaky_click_is_not_a_drag() {
        let far = (4, 4);
        let mut strip = strip();
        assert!(!strip.moved((500, 500), far), "nothing is held");
        strip.hold(at(190, 5), (690, 5));
        assert!(!strip.moved((800, 5), far), "held on the ×");

        strip.hold(at(210, 5), (710, 5));
        assert!(!strip.moved((713, 2), far));
        assert!(!strip.end_drag(Some((713, 2))), "that was a click");
        assert_eq!(strip.asks, []);

        strip.hold(at(210, 5), (710, 5));
        assert!(strip.moved((714, 5), far), "starts");
        assert!(!strip.moved((720, 5), far), "goes on");
        assert!(
            !strip.moved((711, 5), far),
            "goes on, also back at the start"
        );
        assert_eq!(strip.asks, [Ask::Drag(B, 711, 5)]);
        assert!(strip.end_drag(Some((711, 6))));
        assert!(!strip.end_drag(None), "ends once");
        assert_eq!(strip.asks, [Ask::Drag(B, 711, 5), Ask::Drop(B, 711, 6)]);
    }

    #[test]
    fn nothing_happens_outside_the_strip() {
        for point in [at(-1, 5), at(190, -1), at(190, 30), at(430, 5)] {
            assert_eq!(strip().left(point), None);
            assert_eq!(strip().middle(point), None);
        }
    }

    #[test]
    fn a_tab_closes_only_if_the_button_is_let_go_on_the_same_window() {
        let try_it = |change: fn(&mut Shared), up: LPARAM| {
            let window = HWND(std::ptr::without_provenance_mut(1));
            SHARED.with_borrow_mut(|all| all.insert(1, strip()));
            with(window, |s| {
                s.pressed = s.left(at(190, 5));
                change(s);
            });
            let_go(window, |s| s.left(up));
            with(window, |s| std::mem::take(&mut s.asks))
        };
        assert_eq!(try_it(|_| {}, at(191, 6)), [Ask::Close(A)]);
        assert_eq!(try_it(|_| {}, at(100, 5)), []);
        assert_eq!(try_it(|_| {}, at(390, 5)), []);
        // The first tab closed by itself meanwhile, so another window is under the pointer.
        let closed = |s: &mut Shared| drop(s.view.tabs.remove(0));
        assert_eq!(try_it(closed, at(190, 5)), []);
    }
}
