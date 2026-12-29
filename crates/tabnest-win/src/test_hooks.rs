//! Lets the desktop tests act on windows they opened themselves. Never part of the program.

use crate::com::Com;
use crate::explorer::{browsers, handle, read};
use tabnest_core::explorer::WindowId;
use windows::Win32::Foundation::{E_INVALIDARG, LPARAM, WPARAM};
use windows::Win32::System::Variant::VARIANT;
use windows::Win32::UI::Shell::IWebBrowser2;
use windows::Win32::UI::WindowsAndMessaging::{
    PostMessageW, SWP_ASYNCWINDOWPOS, SWP_NOACTIVATE, SWP_NOZORDER, SetWindowPos, WM_CLOSE,
};
use windows::core::{BSTR, Interface, Result};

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
