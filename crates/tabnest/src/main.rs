//! `TabNest`: Windows 11-style tabs for the Windows 10 File Explorer.
#![forbid(unsafe_code)]

use std::process::ExitCode;

#[cfg(windows)]
fn main() -> ExitCode {
    use std::path::Path;
    use tabnest::app::Ended;
    use tabnest::session;
    use tabnest_core::support::WindowsVersion;

    tabnest_win::titlebar::use_real_pixels();
    let args: Vec<_> = std::env::args_os().skip(1).collect();
    if let [first, folder] = args.as_slice()
        && first == session::GUARD
    {
        return match session::guard(Path::new(folder)) {
            Ok(()) => ExitCode::SUCCESS,
            Err(_) => ExitCode::FAILURE,
        };
    }
    println!("TabNest {}", env!("CARGO_PKG_VERSION"));
    if !tabnest_win::version::current().is_some_and(WindowsVersion::is_supported) {
        eprintln!(
            "TabNest needs Windows 10 22H2 (build {}).",
            tabnest_core::support::SUPPORTED_BUILD
        );
        return ExitCode::FAILURE;
    }
    match args.as_slice() {
        [] => {
            println!("This Windows version is supported.");
            println!("To group the open folder windows into tabs, run: tabnest try");
            ExitCode::SUCCESS
        }
        [only] if only == "try" => match try_tabs() {
            Ok(ended) => {
                println!(
                    "{}",
                    match ended {
                        Ended::Stopped => "Stopped. Your folders are normal windows again.",
                        Ended::LastTabClosed => "Stopped, because the last tab was closed.",
                    }
                );
                ExitCode::SUCCESS
            }
            Err(error) => {
                eprintln!("TabNest stopped: {error}");
                ExitCode::FAILURE
            }
        },
        _ => {
            eprintln!("Unknown command. The only one is: tabnest try");
            ExitCode::FAILURE
        }
    }
}

/// The rough version: groups the folder windows that are open right now.
#[cfg(windows)]
fn try_tabs() -> std::io::Result<tabnest::app::Ended> {
    use std::io::{Error, ErrorKind};
    use tabnest_win::titlebar::{State, state};

    let com = tabnest_win::com::Com::start().map_err(Error::other)?;
    let open = tabnest_win::explorer::open_windows(&com).map_err(Error::other)?;
    let mut windows: Vec<_> = open.iter().map(|w| w.id).collect();
    // The first one becomes the active tab, so it should be one the user can see.
    windows.sort_by_key(|w| state(*w) == Some(State::Minimized));
    if windows.is_empty() {
        return Err(Error::other("open a folder window first"));
    }
    let data = std::env::var_os("LOCALAPPDATA").ok_or(ErrorKind::NotFound)?;
    println!(
        "Open folder windows grouped: {}. Folders you open now join them.",
        windows.len()
    );
    println!("To stop, right-click the tab strip, or press Ctrl+C here.");
    tabnest::app::run(&std::path::Path::new(&data).join("TabNest"), &windows)
}

#[cfg(not(windows))]
fn main() -> ExitCode {
    eprintln!("TabNest only runs on Windows.");
    ExitCode::FAILURE
}
