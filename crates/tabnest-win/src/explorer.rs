//! Finds Explorer's windows and reads which folder each one shows. Changes nothing.
#![allow(
    clippy::multiple_unsafe_ops_per_block,
    reason = "a chain of COM calls has one shared safety argument"
)]

use crate::com::Com;
use std::sync::mpsc::{self, Receiver, Sender};
use std::time::{Duration, Instant};
use tabnest_core::explorer::{Location, WindowId};
use windows::Win32::Foundation::HWND;
use windows::Win32::System::Com::{
    CLSCTX_ALL, CoCreateInstance, CoTaskMemFree, IDispatch, IServiceProvider,
};
use windows::Win32::System::Variant::VARIANT;
use windows::Win32::UI::Shell::Common::ITEMIDLIST;
use windows::Win32::UI::Shell::{
    IFolderView, IPersistFolder2, IShellBrowser, IShellWindows, SHGetNameFromIDList,
    SID_STopLevelBrowser, SIGDN, SIGDN_DESKTOPABSOLUTEPARSING, SIGDN_NORMALDISPLAY, ShellWindows,
};
use windows::Win32::UI::WindowsAndMessaging::{GA_ROOT, GetAncestor, GetClassNameW};
use windows::core::{Interface, Result};

/// The window class of File Explorer (and of Control Panel, which shares it).
const EXPLORER_CLASS: &str = "CabinetWClass";

/// An open folder window.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ExplorerWindow {
    pub id: WindowId,
    pub location: Location,
}

pub(crate) fn handle(id: WindowId) -> HWND {
    HWND(id.0 as *mut _)
}

/// Whether a window is one of Explorer's. False for a window that no longer exists.
#[must_use]
pub fn is_explorer(id: WindowId) -> bool {
    let mut buffer = [0u16; 64];
    // SAFETY: the buffer is live and its length is passed with it. A stale handle returns 0.
    let length = unsafe { GetClassNameW(handle(id), &mut buffer) };
    let name = usize::try_from(length).ok().and_then(|n| buffer.get(..n));
    name.is_some_and(|n| String::from_utf16_lossy(n) == EXPLORER_CLASS)
}

/// Every open folder window. Control Panel and windows that close meanwhile are left out.
///
/// This waits for Explorer to answer, so don't call it from a thread that must stay responsive.
///
/// # Errors
/// If Windows has no list of open windows, for example while Explorer restarts.
pub fn open_windows(com: &Com) -> Result<Vec<ExplorerWindow>> {
    Ok(browsers(com)?
        .iter()
        .filter_map(|browser| read(browser).ok())
        .filter(|window| is_explorer(window.id) && window.location.is_folder())
        .collect())
}

/// Finds out which folder a window that just opened shows, and sends its number with the answer.
///
/// Explorer needs a moment before it can answer, and might be stuck, so this asks from a thread of
/// its own. The answer is `None` if it isn't a folder, or didn't say within `limit`.
pub fn ask_for_folder(
    window: WindowId,
    limit: Duration,
    answer: Sender<(WindowId, Option<Location>)>,
) {
    std::thread::spawn(move || {
        let Ok(com) = Com::start() else { return };
        let start = Instant::now();
        while start.elapsed() < limit {
            // Newest last, so the new window is found first.
            let found = browsers(&com).ok().and_then(|all| {
                let mut read = all.iter().rev().filter_map(|b| read(b).ok());
                read.find(|w| w.id == window)
            });
            if let Some(found) = found {
                let folder = Some(found.location).filter(Location::is_folder);
                let _ = answer.send((window, folder));
                return;
            }
            std::thread::sleep(Duration::from_millis(5));
        }
        let _ = answer.send((window, None));
    });
}

/// Keeps asking which places the open windows show, whenever that may have changed. It asks from a thread
/// of its own, because Explorer might be stuck.
pub struct Places {
    ask: Sender<()>,
    found: Receiver<(WindowId, Location)>,
}

impl Places {
    #[must_use]
    pub fn watch() -> Self {
        let (ask, asked) = mpsc::channel();
        let (answer, found) = mpsc::channel();
        std::thread::spawn(move || {
            let Ok(com) = Com::start() else { return };
            // Ends when `Places` is dropped.
            while asked.recv().is_ok() {
                // One look answers everything asked so far.
                while asked.try_recv().is_ok() {}
                for browser in browsers(&com).unwrap_or_default() {
                    if let Ok(window) = read(&browser) {
                        let _ = answer.send((window.id, window.location));
                    }
                }
            }
        });
        Self { ask, found }
    }

    /// Asks again. `found` has the answer a moment later.
    pub fn refresh(&self) {
        // Fails only if COM couldn't start. Then nothing can be reopened, and all else works.
        let _ = self.ask.send(());
    }

    /// What was found since the last call, also for windows that aren't tabs.
    pub fn found(&self) -> impl Iterator<Item = (WindowId, Location)> {
        self.found.try_iter()
    }
}

/// The Shell's own list of open windows.
pub(crate) fn browsers(_com: &Com) -> Result<Vec<IDispatch>> {
    // SAFETY: `Com` proves COM is ready on this thread. Every argument is an owned value, and the
    // returned interfaces release themselves.
    unsafe {
        let list: IShellWindows = CoCreateInstance(&ShellWindows, None, CLSCTX_ALL)?;
        // An entry can vanish while we read, which only leaves that one out.
        Ok((0..list.Count()?)
            .filter_map(|index| list.Item(&VARIANT::from(index)).ok())
            .collect())
    }
}

pub(crate) fn read(browser: &IDispatch) -> Result<ExplorerWindow> {
    // SAFETY: these are calls on live interfaces from this thread. `GetCurFolder` hands us an
    // item list that is freed exactly once below, after its last use.
    unsafe {
        let shell: IShellBrowser = browser
            .cast::<IServiceProvider>()?
            .QueryService(&SID_STopLevelBrowser)?;
        // Explorer answers with the panel inside its window, so step up to the window itself.
        let id = WindowId(GetAncestor(shell.GetWindow()?, GA_ROOT).0 as isize);
        let view: IFolderView = shell.QueryActiveShellView()?.cast()?;
        let folder: IPersistFolder2 = view.GetFolder()?;
        let items = folder.GetCurFolder()?;
        let location = location_of(items);
        CoTaskMemFree(Some(items.cast()));
        Ok(ExplorerWindow {
            id,
            location: location?,
        })
    }
}

/// # Safety
/// `items` must point to a valid item list.
unsafe fn location_of(items: *const ITEMIDLIST) -> Result<Location> {
    let name = |kind: SIGDN| -> Result<String> {
        // SAFETY: the caller promises `items` is valid. The returned text is ours: it is
        // copied, then freed once.
        unsafe {
            let text = SHGetNameFromIDList(items, kind)?;
            let copy = String::from_utf16_lossy(text.as_wide());
            CoTaskMemFree(Some(text.0.cast()));
            Ok(copy)
        }
    };
    Ok(Location {
        parsing_name: name(SIGDN_DESKTOPABSOLUTEPARSING)?,
        display_name: name(SIGDN_NORMALDISPLAY)?,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use windows::Win32::UI::Shell::SHParseDisplayName;
    use windows::core::HSTRING;

    /// Asks Windows for a place's real name without opening a window.
    fn real_location(name: &str) -> Location {
        let mut items = std::ptr::null_mut();
        // SAFETY: `items` is a live out-pointer. On success it owns a valid list, freed once.
        unsafe {
            SHParseDisplayName(&HSTRING::from(name), None, &raw mut items, 0, None).unwrap();
            let location = location_of(items).unwrap();
            CoTaskMemFree(Some(items.cast()));
            location
        }
    }

    #[test]
    fn windows_own_names_are_sorted_correctly() {
        let _com = Com::start().unwrap();
        assert!(real_location("shell:MyComputerFolder").is_folder());
        assert!(real_location(r"C:\Windows").is_folder());
        assert!(!real_location("shell:ControlPanelFolder").is_folder());
    }

    #[test]
    fn a_window_that_does_not_exist_is_not_explorer() {
        assert!(!is_explorer(WindowId(0)));
    }
}
