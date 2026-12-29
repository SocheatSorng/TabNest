//! Lets the desktop tests act on windows they opened themselves. Never part of the program.

use crate::com::Com;
use crate::explorer::{browsers, handle, read};
use crate::titlebar::State;
use std::sync::mpsc::channel;
use std::thread::JoinHandle;
use std::time::{Duration, Instant};
use tabnest_core::explorer::WindowId;
use tabnest_core::layout::Area;
use windows::Win32::Foundation::{E_FAIL, E_INVALIDARG, HWND, LPARAM, POINT, WPARAM};
use windows::Win32::Graphics::Gdi::{
    BI_RGB, BITMAPINFO, BITMAPINFOHEADER, BitBlt, CreateCompatibleBitmap, CreateCompatibleDC,
    DIB_RGB_COLORS, DeleteDC, DeleteObject, GetDC, GetDIBits, ReleaseDC, SRCCOPY, SelectObject,
};
use windows::Win32::System::Com::{CLSCTX_ALL, CoCreateInstance};
use windows::Win32::System::Variant::VARIANT;
use windows::Win32::UI::Accessibility::NotifyWinEvent;
use windows::Win32::UI::Accessibility::{CUIAutomation, IUIAutomation, TreeScope_Children};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    INPUT, INPUT_0, INPUT_KEYBOARD, KEYBD_EVENT_FLAGS, KEYBDINPUT, KEYEVENTF_KEYUP, MOD_CONTROL,
    MOD_NOREPEAT, MOD_SHIFT, RegisterHotKey, SendInput, UnregisterHotKey, VIRTUAL_KEY, VK_CONTROL,
    VK_ESCAPE, VK_F24, VK_LWIN, VK_OEM_PERIOD, VK_SHIFT,
};
use windows::Win32::UI::Shell::{IWebBrowser2, NOTIFYICONIDENTIFIER, Shell_NotifyIconGetRect};
use windows::Win32::UI::WindowsAndMessaging::{
    AllowSetForegroundWindow, CreateWindowExW, DestroyWindow, DispatchMessageW,
    EVENT_SYSTEM_CAPTUREEND, EVENT_SYSTEM_CAPTURESTART, FindWindowExW, GA_ROOT, GW_HWNDNEXT,
    GetAncestor, GetClassNameW, GetForegroundWindow, GetMessageW, GetShellWindow, GetTopWindow,
    GetWindow, GetWindowThreadProcessId, IsWindowVisible, MSG, OBJID_WINDOW, PM_REMOVE,
    PeekMessageW, PostMessageW, SC_CLOSE, SC_MAXIMIZE, SC_RESTORE, SMTO_ABORTIFHUNG,
    SWP_ASYNCWINDOWPOS, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, SWP_NOZORDER, SendMessageTimeoutW,
    SetForegroundWindow, SetWindowPos, WM_CHAR, WM_CLOSE, WM_CONTEXTMENU, WM_HOTKEY, WM_KEYDOWN,
    WM_LBUTTONDOWN, WM_LBUTTONUP, WM_MBUTTONDOWN, WM_MBUTTONUP, WM_MOUSEMOVE, WM_NCHITTEST,
    WM_QUIT, WM_RBUTTONUP, WM_SETTEXT, WM_SYSCOMMAND, WS_EX_TOOLWINDOW, WS_POPUP, WS_VISIBLE,
    WindowFromPoint,
};
use windows::core::{BSTR, Error, HSTRING, Interface, Result, w};

/// What kind of window this is, as its program calls it.
#[must_use]
pub fn kind(window: WindowId) -> String {
    let mut name = [0; 256];
    // SAFETY: the buffer is live and writable, and Windows gets its length.
    let length = unsafe { GetClassNameW(handle(window), &mut name) };
    let name = name.get(..usize::try_from(length).unwrap_or(0));
    String::from_utf16_lossy(name.unwrap_or_default())
}

/// The hidden window behind that program's icon.
fn tray_window(process: u32) -> Option<HWND> {
    let mut last = None;
    // SAFETY: a plain window number and fixed text. The search ends with an error.
    while let Ok(window) = unsafe { FindWindowExW(None, last, crate::tray::CLASS, None) } {
        let mut owner = 0;
        // SAFETY: `owner` is a live out-pointer.
        unsafe { GetWindowThreadProcessId(window, Some(&raw mut owner)) };
        if owner == process {
            return Some(window);
        }
        last = Some(window);
    }
    None
}

/// Whether the taskbar has that program's icon, also if it hides it behind the arrow.
#[must_use]
pub fn has_icon(process: u32) -> bool {
    let Some(window) = tray_window(process) else {
        return false;
    };
    let icon = NOTIFYICONIDENTIFIER {
        cbSize: u32::try_from(size_of::<NOTIFYICONIDENTIFIER>()).unwrap_or(0),
        hWnd: window,
        uID: crate::tray::ICON,
        ..Default::default()
    };
    // SAFETY: `icon` is live and states its own size.
    unsafe { Shell_NotifyIconGetRect(&raw const icon) }.is_ok()
}

/// Clicks the icon beside the clock: the window behind it hears the same message as for a real click.
///
/// # Errors
/// If that program has no such window.
pub fn click_tray(process: u32) -> Result<WindowId> {
    // SAFETY: takes a plain process number.
    let _ = unsafe { AllowSetForegroundWindow(process) };
    let window = tray_window(process).ok_or(E_FAIL)?;
    let click = LPARAM(isize::try_from(WM_CONTEXTMENU).unwrap_or(0));
    // SAFETY: the message carries only numbers.
    unsafe {
        PostMessageW(
            Some(window),
            crate::tray::CLICKED,
            WPARAM(0x012C_012C),
            click,
        )
    }?;
    Ok(WindowId(window.0 as isize))
}

/// Asks a window to close, like clicking its ×.
///
/// # Errors
/// If the window is gone.
pub fn close(id: WindowId) -> Result<()> {
    // SAFETY: a posted WM_CLOSE carries no pointers.
    unsafe { PostMessageW(Some(handle(id)), WM_CLOSE, WPARAM(0), LPARAM(0)) }
}

/// # Errors
/// If the window is gone.
pub fn move_to(id: WindowId, x: i32, y: i32, width: i32, height: i32) -> Result<()> {
    let flags = SWP_NOZORDER | SWP_NOACTIVATE | SWP_ASYNCWINDOWPOS;
    // SAFETY: only plain values are passed.
    unsafe { SetWindowPos(handle(id), None, x, y, width, height, flags) }
}

/// Resizes a window and waits until Explorer has done it, like one step of a drag at its edge.
///
/// # Errors
/// If the window is gone.
pub fn resize(id: WindowId, width: i32, height: i32) -> Result<()> {
    let flags = SWP_NOZORDER | SWP_NOACTIVATE | SWP_NOMOVE;
    // SAFETY: only plain values are passed.
    unsafe { SetWindowPos(handle(id), None, 0, 0, width, height, flags) }
}

/// Moves a window and waits until Explorer has done it, like one step of dragging it.
///
/// # Errors
/// If the window is gone.
pub fn shift(id: WindowId, x: i32, y: i32) -> Result<()> {
    let flags = SWP_NOZORDER | SWP_NOACTIVATE | SWP_NOSIZE;
    // SAFETY: only plain values are passed.
    unsafe { SetWindowPos(handle(id), None, x, y, 0, 0, flags) }
}

/// A shortcut on F24, a key keyboards don't have. Pressing it gives this program the right to move
/// the focus, exactly as a user pressing a `TabNest` shortcut does.
pub struct Shortcut(());

impl Shortcut {
    /// # Errors
    /// If another program already uses F24.
    pub fn register() -> Result<Self> {
        // SAFETY: belongs to this thread, and `Drop` removes it.
        unsafe { RegisterHotKey(None, 1, MOD_NOREPEAT, u32::from(VK_F24.0)) }?;
        Ok(Self(()))
    }

    /// Presses the shortcut and waits until it arrives here. False if it never does.
    #[must_use]
    pub fn press(&self) -> bool {
        send(&[VK_F24]);
        let start = Instant::now();
        while start.elapsed() < Duration::from_secs(1) {
            let mut message = MSG::default();
            // SAFETY: `message` is live and writable.
            let found =
                unsafe { PeekMessageW(&raw mut message, None, WM_HOTKEY, WM_HOTKEY, PM_REMOVE) };
            if found.as_bool() {
                return true;
            }
            std::thread::yield_now();
        }
        false
    }
}

/// Presses the keys together, then lets them go in the opposite order.
fn send(keys: &[VIRTUAL_KEY]) {
    let input = |key: &VIRTUAL_KEY, flags: KEYBD_EVENT_FLAGS| INPUT {
        r#type: INPUT_KEYBOARD,
        Anonymous: INPUT_0 {
            ki: KEYBDINPUT {
                wVk: *key,
                dwFlags: flags,
                ..Default::default()
            },
        },
    };
    let down = keys.iter().map(|k| input(k, KEYBD_EVENT_FLAGS(0)));
    let up = keys.iter().rev().map(|k| input(k, KEYEVENTF_KEYUP));
    let all: Vec<INPUT> = down.chain(up).collect();
    let size = i32::try_from(size_of::<INPUT>()).unwrap_or(0);
    // SAFETY: `all` is live, and `size` is the size of one entry.
    unsafe { SendInput(&all, size) };
}

/// Presses Win + . to open Windows' own list of emoji, or Esc to close it. Only while the box for an emoji
/// has the focus, so that no other program gets these keys. Returns whether it did.
#[must_use]
pub fn windows_emoji_list(open: WindowId, show: bool) -> bool {
    let has_focus = crate::titlebar::in_front() == open;
    if has_focus {
        let keys: &[VIRTUAL_KEY] = if show {
            &[VK_LWIN, VK_OEM_PERIOD]
        } else {
            &[VK_ESCAPE]
        };
        send(keys);
    }
    has_focus
}

/// Whether some program owns Ctrl+key, or Ctrl+Shift+key.
#[must_use]
pub fn is_claimed(shift: bool, key: u16) -> bool {
    let modifiers = if shift {
        MOD_CONTROL | MOD_SHIFT
    } else {
        MOD_CONTROL
    };
    // SAFETY: belongs to this thread, and is given back at once.
    let free = unsafe { RegisterHotKey(None, 2, modifiers, u32::from(key)) }.is_ok();
    if free {
        // SAFETY: removes the shortcut registered above.
        let _ = unsafe { UnregisterHotKey(None, 2) };
    }
    !free
}

/// Presses Ctrl+key, or Ctrl+Shift+key, but only while it is claimed. The owner's own programs can
/// then never receive it. Returns whether it was pressed.
#[must_use]
pub fn press_claimed(shift: bool, key: u16) -> bool {
    let claimed = is_claimed(shift, key);
    if claimed && shift {
        send(&[VK_CONTROL, VK_SHIFT, VIRTUAL_KEY(key)]);
    } else if claimed {
        send(&[VK_CONTROL, VIRTUAL_KEY(key)]);
    }
    claimed
}

/// A small window on a thread of its own, standing in for another program.
pub struct Elsewhere {
    window: WindowId,
    thread: Option<JoinHandle<()>>,
}

impl Elsewhere {
    /// `None` if Windows can't create the window.
    #[must_use]
    pub fn open() -> Option<Self> {
        let (sender, made) = channel();
        let thread = std::thread::spawn(move || {
            let (kind, style) = (WS_EX_TOOLWINDOW, WS_POPUP | WS_VISIBLE);
            let (class, empty) = (w!("STATIC"), w!(""));
            // SAFETY: a class that is part of Windows, fixed text, and no extra data.
            let made = unsafe {
                CreateWindowExW(
                    kind, class, empty, style, 900, 20, 120, 40, None, None, None, None,
                )
            };
            let Ok(window) = made else { return };
            let _ = sender.send(WindowId(window.0 as isize));
            let mut message = MSG::default();
            // SAFETY: `message` is live and writable. It ends at the WM_QUIT from `Drop`.
            while unsafe { GetMessageW(&raw mut message, None, 0, 0) }.0 > 0 {
                // SAFETY: `message` was just filled in by GetMessageW.
                unsafe { DispatchMessageW(&raw const message) };
            }
            // SAFETY: our own window, destroyed once on the thread that made it.
            let _ = unsafe { DestroyWindow(window) };
        });
        Some(Self {
            window: made.recv().ok()?,
            thread: Some(thread),
        })
    }

    /// Takes the focus. Call right after `Shortcut::press`.
    #[must_use]
    pub fn focus(&self) -> bool {
        // SAFETY: our own live window.
        unsafe { SetForegroundWindow(handle(self.window)) }.as_bool()
    }
}

impl Drop for Elsewhere {
    fn drop(&mut self) {
        // SAFETY: a posted WM_QUIT carries no pointers.
        let _ = unsafe { PostMessageW(Some(handle(self.window)), WM_QUIT, WPARAM(0), LPARAM(0)) };
        let _ = self.thread.take().map(JoinHandle::join);
    }
}

impl Drop for Shortcut {
    fn drop(&mut self) {
        // SAFETY: removes the shortcut registered by this thread.
        let _ = unsafe { UnregisterHotKey(None, 1) };
    }
}

/// The window people see at a point on the screen.
#[must_use]
pub fn window_at(x: i32, y: i32) -> WindowId {
    // SAFETY: takes a plain point.
    let part = unsafe { WindowFromPoint(POINT { x, y }) };
    // SAFETY: takes a plain window number. A stale one returns none.
    WindowId(unsafe { GetAncestor(part, GA_ROOT) }.0 as isize)
}

/// The tab strip of one process: its window number, and where it is if it can be seen. Of several
/// strips, one that can be seen.
#[must_use]
pub fn strip_of(process: u32) -> Option<(WindowId, Option<Area>)> {
    let all = strips_of(process);
    let seen = all.iter().find(|(_, area)| area.is_some());
    seen.or(all.first()).copied()
}

/// Every tab strip of one process, the frontmost first.
#[must_use]
pub fn strips_of(process: u32) -> Vec<(WindowId, Option<Area>)> {
    let mut found = Vec::new();
    let mut last = None;
    // SAFETY: a plain window number and fixed text. The search ends with an error.
    while let Ok(window) = unsafe { FindWindowExW(None, last, crate::strip::CLASS, None) } {
        last = Some(window);
        let mut owner = 0;
        // SAFETY: `owner` is a live out-pointer.
        unsafe { GetWindowThreadProcessId(window, Some(&raw mut owner)) };
        if owner != process {
            continue;
        }
        let id = WindowId(window.0 as isize);
        // SAFETY: takes a plain window number.
        let visible = unsafe { IsWindowVisible(window) }.as_bool();
        let area = match crate::titlebar::state(id) {
            Some(State::Normal(area)) if visible => Some(area),
            _ => None,
        };
        found.push((id, area));
    }
    found
}

/// The windows from the front down to `until`, described without naming other programs.
#[must_use]
pub fn order(strip: WindowId, folders: &[WindowId], until: WindowId) -> Vec<String> {
    let mut found = Vec::new();
    // SAFETY: takes nothing.
    let front = unsafe { GetForegroundWindow() };
    // SAFETY: takes nothing. A missing window ends the walk.
    let mut next = unsafe { GetTopWindow(None) }.ok();
    while let Some(window) = next {
        let id = WindowId(window.0 as isize);
        // SAFETY: takes a plain window number.
        if unsafe { IsWindowVisible(window) }.as_bool() {
            let name = if id == strip {
                "strip".into()
            } else if let Some(n) = folders.iter().position(|f| *f == id) {
                format!("folder {n}")
            } else {
                "other".into()
            };
            let top = crate::strip::is_topmost(window);
            found.push(format!("{name} topmost={top} focus={}", window == front));
        }
        if id == until || found.len() > 60 {
            break;
        }
        // SAFETY: takes a plain window number. The last window returns an error.
        next = unsafe { GetWindow(window, GW_HWNDNEXT) }.ok();
    }
    found
}

/// The process that owns the desktop and the taskbar. `None` while Explorer restarts.
#[must_use]
pub fn shell_process() -> Option<u32> {
    // SAFETY: takes nothing.
    let shell = unsafe { GetShellWindow() };
    let mut process = 0;
    // SAFETY: `process` is a live out-pointer. A missing window leaves it 0.
    unsafe { GetWindowThreadProcessId(shell, Some(&raw mut process)) };
    (process != 0).then_some(process)
}

/// Whether Explorer shows a window for a running copy, move or delete, also a minimized one. It
/// keeps a hidden one after the last has finished, which doesn't count.
#[must_use]
pub fn files_are_being_moved() -> bool {
    let mut last = None;
    // SAFETY: a plain window number and fixed text. The search ends with an error.
    while let Ok(window) = unsafe { FindWindowExW(None, last, w!("OperationStatusWindow"), None) } {
        // SAFETY: takes a plain window number.
        if unsafe { IsWindowVisible(window) }.as_bool() {
            return true;
        }
        last = Some(window);
    }
    false
}

/// Tells one strip that there is a new taskbar, as Windows does after Explorer restarts.
///
/// # Errors
/// If the strip is gone.
pub fn announce_taskbar(process: u32) -> Result<()> {
    let (strip, _) = strip_of(process).ok_or(E_INVALIDARG)?;
    let message = crate::strip::taskbar_message();
    // SAFETY: the message carries nothing.
    unsafe { PostMessageW(Some(handle(strip)), message, WPARAM(0), LPARAM(0)) }
}

/// How many tabs a strip shows. `None` if it doesn't answer.
#[must_use]
pub fn tabs_in(strip: WindowId) -> Option<usize> {
    ask_strip(strip, 0)
}

fn ask_strip(strip: WindowId, what: usize) -> Option<usize> {
    let mut count = 0;
    // SAFETY: the message carries nothing, and `count` is a live out-pointer.
    let answered = unsafe {
        SendMessageTimeoutW(
            handle(strip),
            crate::strip::COUNT_TABS,
            WPARAM(what),
            LPARAM(0),
            SMTO_ABORTIFHUNG,
            200,
            Some(&raw mut count),
        )
    };
    (answered.0 != 0).then_some(count)
}

/// Which windows a strip shows, from left to right.
#[must_use]
pub fn tab_order(strip: WindowId) -> Vec<WindowId> {
    let count = tabs_in(strip).unwrap_or(0);
    let order = (1..=count).filter_map(|tab| ask_strip(strip, tab));
    order.map(|tab| WindowId(tab.cast_signed())).collect()
}

/// Whether a tab shows an emoji instead of its name. The first tab is 0.
#[must_use]
pub fn shows_emoji(strip: WindowId, tab: usize) -> bool {
    ask_strip(strip, crate::strip::ABOUT_EMOJI + tab + 1) == Some(1)
}

/// The open box for an emoji of one process.
#[must_use]
pub fn emoji_box(process: u32) -> Option<WindowId> {
    let mut last = None;
    // SAFETY: a plain window number and fixed text. The search ends with an error.
    while let Ok(window) = unsafe { FindWindowExW(None, last, crate::emoji_box::CLASS, None) } {
        last = Some(window);
        let mut owner = 0;
        // SAFETY: `owner` is a live out-pointer.
        unsafe { GetWindowThreadProcessId(window, Some(&raw mut owner)) };
        if owner == process {
            return Some(WindowId(window.0 as isize));
        }
    }
    None
}

/// Puts text into that box only, never into whatever has the focus, and presses a key there.
///
/// # Errors
/// If the box is gone.
pub fn answer_emoji_box(open: WindowId, text: Option<&str>, key: u16) -> Result<()> {
    // SAFETY: a plain window number and fixed text.
    let field = unsafe { FindWindowExW(Some(handle(open)), None, w!("EDIT"), None) }?;
    if let Some(text) = text {
        let text = HSTRING::from(text);
        let pointer = LPARAM(text.as_ptr() as isize);
        // SAFETY: the text outlives the call, and Windows copies it to the other program.
        unsafe {
            SendMessageTimeoutW(
                field,
                WM_SETTEXT,
                WPARAM(0),
                pointer,
                SMTO_ABORTIFHUNG,
                1000,
                None,
            )
        };
    }
    // SAFETY: the message carries only a key.
    unsafe { PostMessageW(Some(field), WM_KEYDOWN, WPARAM(key.into()), LPARAM(0)) }
}

/// The box for an emoji, drawn without a window: its width, and its pixels.
///
/// # Errors
/// If Windows has no memory for the picture.
pub fn emoji_box_picture(
    dpi: i32,
    palette: crate::theme::Palette,
    refused: bool,
) -> Result<(i32, Vec<u32>)> {
    crate::emoji_box::picture(dpi, palette, refused)
}

/// The strip's pixels as 0xRRGGBB, drawn without a window.
///
/// # Errors
/// If Windows has no memory for the picture.
pub fn strip_picture(scene: &crate::look::Scene) -> Result<Vec<u32>> {
    crate::strip::render(scene).map(|picture| picture.pixels())
}

/// The label with a tab's whole name, drawn without a window: its width, and its pixels.
///
/// # Errors
/// If Windows has no memory for the picture.
pub fn label_picture(
    name: &str,
    dpi: i32,
    palette: crate::theme::Palette,
) -> Result<(i32, Vec<u32>)> {
    crate::ghost::picture(name, dpi, palette)
}

/// How a test ends a drag.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum End {
    Drop,
    /// The button stays down, so the test can look, press Esc or let go later.
    Hold,
}

/// Drags what is at `from` in a strip to a point of the screen, without moving the mouse pointer. Call
/// right after `Shortcut::press`, as for a click.
///
/// # Errors
/// If the strip is gone.
pub fn drag(process: u32, strip: WindowId, from: u16, to: (i32, i32), end: End) -> Result<()> {
    let Some(State::Normal(at)) = crate::titlebar::state(strip) else {
        return Err(E_INVALIDARG.into());
    };
    // SAFETY: takes a plain process number.
    let _ = unsafe { AllowSetForegroundWindow(process) };
    let held = WPARAM(crate::strip::LEFT_HELD);
    let half = |n: i32| u32::from(i16::try_from(n).unwrap_or(0).cast_unsigned());
    let send = |message, x: i32, y: i32| {
        let point = LPARAM((half(y) << 16 | half(x)).cast_signed() as isize);
        // SAFETY: these messages carry only a point.
        unsafe { PostMessageW(Some(handle(strip)), message, held, point) }
    };
    let (from, to) = (i32::from(from), (to.0 - at.left, to.1 - at.top));
    send(WM_LBUTTONDOWN, from, 10)?;
    for step in 1..=8 {
        std::thread::sleep(Duration::from_millis(15));
        let part = |a: i32, b: i32| a + (b - a) * step / 8;
        send(WM_MOUSEMOVE, part(from, to.0), part(10, to.1))?;
    }
    if end == End::Drop {
        send(WM_LBUTTONUP, to.0, to.1)?;
    }
    Ok(())
}

/// Lets go of the button at a point of the screen.
///
/// # Errors
/// If the strip is gone.
pub fn let_go(strip: WindowId) -> Result<()> {
    // SAFETY: the message carries only a point.
    unsafe { PostMessageW(Some(handle(strip)), WM_LBUTTONUP, WPARAM(0), LPARAM(0)) }
}

/// Presses Esc, but only while a drag has claimed it, so the owner's programs never receive it.
/// Returns whether it was pressed.
#[must_use]
pub fn press_claimed_escape() -> bool {
    let claimed = is_escape_claimed();
    if claimed {
        send(&[VK_ESCAPE]);
    }
    claimed
}

/// Whether some program has claimed Esc.
#[must_use]
pub fn is_escape_claimed() -> bool {
    // SAFETY: belongs to this thread, and is given back at once.
    let free = unsafe { RegisterHotKey(None, 3, MOD_NOREPEAT, u32::from(VK_ESCAPE.0)) }.is_ok();
    if free {
        // SAFETY: removes the shortcut registered above.
        let _ = unsafe { UnregisterHotKey(None, 3) };
    }
    !free
}

/// A mouse button, pressed and let go in one spot.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Button {
    Left,
    Middle,
    Right,
}

/// Clicks a strip without moving the mouse pointer. Call right after `Shortcut::press`, whose
/// right to move the focus is passed on, as with a real click.
///
/// # Errors
/// If the strip is gone.
pub fn click_strip(process: u32, strip: WindowId, x: u16, button: Button) -> Result<()> {
    // SAFETY: takes a plain process number.
    let _ = unsafe { AllowSetForegroundWindow(process) };
    let messages: &[u32] = match button {
        Button::Left => &[WM_LBUTTONDOWN, WM_LBUTTONUP],
        Button::Middle => &[WM_MBUTTONDOWN, WM_MBUTTONUP],
        Button::Right => &[WM_RBUTTONUP],
    };
    let point = LPARAM(isize::try_from((10 << 16) | u32::from(x)).unwrap_or(0));
    for message in messages {
        // SAFETY: these messages carry only a point.
        unsafe { PostMessageW(Some(handle(strip)), *message, WPARAM(0), point) }?;
    }
    Ok(())
}

/// Does what a click on a title bar button does, without the mouse: the announcement that the window
/// holds on to the mouse, and then the button's command. Never posts the press itself, because the window
/// then waits for the real mouse and is stuck. `strip` is told that the pointer is on the button.
///
/// # Errors
/// If the window is gone.
pub fn click_title_button(strip: WindowId, window: WindowId, button: TitleButton) -> Result<()> {
    let buttons = crate::titlebar::buttons(window).ok_or_else(Error::from_thread)?;
    let each = buttons.width / 3;
    let (from_right, command) = match button {
        TitleButton::Close | TitleButton::CloseInCorner => (0, SC_CLOSE),
        TitleButton::Maximize => (1, SC_MAXIMIZE),
        TitleButton::Restore => (1, SC_RESTORE),
    };
    let x = buttons.left + buttons.width - each * from_right - each / 2;
    let y = buttons.top + buttons.height / 2;
    let room = crate::titlebar::room_at(x, y).filter(|_| button == TitleButton::CloseInCorner);
    let (x, y) = room.map_or((x, y), |r| (r.left + r.width - 1, r.top));
    let point = LPARAM(isize::try_from((y << 16) | (x & 0xFFFF)).unwrap_or(0));
    point_at(strip, point);
    for event in [EVENT_SYSTEM_CAPTURESTART, EVENT_SYSTEM_CAPTUREEND] {
        // SAFETY: only announces something about a plain window number.
        unsafe { NotifyWinEvent(event, handle(window), OBJID_WINDOW.0, 0) };
    }
    let command = WPARAM(usize::try_from(command).unwrap_or(0));
    // SAFETY: the message carries only a command and a point.
    unsafe { PostMessageW(Some(handle(window)), WM_SYSCOMMAND, command, point) }
}

/// Does what choosing a window in Alt+Tab does, also if it is minimized.
pub fn alt_tab_to(window: WindowId) {
    // SAFETY: takes a plain window number.
    unsafe { windows::Win32::UI::WindowsAndMessaging::SwitchToThisWindow(handle(window), true) };
}

/// Tells a strip where the mouse pointer is supposed to be.
fn point_at(strip: WindowId, point: LPARAM) {
    // SAFETY: the message carries only a point.
    unsafe {
        SendMessageTimeoutW(
            handle(strip),
            crate::strip::COUNT_TABS,
            WPARAM(crate::strip::PRETEND_POINTER),
            point,
            SMTO_ABORTIFHUNG,
            1000,
            None,
        )
    };
}

/// What a strip hears if the user presses a window's own ×, moves off it and lets go, which does nothing.
///
/// # Errors
/// If the window is gone.
pub fn cancel_cross(strip: WindowId, window: WindowId) -> Result<()> {
    let buttons = crate::titlebar::buttons(window).ok_or_else(Error::from_thread)?;
    let x = buttons.left + buttons.width - buttons.width / 6;
    let y = buttons.top + buttons.height / 2;
    for (y, event) in [
        (y, EVENT_SYSTEM_CAPTURESTART),
        (y + 200, EVENT_SYSTEM_CAPTUREEND),
    ] {
        point_at(
            strip,
            LPARAM(isize::try_from((y << 16) | (x & 0xFFFF)).unwrap_or(0)),
        );
        // SAFETY: only announces something about a plain window number.
        unsafe { NotifyWinEvent(event, handle(window), OBJID_WINDOW.0, 0) };
        // The strip looks at the pointer when it hears about this.
        std::thread::sleep(Duration::from_millis(100));
    }
    Ok(())
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TitleButton {
    Close,
    /// With the pointer in the display's upper right corner, for a maximized window.
    CloseInCorner,
    Maximize,
    Restore,
}

/// Whether a process shows a right-click menu.
#[must_use]
pub fn has_menu(process: u32) -> bool {
    let mut last = None;
    // SAFETY: a plain window number and fixed text. The search ends with an error.
    while let Ok(window) = unsafe { FindWindowExW(None, last, w!("#32768"), None) } {
        let mut owner = 0;
        // SAFETY: `owner` is a live out-pointer.
        unsafe { GetWindowThreadProcessId(window, Some(&raw mut owner)) };
        // SAFETY: takes a plain window number.
        if owner == process && unsafe { IsWindowVisible(window) }.as_bool() {
            return true;
        }
        last = Some(window);
    }
    false
}

/// Types a letter, or Escape, into a strip's open menu only, never into whatever has the focus.
///
/// # Errors
/// If the strip is gone.
pub fn type_in_menu(strip: WindowId, letter: char) -> Result<()> {
    // Escape is a key without a letter, and has the same number as both.
    let message = if letter == '\u{1b}' {
        WM_KEYDOWN
    } else {
        WM_CHAR
    };
    let letter = WPARAM(usize::try_from(u32::from(letter)).unwrap_or(0));
    // SAFETY: the message carries only a letter.
    unsafe { PostMessageW(Some(handle(strip)), message, letter, LPARAM(0)) }
}

/// Shows another folder in the same window.
///
/// # Errors
/// If the window is gone or refuses.
pub fn navigate(com: &Com, id: WindowId, folder: &str) -> Result<()> {
    let browser = browsers(com)?
        .into_iter()
        .find(|browser| read(browser).is_ok_and(|window| window.id == id))
        .ok_or(E_INVALIDARG)?;
    let browser: IWebBrowser2 = browser.cast()?;
    let target = VARIANT::from(BSTR::from(folder));
    // Explorer is another program, so "no value" must be an empty value, not a missing pointer.
    let empty = VARIANT::default();
    let none = Some(&raw const empty);
    // SAFETY: `target` and `empty` outlive the call.
    unsafe { browser.Navigate2(&raw const target, none, none, none, none) }
}

/// The colours on the screen right now in one rectangle. Kept in memory only.
///
/// # Errors
/// If the screen can't be read, for example while it is locked.
#[allow(
    clippy::multiple_unsafe_ops_per_block,
    reason = "one drawing sequence with one shared safety argument"
)]
pub fn screen_colours(x: i32, y: i32, width: i32, height: i32) -> Result<Vec<u32>> {
    let count = usize::try_from(width.max(0) * height.max(0)).unwrap_or(0);
    let mut colours = vec![0u32; count];
    let mut info = BITMAPINFO {
        bmiHeader: BITMAPINFOHEADER {
            biSize: u32::try_from(size_of::<BITMAPINFOHEADER>()).unwrap_or(0),
            biWidth: width,
            biHeight: -height,
            biPlanes: 1,
            biBitCount: 32,
            biCompression: BI_RGB.0,
            ..Default::default()
        },
        ..Default::default()
    };
    // SAFETY: every handle made here is released once, after its last use. `colours` holds
    // width * height 32-bit pixels, which is what `info` describes.
    let lines = unsafe {
        let screen = GetDC(None);
        let memory = CreateCompatibleDC(Some(screen));
        let bitmap = CreateCompatibleBitmap(screen, width, height);
        let previous = SelectObject(memory, bitmap.into());
        let copied = BitBlt(memory, 0, 0, width, height, Some(screen), x, y, SRCCOPY);
        SelectObject(memory, previous);
        let lines = GetDIBits(
            memory,
            bitmap,
            0,
            height.unsigned_abs(),
            Some(colours.as_mut_ptr().cast()),
            &raw mut info,
            DIB_RGB_COLORS,
        );
        let _ = DeleteObject(bitmap.into());
        let _ = DeleteDC(memory);
        ReleaseDC(None, screen);
        copied.map(|()| lines)?
    };
    if lines == height {
        Ok(colours)
    } else {
        Err(E_FAIL.into())
    }
}

/// How many Explorer windows the main taskbar shows, read the way a screen reader does.
///
/// # Errors
/// If the taskbar can't be read.
#[allow(
    clippy::multiple_unsafe_ops_per_block,
    reason = "a chain of COM calls has one shared safety argument"
)]
pub fn explorer_windows_on_taskbar(_com: &Com) -> Result<usize> {
    let mut bar = None;
    for class in [
        w!("Shell_TrayWnd"),
        w!("ReBarWindow32"),
        w!("MSTaskSwWClass"),
        w!("MSTaskListWClass"),
    ] {
        // SAFETY: plain window numbers and fixed text.
        bar = Some(unsafe { FindWindowExW(bar, None, class, None) }?);
    }
    let bar = bar.ok_or(E_FAIL)?;
    // SAFETY: `Com` proves COM is ready on this thread. All interfaces release themselves.
    unsafe {
        let reader: IUIAutomation = CoCreateInstance(&CUIAutomation, None, CLSCTX_ALL)?;
        let buttons = reader
            .ElementFromHandle(bar)?
            .FindAll(TreeScope_Children, &reader.CreateTrueCondition()?)?;
        let mut count = 0;
        for index in 0..buttons.Length()? {
            let button = buttons.GetElement(index)?;
            if String::from_utf16_lossy(&button.CurrentAutomationId()?)
                == "Microsoft.Windows.Explorer"
            {
                count += running_windows(&String::from_utf16_lossy(&button.CurrentName()?));
            }
        }
        Ok(count)
    }
}

/// Reads "… - 2 running windows". A pinned button without windows says nothing about them.
fn running_windows(name: &str) -> usize {
    name.rsplit(" - ")
        .next()
        .filter(|end| end.contains("running window"))
        .and_then(|end| end.split(' ').next()?.parse().ok())
        .unwrap_or(0)
}

/// What Explorer says that each point of a line across the window is, as (from here on, answer).
/// `y` counts from the window's top.
#[must_use]
pub fn answers_along(window: WindowId, y: i32) -> Vec<(i32, isize)> {
    let Some(crate::titlebar::State::Normal(at) | crate::titlebar::State::Maximized(at)) =
        crate::titlebar::state(window)
    else {
        return vec![];
    };
    let mut found: Vec<(i32, isize)> = vec![];
    for x in (0..at.width).step_by(3) {
        let point = ((at.top + y) << 16) | ((at.left + x) & 0xFFFF);
        let mut answer = 0;
        // SAFETY: the message carries only a point, and `answer` is a live out-pointer.
        unsafe {
            SendMessageTimeoutW(
                handle(window),
                WM_NCHITTEST,
                WPARAM(0),
                LPARAM(point as isize),
                SMTO_ABORTIFHUNG,
                200,
                Some(&raw mut answer),
            )
        };
        let answer = answer.cast_signed();
        if found.last().is_none_or(|(_, last)| *last != answer) {
            found.push((x, answer));
        }
    }
    found
}

#[cfg(test)]
mod tests {
    use super::running_windows;

    #[test]
    fn taskbar_names_are_counted() {
        assert_eq!(running_windows("File Explorer - 3 running windows"), 3);
        assert_eq!(running_windows("My - folder - 1 running window"), 1);
        assert_eq!(running_windows("File Explorer pinned"), 0);
    }
}
