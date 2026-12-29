//! Opens a new Explorer window for the **+** button.

use crate::com::Com;
use std::ffi::OsStr;
use std::io;
use std::path::Path;
use windows::Win32::System::Registry::{HKEY_CURRENT_USER, RRF_RT_REG_DWORD, RegGetValueW};
use windows::Win32::UI::Shell::{
    SEE_MASK_FLAG_NO_UI, SEE_MASK_NOASYNC, SHELLEXECUTEINFOW, ShellExecuteExW,
};
use windows::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;
use windows::core::{HSTRING, PCWSTR, w};

const QUICK_ACCESS: &str = "shell:::{679F85CB-0220-4080-B29B-5540CC05AAB6}";
const THIS_PC: &str = "shell:::{20D04FE0-3AEA-1069-A2D8-08002B30309D}";
const DOWNLOADS: &str = "shell:Downloads";

/// Opens the folder that Explorer itself opens by default.
///
/// # Errors
/// If Explorer can't be started.
pub fn open_default_folder() -> io::Result<()> {
    open_folder(OsStr::new(default_folder(launch_setting())))
}

/// Asks Windows to open a folder in a new window of the Explorer that is already running. Starting
/// `explorer.exe` ourselves took almost twice as long (780 ms against 440), and if none is running, that
/// one could become the desktop.
///
/// Explorer might be stuck, so this asks from a thread of its own and doesn't wait.
///
/// # Errors
/// If it isn't a folder. Anything else would be run or opened by its own program.
pub fn open_folder(folder: &OsStr) -> io::Result<()> {
    let known = [QUICK_ACCESS, THIS_PC, DOWNLOADS]
        .iter()
        .any(|k| folder == *k);
    if !known && !Path::new(folder).is_dir() {
        return Err(io::ErrorKind::NotADirectory.into());
    }
    let folder = HSTRING::from(folder);
    std::thread::spawn(move || {
        let Ok(_com) = Com::start() else { return };
        let mut request = SHELLEXECUTEINFOW {
            cbSize: u32::try_from(size_of::<SHELLEXECUTEINFOW>()).unwrap_or(0),
            // Finish before this thread ends, and never show an error window.
            fMask: SEE_MASK_NOASYNC | SEE_MASK_FLAG_NO_UI,
            // "open" would show a window again that already has this folder, at its normal size.
            lpVerb: w!("opennewwindow"),
            lpFile: PCWSTR(folder.as_ptr()),
            nShow: SW_SHOWNORMAL.0,
            ..Default::default()
        };
        // SAFETY: `request` states its own size, and the text it points to outlives the call.
        let _ = unsafe { ShellExecuteExW(&raw mut request) };
    });
    Ok(())
}

/// "Open File Explorer to", from Explorer's Folder Options. Only read, never changed.
fn launch_setting() -> Option<u32> {
    let mut value = 0u32;
    let mut size = u32::try_from(size_of::<u32>()).ok()?;
    // SAFETY: both pointers are to live values, and `size` is the size of `value`.
    let found = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            w!(r"Software\Microsoft\Windows\CurrentVersion\Explorer\Advanced"),
            w!("LaunchTo"),
            RRF_RT_REG_DWORD,
            None,
            Some((&raw mut value).cast()),
            Some(&raw mut size),
        )
    };
    found.is_ok().then_some(value)
}

fn default_folder(setting: Option<u32>) -> &'static str {
    match setting {
        Some(1) => THIS_PC,
        Some(3) => DOWNLOADS,
        _ => QUICK_ACCESS,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn explorers_own_setting_decides() {
        assert_eq!(default_folder(None), QUICK_ACCESS);
        assert_eq!(default_folder(Some(1)), THIS_PC);
        assert_eq!(default_folder(Some(2)), QUICK_ACCESS);
        assert_eq!(default_folder(Some(3)), DOWNLOADS);
    }

    #[test]
    fn only_folders_are_opened() {
        let program = std::env::current_exe().unwrap();
        for wrong in [
            OsStr::new(""),
            OsStr::new("shell:Startup"),
            program.as_os_str(),
        ] {
            assert!(open_folder(wrong).is_err(), "{}", wrong.display());
        }
    }
}
