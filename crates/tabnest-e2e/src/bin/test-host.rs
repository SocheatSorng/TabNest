//! A stand-in for `TabNest` that the desktop tests can crash. It runs the real session code.
//!
//! `test-host <data folder> <window number>...` hides those windows and waits to be ended.
#![forbid(unsafe_code)]

use std::io::{self, Read};
use std::path::Path;
use tabnest::session::{self, Session};
use tabnest_core::explorer::WindowId;

fn main() -> io::Result<()> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match args.as_slice() {
        [first, folder] if first == session::GUARD => session::guard(Path::new(folder)),
        [folder, windows @ ..] => run(Path::new(folder), windows),
        [] => Err(io::ErrorKind::InvalidInput.into()),
    }
}

fn run(folder: &Path, windows: &[String]) -> io::Result<()> {
    let mut session = Session::start(folder)?;
    for window in windows {
        let window = WindowId(window.parse().map_err(io::Error::other)?);
        session.adopt(window)?;
        session.hide(window)?;
    }
    // The test reads this line to learn that everything is set up, and which guard is ours.
    println!("{}", session.guard_process());
    // Ends normally when the test closes our input.
    io::stdin().read_to_end(&mut Vec::new()).map(|_| ())
}
