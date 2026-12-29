//! A stand-in for `TabNest` that the desktop tests can crash. It runs the real session code.
//!
//! `test-host <data folder> <active window> <other windows>...` groups those windows, so that only
//! the active one has a taskbar button, and waits to be ended.
//!
//! `test-host --strip <data folder> <windows>...` runs the rough tab strip on those windows.
#![forbid(unsafe_code)]

use std::io::{self, Read};
use std::path::Path;
use tabnest::app;
use tabnest::session::{self, Session};
use tabnest_core::explorer::WindowId;

fn main() -> io::Result<()> {
    tabnest_win::titlebar::use_real_pixels();
    let args: Vec<String> = std::env::args().skip(1).collect();
    match args.as_slice() {
        [first, folder] if first == session::GUARD => session::guard(Path::new(folder)),
        [first, folder, windows @ ..] if first == "--strip" => {
            let ended = app::run(Path::new(folder), &numbers(windows)?)?;
            println!("the strip ended: {ended:?}");
            Ok(())
        }
        [folder, windows @ ..] => run(Path::new(folder), &numbers(windows)?),
        [] => Err(io::ErrorKind::InvalidInput.into()),
    }
}

fn numbers(windows: &[String]) -> io::Result<Vec<WindowId>> {
    let read = |w: &String| w.parse().map(WindowId).map_err(io::Error::other);
    windows.iter().map(read).collect()
}

fn run(folder: &Path, windows: &[WindowId]) -> io::Result<()> {
    let mut session = Session::start(folder)?;
    for (n, window) in windows.iter().enumerate() {
        session.adopt(*window)?;
        session.set_button(*window, n == 0)?;
    }
    // The test reads this line to learn that everything is set up, and which guard is ours.
    println!("{}", session.guard_process());
    // Ends normally when the test closes our input.
    io::stdin().read_to_end(&mut Vec::new()).map(|_| ())
}
