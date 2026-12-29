//! Opens a new Explorer window for the **+** button, and for a tab that is reopened.

use crate::com::Com;
use std::ffi::OsStr;
use std::io;
use std::path::Path;
use std::sync::mpsc::Sender;
use tabnest_core::explorer::Location;
use windows::Win32::System::Com::CoTaskMemFree;
use windows::Win32::System::Registry::{HKEY_CURRENT_USER, RRF_RT_REG_DWORD, RegGetValueW};
use windows::Win32::System::SystemServices::{SFGAO_FOLDER, SFGAO_STREAM};
use windows::Win32::UI::Shell::{
    SEE_MASK_FLAG_NO_UI, SEE_MASK_NOASYNC, SHELLEXECUTEINFOW, SHParseDisplayName, ShellExecuteExW,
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
    std::thread::spawn(move || Com::start().is_ok_and(|com| show(&com, &folder)));
    Ok(())
}

/// Opens the place where a closed tab was. If it is gone, or can't be opened, `failed` hears that.
///
/// A place on a network can take long to answer, so all of this happens on a thread of its own.
pub fn reopen(place: Location, failed: Sender<()>) {
    std::thread::spawn(move || {
        let name = &place.parsing_name;
        let opened = Com::start().is_ok_and(|com| {
            place.can_reopen()
                && (Path::new(name).is_dir() || is_place(&com, name))
                && show(&com, &HSTRING::from(as_command(name)))
        });
        if !opened {
            let _ = failed.send(());
        }
    });
}

/// Windows opens places like This PC only with `shell:` in front of their full name, and doesn't even know
/// Quick access without it.
fn as_command(name: &str) -> String {
    if name.starts_with("::") {
        format!("shell:{name}")
    } else {
        name.to_owned()
    }
}

/// Whether Windows knows a place by this name that has things in it and isn't a file, like This PC.
fn is_place(_com: &Com, name: &str) -> bool {
    let mut items = std::ptr::null_mut();
    let wanted = SFGAO_FOLDER.0 | SFGAO_STREAM.0;
    let mut kind = 0;
    let name = HSTRING::from(as_command(name));
    // SAFETY: `items` and `kind` are live out-pointers, and `name` outlives the call.
    let known =
        unsafe { SHParseDisplayName(&name, None, &raw mut items, wanted, Some(&raw mut kind)) };
    // SAFETY: the list is ours and freed once. Freeing null does nothing.
    unsafe { CoTaskMemFree(Some(items.cast())) };
    known.is_ok() && kind & wanted == SFGAO_FOLDER.0
}

/// Shows a folder in a new window. The caller has made sure that it is one.
fn show(_com: &Com, folder: &HSTRING) -> bool {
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
    unsafe { ShellExecuteExW(&raw mut request) }.is_ok()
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
    fn places_and_programs_are_told_apart() {
        let com = Com::start().unwrap();
        let program = std::env::current_exe().unwrap();
        for place in [QUICK_ACCESS, THIS_PC] {
            let full_name = place.trim_start_matches("shell:");
            assert!(is_place(&com, full_name), "{place}");
        }
        assert!(!is_place(&com, &program.to_string_lossy()));
        assert!(!is_place(&com, "::{00000000-0000-0000-0000-000000000001}"));
    }

    #[test]
    fn a_closed_tab_that_cannot_come_back_says_so() {
        let program = std::env::current_exe().unwrap();
        let gone = program.with_file_name("no such folder");
        for name in [
            program.to_string_lossy().into_owned(),
            gone.to_string_lossy().into_owned(),
            "shell:Startup".into(),
            "::{00000000-0000-0000-0000-000000000001}".into(),
        ] {
            let (failed, heard) = std::sync::mpsc::channel();
            let place = Location {
                parsing_name: name.clone(),
                display_name: String::new(),
            };
            reopen(place, failed);
            let limit = std::time::Duration::from_secs(10);
            assert_eq!(heard.recv_timeout(limit), Ok(()), "{name}");
        }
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
