//! The tab strip: a small window of our own that lies over Explorer's title bar. It never
//! takes the focus, and only ever sees clicks on itself.

use crate::explorer::handle;
use crate::ghost::Ghost;
use crate::look::{Canvas, Scene};
use crate::shortcuts::{ESCAPE, Shortcuts, asked, claim_escape};
use crate::theme::Palette;
use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::marker::PhantomData;
use std::sync::OnceLock;
use std::time::{Duration, Instant};
use tabnest_core::emoji::Emoji;
use tabnest_core::explorer::WindowId;
use tabnest_core::group::Pick;
use tabnest_core::layout::{Area, Spot, is_early, is_roomy, plus, scaled, spot_at, tabs};
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
use windows::Win32::Graphics::Gdi::{
    BeginPaint, BitBlt, ClientToScreen, CreateSolidBrush, DRAW_TEXT_FORMAT, DT_CENTER,
    DT_END_ELLIPSIS, DT_LEFT, DT_NOPREFIX, DT_SINGLELINE, DT_VCENTER, DeleteObject, DrawTextW,
    EndPaint, FillRect, HDC, InvalidateRect, PAINTSTRUCT, SRCCOPY, SelectObject, SetBkMode,
    SetTextColor, TRANSPARENT,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Controls::WM_MOUSELEAVE;
use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetDoubleClickTime, ReleaseCapture, SetCapture, TME_LEAVE, TRACKMOUSEEVENT, TrackMouseEvent,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, GW_HWNDPREV, GWL_EXSTYLE, GetForegroundWindow,
    GetSystemMetrics, GetWindow, GetWindowLongPtrW, HWND_NOTOPMOST, HWND_TOPMOST, IDC_ARROW,
    IsWindowVisible, KillTimer, LoadCursorW, MA_NOACTIVATE, RegisterClassW, RegisterWindowMessageW,
    SM_CXDRAG, SM_CYDRAG, SW_HIDE, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, SWP_NOZORDER,
    SWP_SHOWWINDOW, SetTimer, SetWindowPos, ShowWindow, WM_CAPTURECHANGED, WM_CLOSE, WM_HOTKEY,
    WM_LBUTTONDOWN, WM_LBUTTONUP, WM_MBUTTONDOWN, WM_MBUTTONUP, WM_MOUSEACTIVATE, WM_MOUSEMOVE,
    WM_PAINT, WM_RBUTTONUP, WM_SETTINGCHANGE, WM_SYSCOLORCHANGE, WM_THEMECHANGED, WM_TIMER,
    WNDCLASSW, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_POPUP,
};
use windows::core::{PCWSTR, Result, w};

/// The strip's window class, so tests can find it.
pub const CLASS: PCWSTR = w!("TabNestStrip");

/// Answers a desktop test with the number of tabs drawn.
#[cfg(feature = "test-hooks")]
pub(crate) const COUNT_TABS: u32 = windows::Win32::UI::WindowsAndMessaging::WM_APP + 1;

#[cfg(feature = "test-hooks")]
pub(crate) const ABOUT_EMOJI: usize = 1000;

/// With the same message: where the mouse pointer is supposed to be.
#[cfg(feature = "test-hooks")]
pub(crate) const PRETEND_POINTER: usize = usize::MAX;

/// In a mouse message: the left button is down.
pub(crate) const LEFT_HELD: usize = 1;

/// The timer that shows a tab's whole name.
const NAME_TIMER: usize = 1;
/// How long the pointer rests on a tab before its whole name shows. Windows' own labels do the same.
const NAME_AFTER_MS: u32 = 500;

/// What the user asked for. It names the window that was drawn there, never a position, so a tab that
/// closes meanwhile can't shift a click onto its neighbour.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Ask {
    Show(WindowId),
    Close(WindowId),
    /// The **+** or Ctrl+T.
    New,
    /// Ctrl+Shift+T: what closed last comes back.
    Reopen,
    /// A shortcut for another tab.
    Pick(Pick),
    /// A right-click on a tab, at this point of the screen.
    Menu(WindowId, i32, i32),
    /// The tab gets a window of its own.
    MoveOut(WindowId),
    /// The user wants to choose an emoji for the tab.
    ChooseEmoji(WindowId),
    /// The tab shows its name again.
    RemoveEmoji(WindowId),
    /// The tab is being dragged, and the pointer is at this point of the screen.
    Drag(WindowId, i32, i32),
    /// The tab was let go here.
    Drop(WindowId, i32, i32),
    /// The drag ended without a drop.
    CancelDrag,
    Stop,
}

/// One tab, as the strip shows it.
#[derive(Clone, PartialEq, Eq)]
pub struct Label {
    pub window: WindowId,
    pub name: String,
    /// Shown instead of the name.
    pub emoji: Option<Emoji>,
}

/// What the strip shows.
#[derive(Clone, Default, PartialEq, Eq)]
pub struct View {
    pub tabs: Vec<Label>,
    pub active: usize,
    pub dpi: i32,
}

impl View {
    /// Which tabs show only an emoji.
    #[must_use]
    pub fn emoji(&self) -> Vec<bool> {
        self.tabs.iter().map(|tab| tab.emoji.is_some()).collect()
    }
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
    /// What the pointer is on.
    hover: Option<Spot>,
    /// The label with the whole name of the tab that is pointed at.
    label: Option<Ghost>,
    /// Since when the active tab has been active.
    active_since: Option<Instant>,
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
    fn scene(&self, palette: Palette) -> Scene {
        let pressed = |spot: Spot| match spot {
            Spot::Plus => self.pressed == Some(Ask::New),
            Spot::Cross(index) => self
                .pressed
                .is_some_and(|ask| self.window(index).map(Ask::Close) == Some(ask)),
            Spot::Tab(_) => false,
        };
        Scene {
            view: self.view.clone(),
            width: self.width,
            height: self.height,
            hover: self.hover,
            pressed: self.hover.filter(|spot| pressed(*spot)),
            mark: self.mark,
            palette,
        }
    }

    /// The pointer is on something else now. Returns whether the picture changes, and whether it came
    /// to another tab.
    fn point_at(&mut self, spot: Option<Spot>) -> (bool, bool) {
        let tab = |spot| match spot {
            Some(Spot::Tab(index) | Spot::Cross(index)) => Some(index),
            _ => None,
        };
        let before = std::mem::replace(&mut self.hover, spot);
        (before != spot, tab(before) != tab(spot))
    }

    fn spot(&self, point: LPARAM) -> Option<Spot> {
        let (x, y) = position(point);
        let inside = (0..self.height).contains(&y);
        let emoji = self.view.emoji();
        inside
            .then(|| spot_at(x, self.width, &emoji, self.view.active, self.view.dpi))
            .flatten()
    }

    fn window(&self, index: usize) -> Option<WindowId> {
        self.view.tabs.get(index).map(|tab| tab.window)
    }

    /// Where a tab starts, from the strip's own left edge.
    fn left_of(&self, index: usize) -> Option<i32> {
        let view = &self.view;
        let all = tabs(self.width, &view.emoji(), view.active, view.dpi);
        all.get(index).map(|tab| tab.left)
    }

    fn has(&self, window: WindowId) -> bool {
        self.view.tabs.iter().any(|tab| tab.window == window)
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
            Spot::Cross(index) if self.is_new_cross(index) => self.window(index).map(Ask::Show),
            Spot::Cross(index) => self.window(index).map(Ask::Close),
            Spot::Plus => Some(Ask::New),
        }
    }

    /// Whether this × has only just appeared under the pointer, because its tab became active.
    fn is_new_cross(&self, index: usize) -> bool {
        let view = &self.view;
        let places = tabs(self.width, &view.emoji(), view.active, view.dpi);
        let comes_and_goes = places.get(index).is_some_and(|tab| tab.comes_and_goes);
        // SAFETY: reads one number.
        let double_click = Duration::from_millis(unsafe { GetDoubleClickTime() }.into());
        comes_and_goes
            && self
                .active_since
                .is_some_and(|since| is_early(since.elapsed(), double_click))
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
pub(crate) fn position(point: LPARAM) -> (i32, i32) {
    let half = |bits: isize| {
        let low = u16::try_from(bits & 0xFFFF).unwrap_or_default();
        i32::from(low.cast_signed())
    };
    (half(point.0), half(point.0 >> 16))
}

thread_local! {
    /// Each strip's own state, by its window number.
    static SHARED: RefCell<HashMap<isize, Shared>> = RefCell::default();
    /// The user's colours, until Windows says they changed.
    static PALETTE: Cell<Option<Palette>> = const { Cell::new(None) };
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
            let changed =
                shared.view != *view || (shared.width, shared.height) != (area.width, area.height);
            let active = |view: &View| view.tabs.get(view.active).map(|tab| tab.window);
            if active(&shared.view) != active(view) {
                shared.active_since = Some(Instant::now());
            }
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
        point_at(self.window, None);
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
    pub fn menu(&self, tab: WindowId, x: i32, y: i32) -> Option<Ask> {
        let about = with(self.window, |shared| {
            let tabs = &shared.view.tabs;
            let label = tabs.iter().find(|label| label.window == tab)?;
            Some(crate::menu::About {
                tab,
                alone: tabs.len() == 1,
                has_emoji: label.emoji.is_some(),
            })
        })?;
        crate::menu::choose(self.window, about, x, y)
    }

    /// The point on the screen just below a tab's left edge.
    #[must_use]
    pub fn below(&self, tab: WindowId) -> Option<(i32, i32)> {
        let (left, height) = with(self.window, |shared| {
            let index = shared.view.tabs.iter().position(|t| t.window == tab)?;
            Some((shared.left_of(index)?, shared.height))
        })?;
        let mut corner = POINT { x: left, y: height };
        // SAFETY: our own live window and a live point.
        let _ = unsafe { ClientToScreen(self.window, &raw mut corner) };
        Some((corner.x, corner.y))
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
        hide_name(self.window);
        // SAFETY: our own window, destroyed once on the thread that made it.
        let _ = unsafe { DestroyWindow(self.window) };
        let last = SHARED.with_borrow_mut(|all| {
            all.remove(&(self.window.0 as isize));
            all.is_empty()
        });
        if last {
            // At the very end of the program Windows has already unloaded Direct2D, and letting go of it
            // then is a crash.
            crate::look::forget();
        }
    }
}

extern "system" fn on_message(window: HWND, message: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    match message {
        WM_PAINT => paint(window),
        WM_SETTINGCHANGE | WM_THEMECHANGED | WM_SYSCOLORCHANGE => {
            PALETTE.set(None);
            crate::look::forget();
            repaint(window);
        }
        WM_MOUSELEAVE => point_at(window, None),
        WM_TIMER if w.0 == NAME_TIMER => show_name(window),
        WM_MOUSEACTIVATE => return LRESULT(isize::try_from(MA_NOACTIVATE).unwrap_or_default()),
        WM_LBUTTONDOWN => {
            press(window, |shared| shared.left(l));
            let from = on_screen(window, l);
            with(window, |shared| shared.hold(l, from));
        }
        // The button went up without a word to us, for example while a prompt covered the screen.
        WM_MOUSEMOVE if w.0 & LEFT_HELD == 0 => {
            end_drag(window, None);
            let spot = with(window, |shared| shared.spot(l));
            point_at(window, spot);
        }
        WM_MOUSEMOVE => {
            let at = on_screen(window, l);
            hide_name(window);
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
                let ask = shared.tab_at(l).map(|tab| Ask::Menu(tab, x, y));
                shared.asks.extend(ask);
            });
        }
        #[cfg(feature = "test-hooks")]
        COUNT_TABS if w.0 == PRETEND_POINTER => {
            if let Ok(mut point) = crate::titlebar::PRETENDED.lock() {
                *point = i32::try_from(l.0 & 0xFFFF)
                    .ok()
                    .zip(i32::try_from(l.0 >> 16).ok());
            }
        }
        #[cfg(feature = "test-hooks")]
        COUNT_TABS => {
            // 0 asks how many tabs there are, and 1 or more which window that tab is.
            // From `ABOUT_EMOJI` on: whether that tab shows an emoji.
            return LRESULT(with(window, |shared| match w.0.checked_sub(1) {
                None => isize::try_from(shared.view.tabs.len()).unwrap_or(-1),
                Some(tab) if tab >= ABOUT_EMOJI => {
                    let emoji = shared.view.emoji();
                    emoji
                        .get(tab - ABOUT_EMOJI)
                        .map_or(0, |has| isize::from(*has))
                }
                Some(tab) => shared.window(tab).map_or(0, |window| window.0),
            }));
        }
        // Without its strip a window would have hidden tabs, so closing one means quitting.
        WM_CLOSE => with(window, |shared| shared.asks.push(Ask::Stop)),
        other if other != 0 && other == taskbar_message() => {
            with(window, |shared| shared.new_taskbar = true);
        }
        // SAFETY: passes on exactly what Windows gave us.
        _ => return unsafe { DefWindowProcW(window, message, w, l) },
    }
    LRESULT(0)
}

fn repaint(window: HWND) {
    // SAFETY: our own window.
    let _ = unsafe { InvalidateRect(Some(window), None, false) };
}

/// Lights up what the pointer is on, and starts waiting to show a tab's whole name.
fn point_at(window: HWND, spot: Option<Spot>) {
    let (changed, other_tab) = with(window, |shared| shared.point_at(spot));
    if changed {
        repaint(window);
    }
    if other_tab {
        hide_name(window);
        if matches!(spot, Some(Spot::Tab(_) | Spot::Cross(_))) {
            // SAFETY: our own live window. Starting it again restarts the wait.
            unsafe { SetTimer(Some(window), NAME_TIMER, NAME_AFTER_MS, None) };
        }
    }
    if changed && spot.is_some() {
        let mut watch = TRACKMOUSEEVENT {
            cbSize: u32::try_from(size_of::<TRACKMOUSEEVENT>()).unwrap_or_default(),
            dwFlags: TME_LEAVE,
            hwndTrack: window,
            dwHoverTime: 0,
        };
        // SAFETY: `watch` is live and states its own size. It only reports on our own window.
        let _ = unsafe { TrackMouseEvent(&raw mut watch) };
    }
}

fn show_name(window: HWND) {
    stop_name_timer(window);
    let found = with(window, |shared| {
        let Some(Spot::Tab(index) | Spot::Cross(index)) = shared.hover else {
            return None;
        };
        let view = &shared.view;
        let left = shared.left_of(index)?;
        let name = view.tabs.get(index)?.name.clone();
        Some((name, left, shared.height, view.dpi))
    });
    let Some((name, left, height, dpi)) = found.filter(|(name, ..)| !name.is_empty()) else {
        return;
    };
    let mut corner = POINT { x: left, y: height };
    // SAFETY: our own live window and a live point.
    let _ = unsafe { ClientToScreen(window, &raw mut corner) };
    // Made while nothing is borrowed, because Windows sends messages meanwhile.
    if let Ok(label) = Ghost::whole_name(&name, dpi) {
        label.show(corner.x, corner.y + scaled(4, dpi));
        let before = with(window, |shared| shared.label.replace(label));
        drop(before);
    }
}

fn hide_name(window: HWND) {
    stop_name_timer(window);
    let label = with(window, |shared| shared.label.take());
    drop(label);
}

fn stop_name_timer(window: HWND) {
    // SAFETY: our own window. It fails harmlessly if the timer isn't running.
    let _ = unsafe { KillTimer(Some(window), NAME_TIMER) };
}

fn palette() -> Palette {
    PALETTE.get().unwrap_or_else(|| {
        let palette = crate::theme::current();
        PALETTE.set(Some(palette));
        palette
    })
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
    hide_name(window);
    with(window, |shared| match find(shared) {
        Some(show @ Ask::Show(_)) => shared.asks.push(show),
        other => shared.pressed = other,
    });
    repaint(window);
}

fn let_go(window: HWND, find: impl Fn(&Shared) -> Option<Ask>) {
    with(window, |shared| {
        let pressed = shared.pressed.take();
        if pressed.is_some() && find(shared) == pressed {
            shared.asks.extend(pressed);
        }
    });
    repaint(window);
    // SAFETY: takes nothing. It fails harmlessly if nothing was captured.
    let _ = unsafe { ReleaseCapture() };
}

fn paint(window: HWND) {
    let mut job = PAINTSTRUCT::default();
    // SAFETY: called for WM_PAINT on our own window, and `job` is live until EndPaint.
    let canvas = unsafe { BeginPaint(window, &raw mut job) };
    let palette = palette();
    // Drawn while nothing is borrowed, because loading the icon calls into Windows.
    if let Some(scene) = with(window, |shared| Some(shared.scene(palette))) {
        let drawn = render(&scene).and_then(|picture| {
            let (width, height) = (scene.width, scene.height);
            // SAFETY: both canvases are live.
            unsafe { BitBlt(canvas, 0, 0, width, height, Some(picture.dc), 0, 0, SRCCOPY) }
        });
        if drawn.is_err() {
            simple(canvas, &scene);
        }
    }
    // SAFETY: ends the BeginPaint above.
    let _ = unsafe { EndPaint(window, &raw const job) };
}

/// The strip as a picture. Without Direct2D it looks simpler, but it works the same.
pub(crate) fn render(scene: &Scene) -> Result<Canvas> {
    let picture = Canvas::new(scene.width, scene.height)?;
    if crate::look::draw(&picture, scene).is_err() {
        simple(picture.dc, scene);
    }
    Ok(picture)
}

#[allow(
    clippy::multiple_unsafe_ops_per_block,
    reason = "one drawing sequence with one shared safety argument"
)]
fn simple(canvas: HDC, scene: &Scene) {
    let (view, colours, height) = (&scene.view, &scene.palette, scene.height);
    let gap = scaled(1, view.dpi);
    // SAFETY: `canvas` is live for the whole call. Every brush and the font are deleted once, after
    // their last use, and each text buffer outlives its drawing call.
    unsafe {
        let (back, active) = (
            CreateSolidBrush(colours.back.gdi()),
            CreateSolidBrush(colours.active.gdi()),
        );
        let line = CreateSolidBrush(colours.line.gdi());
        let font = crate::ghost::font(view.dpi);
        let old_font = SelectObject(canvas, font.into());
        SetBkMode(canvas, TRANSPARENT);
        let write = |text: &str, mut area: RECT, place: DRAW_TEXT_FORMAT| {
            let mut text: Vec<u16> = text.encode_utf16().collect();
            // An empty list points nowhere, and Windows reads it all the same, which is a crash.
            if !text.is_empty() {
                let style = DT_SINGLELINE | DT_VCENTER | DT_NOPREFIX | place;
                DrawTextW(canvas, &mut text, &raw mut area, style);
            }
        };
        let places = tabs(scene.width, &view.emoji(), view.active, view.dpi);
        for (index, (label, tab)) in view.tabs.iter().zip(places).enumerate() {
            let (left, width) = (tab.left, tab.width);
            let mut box_ = RECT {
                left,
                top: 0,
                right: left + width - gap,
                bottom: height,
            };
            let (brush, ink) = if index == view.active {
                (active, colours.active_text)
            } else {
                (back, colours.text)
            };
            SetTextColor(canvas, ink.gdi());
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
            if let Some(emoji) = &label.emoji {
                write(emoji.as_str(), box_, DT_CENTER);
                continue;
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
            write(&label.name, box_, end);
        }
        let (left, width) = plus(scene.width, view.dpi);
        let area = RECT {
            left,
            top: 0,
            right: left + width,
            bottom: height,
        };
        FillRect(canvas, &raw const area, back);
        SetTextColor(canvas, colours.text.gdi());
        write("+", area, DT_CENTER);
        if let Some(at) = scene.mark {
            let thick = scaled(3, view.dpi);
            let left = (at - thick / 2).clamp(0, (scene.width - thick).max(0));
            let area = RECT {
                left,
                right: left + thick,
                ..area
            };
            let brush = CreateSolidBrush(colours.mark.gdi());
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
    use crate::theme::LIGHT;

    const A: WindowId = WindowId(11);
    const B: WindowId = WindowId(22);

    fn named(window: WindowId, name: &str) -> Label {
        Label {
            window,
            name: name.into(),
            emoji: None,
        }
    }

    /// Two tabs of 200 with their × in the last 24, and the **+** from 400 to 430.
    fn strip() -> Shared {
        Shared {
            view: View {
                tabs: vec![named(A, "a"), named(B, "b")],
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

    /// The second half of a double-click must not close the tab that the first half made active.
    #[test]
    fn a_cross_that_has_just_appeared_on_an_emoji_tab_does_nothing() {
        let mut strip = strip();
        strip.view.tabs[0].emoji = Emoji::new("📚");
        // The emoji tab is 52 wide, with its × in the last 24.
        strip.width = 52 + 200 + 30;
        strip.active_since = Some(Instant::now());
        assert_eq!(strip.left(at(45, 5)), Some(Ask::Show(A)));
        assert_eq!(strip.left(at(240, 5)), Some(Ask::Close(B)));
        strip.active_since = Instant::now().checked_sub(Duration::from_secs(10));
        assert_eq!(strip.left(at(45, 5)), Some(Ask::Close(A)));
        assert_eq!(strip.left(at(10, 5)), Some(Ask::Show(A)));
    }

    #[test]
    fn a_cross_that_has_just_appeared_among_many_tabs_does_nothing() {
        let mut strip = strip();
        strip.view.tabs = (1..=8).map(|n| named(WindowId(n), "a")).collect();
        strip.width = 420;
        // The first tab is active and about 100 wide, the others 41.
        strip.active_since = Some(Instant::now());
        assert_eq!(strip.left(at(90, 5)), Some(Ask::Show(WindowId(1))));
        strip.active_since = Instant::now().checked_sub(Duration::from_secs(10));
        assert_eq!(strip.left(at(90, 5)), Some(Ask::Close(WindowId(1))));
        // The right end of the one beside it only shows that tab.
        assert_eq!(strip.left(at(140, 5)), Some(Ask::Show(WindowId(2))));
    }

    #[test]
    fn a_shortcut_counts_only_while_a_tab_has_the_focus() {
        let other = WindowId(33);
        let mut second = strip();
        second.view.tabs = vec![named(other, "c")];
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
        for tab in &mut strip.view.tabs {
            tab.name.clear();
        }
        let scene = strip.scene(LIGHT);
        for _ in 0..50 {
            let picture = render(&scene).unwrap();
            simple(picture.dc, &scene);
        }
    }

    /// The lines between tabs used to keep bits of old names when the tabs shifted.
    #[test]
    fn drawing_leaves_nothing_of_the_old_picture() {
        const OLD: u32 = 0x00FF_0000;
        let mut strip = strip();
        strip.view.tabs = vec![named(A, "a"); 20];
        let scene = strip.scene(LIGHT);
        let new = |canvas: &Canvas| crate::look::draw(canvas, &scene).unwrap();
        let old = |canvas: &Canvas| simple(canvas.dc, &scene);
        for draw in [&new as &dyn Fn(&Canvas), &old] {
            let canvas = Canvas::new(scene.width, scene.height).unwrap();
            let all = RECT {
                left: 0,
                top: 0,
                right: scene.width,
                bottom: scene.height,
            };
            // SAFETY: made here, and deleted once below.
            let red = unsafe { CreateSolidBrush(crate::theme::Colour(OLD).gdi()) };
            // SAFETY: the canvas and the brush are live.
            unsafe { FillRect(canvas.dc, &raw const all, red) };
            draw(&canvas);
            // SAFETY: made above, and not used again.
            assert!(unsafe { DeleteObject(red.into()) }.as_bool());
            assert!(!canvas.pixels().contains(&OLD), "old pixels");
        }
    }

    #[test]
    fn pointing_lights_up_one_thing_and_names_one_tab() {
        let mut strip = strip();
        assert_eq!(strip.point_at(Some(Spot::Tab(0))), (true, true));
        assert_eq!(strip.point_at(Some(Spot::Tab(0))), (false, false));
        assert_eq!(strip.point_at(Some(Spot::Cross(0))), (true, false));
        // Held down, it only looks pressed while the pointer is still on it.
        strip.pressed = Some(Ask::Close(A));
        assert_eq!(strip.scene(LIGHT).pressed, Some(Spot::Cross(0)));
        assert_eq!(strip.point_at(Some(Spot::Cross(1))), (true, true));
        assert_eq!(strip.scene(LIGHT).pressed, None);
        assert_eq!(strip.point_at(Some(Spot::Plus)), (true, true));
        assert_eq!(strip.point_at(None), (true, false));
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
