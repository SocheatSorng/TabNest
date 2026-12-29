//! `TabNest`: Windows 11-style tabs for the Windows 10 File Explorer.
#![forbid(unsafe_code)]
// A normal program, without a console window.
#![windows_subsystem = "windows"]

use std::process::ExitCode;

/// By which a second copy finds the first.
#[cfg(windows)]
const NAME: &str = "TabNest";

#[cfg(windows)]
fn main() -> ExitCode {
    use std::path::Path;
    use tabnest::session;
    use tabnest_win::tray;

    tabnest_win::titlebar::use_real_pixels();
    let args: Vec<_> = std::env::args_os().skip(1).collect();
    let done = match args.as_slice() {
        [first, folder] if first == session::GUARD => session::guard(Path::new(folder)).is_ok(),
        [only] if only == "version" => {
            println!("TabNest {}", env!("CARGO_PKG_VERSION"));
            is_supported()
        }
        [only] if only == "quit" => quit(),
        [] if !is_supported() => {
            tray::tell("TabNest needs Windows 10 22H2.");
            false
        }
        [] => match tray::running(NAME) {
            Some(first) => {
                first.hello();
                true
            }
            None => start(),
        },
        _ => {
            tray::tell("TabNest knows only these commands: version, quit.");
            false
        }
    };
    if done {
        ExitCode::SUCCESS
    } else {
        ExitCode::FAILURE
    }
}

#[cfg(windows)]
fn is_supported() -> bool {
    use tabnest_core::support::WindowsVersion;
    tabnest_win::version::current().is_some_and(WindowsVersion::is_supported)
}

/// Asks a running copy to quit. It is also fine if there is none.
#[cfg(windows)]
fn quit() -> bool {
    let limit = std::time::Duration::from_secs(20);
    tabnest_win::tray::running(NAME).is_none_or(|first| first.quit(limit))
}

/// Runs the tabs until the user quits. Returns whether that ended well.
#[cfg(windows)]
fn start() -> bool {
    let ended = run();
    if ended.is_err() {
        tabnest_win::tray::tell(
            "TabNest has stopped because of a problem. Your folders are normal windows again. \
             You can start TabNest again.",
        );
    }
    ended.is_ok()
}

#[cfg(windows)]
fn run() -> std::io::Result<()> {
    use std::io::{Error, ErrorKind};
    use tabnest_win::titlebar::{State, state};

    let com = tabnest_win::com::Com::start().map_err(Error::other)?;
    let open_folders = || {
        let open = tabnest_win::explorer::open_windows(&com).unwrap_or_default();
        let mut windows: Vec<_> = open.iter().map(|w| w.id).collect();
        // The first one becomes the active tab, so it should be one the user can see.
        windows.sort_by_key(|w| state(*w) == Some(State::Minimized));
        windows
    };
    let data = std::env::var_os("LOCALAPPDATA").ok_or(ErrorKind::NotFound)?;
    let setup = tabnest::app::Setup {
        folder: &std::path::Path::new(&data).join("TabNest"),
        name: NAME,
        open_folders: &open_folders,
        open_new: &tabnest_win::launch::open_default_folder,
        startup: tabnest_win::startup::Startup::for_this_program()?,
    };
    tabnest::app::run(&setup, &mut tabnest_core::history::History::default())
}

#[cfg(not(windows))]
fn main() -> ExitCode {
    ExitCode::FAILURE
}
