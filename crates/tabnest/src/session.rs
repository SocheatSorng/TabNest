//! Looks after the windows in `TabNest`'s care, and gives every one back however `TabNest` ends.
//!
//! - Ends normally: `Session` brings the windows back when dropped.
//! - Crashes or is force-ended: the guard process does it.
//! - Both are ended: the next start does it.

use std::fs::{self, File, TryLockError};
use std::io::{self, Read};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};
use tabnest_core::explorer::WindowId;
use tabnest_core::recovery::Record;
use tabnest_win::tabs;

/// First argument that starts the program as the guard. The second is the data folder.
pub const GUARD: &str = "--guard";

/// How long to wait for Explorer to show its windows again.
const SHOW_LIMIT: Duration = Duration::from_secs(3);
/// How long to wait for a guard that is still repairing. Longer than [`SHOW_LIMIT`].
const LOCK_LIMIT: Duration = Duration::from_secs(5);

pub struct Session {
    folder: PathBuf,
    record: Record,
    guard: Child,
    /// Held while running, so two copies never share one record.
    _lock: File,
}

impl Session {
    /// Repairs whatever an earlier run left behind, then starts the guard.
    ///
    /// # Errors
    /// If another copy is running, or the data folder or guard can't be used.
    pub fn start(folder: &Path) -> io::Result<Self> {
        fs::create_dir_all(folder)?;
        let lock = lock(folder)?;
        let mut record = Record::load(folder);
        repair(&mut record)?;
        Ok(Self {
            folder: folder.to_path_buf(),
            record,
            guard: start_guard(folder)?,
            _lock: lock,
        })
    }

    /// Takes a window into care. It must be recorded, and guarded, before it can be hidden.
    ///
    /// # Errors
    /// If it isn't an Explorer window, or can't be recorded or guarded.
    pub fn adopt(&mut self, window: WindowId) -> io::Result<()> {
        self.keep_guard_running()?;
        let identity = tabs::identity(window).ok_or(io::ErrorKind::NotFound)?;
        self.record.add(identity)
    }

    /// Hides a window in care.
    ///
    /// # Errors
    /// If the window was never adopted.
    pub fn hide(&self, window: WindowId) -> io::Result<()> {
        let identity = self.record.find(window).ok_or(io::ErrorKind::NotFound)?;
        tabs::hide(&identity);
        Ok(())
    }

    /// Shows a window in care.
    ///
    /// # Errors
    /// If the window was never adopted.
    pub fn show(&self, window: WindowId) -> io::Result<()> {
        let identity = self.record.find(window).ok_or(io::ErrorKind::NotFound)?;
        tabs::show(&identity);
        Ok(())
    }

    /// Starts a new guard if the old one was ended. Call this now and then.
    ///
    /// # Errors
    /// If no guard can be started.
    pub fn keep_guard_running(&mut self) -> io::Result<()> {
        if self.guard.try_wait()?.is_some() {
            self.guard = start_guard(&self.folder)?;
        }
        Ok(())
    }

    #[must_use]
    pub fn guard_process(&self) -> u32 {
        self.guard.id()
    }
}

impl Drop for Session {
    fn drop(&mut self) {
        let _ = repair(&mut self.record);
        // The guard's pipe closes next. It finds the record empty, or finishes the job.
    }
}

/// The guard holds the other end of a pipe from this process. Windows closes the pipe however
/// this process ends, so the guard always finds out.
fn start_guard(folder: &Path) -> io::Result<Child> {
    Command::new(std::env::current_exe()?)
        .arg(GUARD)
        .arg(folder)
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
}

/// The guard process: waits for `TabNest` to end, brings its windows back, and stops.
///
/// # Errors
/// If a new copy of `TabNest` is already running, which has then done the repair itself.
pub fn guard(folder: &Path) -> io::Result<()> {
    let mut pipe = io::stdin().lock();
    let mut byte = [0];
    // Nothing is ever sent. A read only returns when the other end is gone.
    while matches!(pipe.read(&mut byte), Ok(1)) {}
    let _lock = lock(folder)?;
    repair(&mut Record::load(folder))
}

fn lock(folder: &Path) -> io::Result<File> {
    let file = File::create(folder.join("tabnest.lock"))?;
    let start = Instant::now();
    loop {
        match file.try_lock() {
            Ok(()) => return Ok(file),
            Err(TryLockError::WouldBlock) if start.elapsed() < LOCK_LIMIT => {
                std::thread::sleep(Duration::from_millis(20));
            }
            Err(error) => return Err(error.into()),
        }
    }
}

/// Shows every recorded window that still exists. Any that Explorer hasn't shown in time stays
/// recorded, so the next start tries again.
fn repair(record: &mut Record) -> io::Result<()> {
    for identity in record.windows() {
        tabs::show(identity);
    }
    let waiting = |i: &_| tabs::still_exists(i) && !tabs::is_visible(i.window);
    let start = Instant::now();
    while record.windows().iter().any(waiting) && start.elapsed() < SHOW_LIMIT {
        std::thread::sleep(Duration::from_millis(10));
    }
    record.retain(waiting)
}
