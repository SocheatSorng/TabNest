//! The icon beside the clock, its menu, and the hidden window behind it. Another copy of `TabNest`
//! finds that window to say hello, or to ask this one to quit.

use crate::menu::pick;
use crate::strip::position;
use std::cell::RefCell;
use std::marker::PhantomData;
use std::time::Duration;
use tabnest_core::icon::pixels;
use windows::Win32::Foundation::{CloseHandle, HWND, LPARAM, LRESULT, WAIT_OBJECT_0, WPARAM};
use windows::Win32::Graphics::Gdi::{CreateBitmap, DeleteObject, HBITMAP};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Threading::{OpenProcess, PROCESS_SYNCHRONIZE, WaitForSingleObject};
use windows::Win32::UI::Shell::{
    NIF_ICON, NIF_INFO, NIF_MESSAGE, NIF_SHOWTIP, NIF_TIP, NIM_ADD, NIM_DELETE, NIM_MODIFY,
    NIM_SETVERSION, NIN_SELECT, NINF_KEY, NOTIFY_ICON_MESSAGE, NOTIFYICON_VERSION_4,
    NOTIFYICONDATAW, Shell_NotifyIconW,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateIconIndirect, CreateWindowExW, DefWindowProcW, DestroyIcon, DestroyWindow, EndMenu,
    FindWindowW, GetSystemMetrics, GetWindowThreadProcessId, HICON, ICONINFO, MB_ICONINFORMATION,
    MB_SETFOREGROUND, MessageBoxW, PostMessageW, RegisterClassW, SM_CXSMICON, WM_APP, WM_CLOSE,
    WM_CONTEXTMENU, WNDCLASSW, WS_EX_TOOLWINDOW, WS_POPUP,
};
use windows::core::{HSTRING, PCWSTR, Result, w};

pub(crate) const CLASS: PCWSTR = w!("TabNestTray");
/// Our number for the icon.
pub(crate) const ICON: u32 = 1;
/// The icon was clicked, or chosen with the keyboard.
pub(crate) const CLICKED: u32 = WM_APP + 1;
const HELLO: u32 = WM_APP + 2;
const QUIT: u32 = WM_APP + 3;

/// What happened to the icon or its window.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Ask {
    /// The menu should open at this point of the screen.
    Menu(i32, i32),
    /// The user started `TabNest` again.
    Hello,
    /// The uninstaller, or `tabnest quit`.
    Quit,
}

/// What the user chose in the menu.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Choice {
    OpenAsTabs,
    StartWithWindows,
    /// Or resume, if it is paused.
    Pause,
    Quit,
}

/// What the menu shows.
#[derive(Clone, Copy, Debug)]
pub struct State {
    pub open_as_tabs: bool,
    pub starts_with_windows: bool,
    pub paused: bool,
}

type Item = Option<(PCWSTR, bool, Choice)>;

fn items(state: State) -> [Item; 5] {
    let pause = if state.paused {
        w!("&Resume")
    } else {
        w!("&Pause")
    };
    [
        Some((
            w!("&Open folders as tabs"),
            state.open_as_tabs,
            Choice::OpenAsTabs,
        )),
        Some((
            w!("&Start with Windows"),
            state.starts_with_windows,
            Choice::StartWithWindows,
        )),
        None,
        Some((pause, false, Choice::Pause)),
        Some((w!("&Quit TabNest"), false, Choice::Quit)),
    ]
}

thread_local! {
    static ASKS: RefCell<Vec<Ask>> = const { RefCell::new(Vec::new()) };
}

/// Belongs to the thread that made it. One per thread.
pub struct Tray {
    window: HWND,
    /// What the icon shows now, or `None` if there is no icon.
    shown: Option<bool>,
    thread_bound: PhantomData<*const ()>,
}

impl Tray {
    /// Makes the hidden window. Other copies find it by `name`.
    ///
    /// # Errors
    /// If Windows can't create the window.
    pub fn create(name: &str) -> Result<Self> {
        // SAFETY: asks for this program's own handle.
        let program = unsafe { GetModuleHandleW(None) }?;
        let class = WNDCLASSW {
            lpfnWndProc: Some(on_message),
            hInstance: program.into(),
            lpszClassName: CLASS,
            ..Default::default()
        };
        // SAFETY: `class` is live, and its function lives as long as the program. Registering it a
        // second time fails harmlessly.
        unsafe { RegisterClassW(&raw const class) };
        // SAFETY: fixed text and a name that outlives the call. No extra data is passed.
        let window = unsafe {
            CreateWindowExW(
                WS_EX_TOOLWINDOW,
                CLASS,
                &HSTRING::from(name),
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
            shown: None,
            thread_bound: PhantomData,
        })
    }

    /// Makes the icon show whether `TabNest` is paused. Call this now and then: without a taskbar there
    /// is no icon yet, and it is tried again.
    pub fn show(&mut self, paused: bool) {
        if self.shown == Some(paused) {
            return;
        }
        let Ok(icon) = make_icon(paused) else { return };
        let mut data = self.data();
        data.uFlags = NIF_ICON | NIF_MESSAGE | NIF_TIP | NIF_SHOWTIP;
        data.uCallbackMessage = CLICKED;
        data.hIcon = icon;
        data.szTip = text(if paused {
            "TabNest (paused)"
        } else {
            "TabNest"
        });
        let done = if self.shown.is_some() {
            notify(NIM_MODIFY, &data)
        } else {
            // Windows can say no although it added the icon, when it is busy. Then the second try would
            // fail for ever, so an old one goes first.
            notify(NIM_DELETE, &data);
            data.Anonymous.uVersion = NOTIFYICON_VERSION_4;
            notify(NIM_ADD, &data) && notify(NIM_SETVERSION, &data)
        };
        // SAFETY: made above. Windows keeps a copy of its own.
        let _ = unsafe { DestroyIcon(icon) };
        self.shown = done.then_some(paused);
    }

    /// Explorer has restarted, and its new taskbar has no icon of ours yet.
    pub fn lost(&mut self) {
        self.shown = None;
    }

    /// Shows a short message at the icon.
    pub fn say(&self, message: &str) {
        let mut data = self.data();
        data.uFlags = NIF_INFO;
        data.szInfoTitle = text("TabNest");
        data.szInfo = text(message);
        notify(NIM_MODIFY, &data);
    }

    /// What happened since the last call.
    #[must_use]
    pub fn asks(&self) -> Vec<Ask> {
        ASKS.take()
    }

    /// Shows the menu and waits for a choice.
    #[must_use]
    pub fn menu(&self, state: State, x: i32, y: i32) -> Option<Choice> {
        let items = items(state);
        let shown = items.map(|item| item.map(|(text, ticked, _)| (text, ticked)));
        let chosen = pick(self.window, &shown, (x, y), |_| true);
        // One press of Enter can report twice, and would open the menu again.
        ASKS.with_borrow_mut(|asks| asks.retain(|ask| !matches!(ask, Ask::Menu(..))));
        items
            .get(chosen?)
            .copied()
            .flatten()
            .map(|(_, _, choice)| choice)
    }

    fn data(&self) -> NOTIFYICONDATAW {
        NOTIFYICONDATAW {
            cbSize: u32::try_from(size_of::<NOTIFYICONDATAW>()).unwrap_or(0),
            hWnd: self.window,
            uID: ICON,
            ..Default::default()
        }
    }
}

impl Drop for Tray {
    fn drop(&mut self) {
        notify(NIM_DELETE, &self.data());
        // SAFETY: our own window, destroyed once on the thread that made it.
        let _ = unsafe { DestroyWindow(self.window) };
        ASKS.take();
    }
}

fn notify(what: NOTIFY_ICON_MESSAGE, data: &NOTIFYICONDATAW) -> bool {
    // SAFETY: `data` is live and states its own size.
    unsafe { Shell_NotifyIconW(what, data) }.as_bool()
}

/// Text in a fixed space, cut off if it is too long, with a zero at the end.
fn text<const N: usize>(text: &str) -> [u16; N] {
    let mut space = [0; N];
    let room = N.saturating_sub(1);
    for (to, from) in space.iter_mut().zip(text.encode_utf16().take(room)) {
        *to = from;
    }
    space
}

extern "system" fn on_message(window: HWND, message: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    let ask = match message {
        CLICKED => {
            let event = u32::try_from(l.0 & 0xFFFF).unwrap_or(0);
            let opens = [WM_CONTEXTMENU, NIN_SELECT, NIN_SELECT | NINF_KEY].contains(&event);
            let (x, y) = position(LPARAM(w.0.cast_signed()));
            opens.then_some(Ask::Menu(x, y))
        }
        HELLO => Some(Ask::Hello),
        // Closing the window would leave the tabs running without an icon, so it means the same.
        QUIT | WM_CLOSE => {
            // An open menu would keep everything waiting.
            // SAFETY: takes nothing. Without a menu it fails harmlessly.
            let _ = unsafe { EndMenu() };
            Some(Ask::Quit)
        }
        // SAFETY: passes on exactly what Windows gave us.
        _ => return unsafe { DefWindowProcW(window, message, w, l) },
    };
    if let Some(ask) = ask {
        ASKS.with_borrow_mut(|asks| {
            if !asks.contains(&ask) {
                asks.push(ask);
            }
        });
    }
    LRESULT(0)
}

/// The icon at the size the taskbar uses.
fn make_icon(paused: bool) -> Result<HICON> {
    // SAFETY: takes a plain number.
    let size = unsafe { GetSystemMetrics(SM_CXSMICON) }.clamp(16, 256);
    let picture = pixels(size.unsigned_abs(), paused);
    // Rows of the mask are filled up to 16 bits. All zero, because the picture says what is see-through.
    let mask = vec![0u16; usize::try_from((size + 15) / 16 * size).unwrap_or(0)];
    // SAFETY: `picture` is live and holds size * size pixels of 32 bits.
    let colour = unsafe { CreateBitmap(size, size, 1, 32, Some(picture.as_ptr().cast())) };
    // SAFETY: `mask` is live and holds `size` rows of 1-bit pixels.
    let mask = unsafe { CreateBitmap(size, size, 1, 1, Some(mask.as_ptr().cast())) };
    let info = ICONINFO {
        fIcon: true.into(),
        hbmMask: mask,
        hbmColor: colour,
        ..Default::default()
    };
    // SAFETY: `info` is live, and the icon gets copies of both bitmaps.
    let icon = unsafe { CreateIconIndirect(&raw const info) };
    delete(colour);
    delete(mask);
    icon
}

fn delete(bitmap: HBITMAP) {
    // SAFETY: our own bitmap, not used again.
    let _ = unsafe { DeleteObject(bitmap.into()) };
}

/// A copy of `TabNest` that is already running.
pub struct Running(HWND);

/// Finds the copy with this name on this desktop.
#[must_use]
pub fn running(name: &str) -> Option<Running> {
    // SAFETY: fixed text and a name that outlives the call.
    unsafe { FindWindowW(CLASS, &HSTRING::from(name)) }
        .ok()
        .map(Running)
}

impl Running {
    /// Lets it show the user where it is.
    pub fn hello(&self) {
        let _ = self.post(HELLO);
    }

    /// Asks it to quit, and waits until it has put every window back and ended. Returns whether it did
    /// within `limit`.
    #[must_use]
    pub fn quit(&self, limit: Duration) -> bool {
        let mut process = 0;
        // SAFETY: `process` is a live out-pointer.
        unsafe { GetWindowThreadProcessId(self.0, Some(&raw mut process)) };
        // SAFETY: only asks for the right to wait for it, and passes plain values. Opened before asking,
        // so it can't be another process with the same number.
        let Ok(process) = (unsafe { OpenProcess(PROCESS_SYNCHRONIZE, false, process) }) else {
            return false;
        };
        let limit = u32::try_from(limit.as_millis()).unwrap_or(u32::MAX - 1);
        // SAFETY: a live handle that is allowed to wait.
        let ended = self.post(QUIT).is_ok()
            && unsafe { WaitForSingleObject(process, limit) } == WAIT_OBJECT_0;
        // SAFETY: opened above and closed once.
        let _ = unsafe { CloseHandle(process) };
        ended
    }

    fn post(&self, message: u32) -> Result<()> {
        // SAFETY: a plain window number and a message without content.
        unsafe { PostMessageW(Some(self.0), message, WPARAM(0), LPARAM(0)) }
    }
}

/// Shows a message in a window of its own, for when there is no icon, and waits until it is closed.
pub fn tell(message: &str) {
    // SAFETY: fixed text and text that outlives the call.
    unsafe {
        MessageBoxW(
            None,
            &HSTRING::from(message),
            w!("TabNest"),
            MB_ICONINFORMATION | MB_SETFOREGROUND,
        )
    };
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_menu_offers_resume_only_while_paused() {
        let state = |paused| State {
            open_as_tabs: true,
            starts_with_windows: false,
            paused,
        };
        let names = |paused| {
            items(state(paused)).map(|item| {
                // SAFETY: every text above is fixed and ends with a zero.
                item.map(|(text, ticked, _)| (unsafe { text.to_string() }.unwrap(), ticked))
            })
        };
        let has = |paused, name: &str| {
            let names = names(paused);
            names.iter().flatten().any(|(text, _)| text == name)
        };
        assert!(has(false, "&Pause") && !has(false, "&Resume"));
        assert!(has(true, "&Resume") && !has(true, "&Pause"));
        assert_eq!(
            names(false)[0],
            Some(("&Open folders as tabs".into(), true))
        );
        assert_eq!(names(false)[1], Some(("&Start with Windows".into(), false)));
    }

    #[test]
    fn long_text_is_cut_and_still_ends() {
        assert_eq!(text::<4>("abcdef"), [97, 98, 99, 0]);
        assert_eq!(text::<4>("a"), [97, 0, 0, 0]);
    }

    #[test]
    fn an_icon_can_be_made() {
        for paused in [false, true] {
            let icon = make_icon(paused).unwrap();
            // SAFETY: made above and destroyed once.
            unsafe { DestroyIcon(icon) }.unwrap();
        }
    }

    #[test]
    fn nobody_answers_to_an_unknown_name() {
        assert!(running("TabNest test that nobody runs").is_none());
    }

    #[test]
    fn a_hello_and_a_quit_arrive_once() {
        let name = format!("TabNest-test-{}", std::process::id());
        let tray = Tray::create(&name).unwrap();
        let other = running(&name).unwrap();
        other.hello();
        other.hello();
        other.post(QUIT).unwrap();
        let watcher = crate::events::Watcher::start().unwrap();
        let _ = watcher.wait(Duration::from_millis(50));
        assert_eq!(tray.asks(), [Ask::Hello, Ask::Quit]);

        other.post(WM_CLOSE).unwrap();
        let _ = watcher.wait(Duration::from_millis(50));
        assert_eq!(tray.asks(), [Ask::Quit], "closing means quitting");
        assert!(running(&name).is_some(), "the window is gone too early");
    }
}
