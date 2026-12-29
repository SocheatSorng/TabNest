//! `TabNest`: Windows 11-style tabs for the Windows 10 File Explorer.
#![forbid(unsafe_code)]

use std::process::ExitCode;

#[cfg(windows)]
fn main() -> ExitCode {
    println!("TabNest {}", env!("CARGO_PKG_VERSION"));
    match tabnest_win::version::current() {
        Some(version) if version.is_supported() => {
            println!("This Windows version is supported. There are no tabs yet.");
            ExitCode::SUCCESS
        }
        _ => {
            eprintln!(
                "TabNest needs Windows 10 22H2 (build {}).",
                tabnest_core::support::SUPPORTED_BUILD
            );
            ExitCode::FAILURE
        }
    }
}

#[cfg(not(windows))]
fn main() -> ExitCode {
    eprintln!("TabNest only runs on Windows.");
    ExitCode::FAILURE
}
