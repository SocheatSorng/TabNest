//! Looks after the windows in `TabNest`'s care, and puts every one back as it was however `TabNest`
//! ends: its taskbar button, and its old place if it was moved. The windows always stay open.
//!
//! - Ends normally: `Session` puts them back when dropped.
//! - Crashes or is force-ended: the guard process does it.
//! - Both are ended: the next start does it.

use std::fs::{self, File, TryLockError};
use std::io::{self, Read};
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};
use tabnest_core::explorer::WindowId;
use tabnest_core::layout::Place;
use tabnest_core::recovery::{Entry, Identity, Record};
use tabnest_win::tabs;
use tabnest_win::taskbar::Taskbar;

/// First argument that starts the program as the guard. The second is the data folder.
pub const GUARD: &str = "--guard";

/// How long to wait for a guard that is still repairing.
const LOCK_LIMIT: Duration = Duration::from_secs(5);

/// How long to wait for a taskbar. At sign-in this can start before Explorer is ready.
const TASKBAR_LIMIT: Duration = Duration::from_secs(60);

/// How long the guard may take to end after a normal end.
const GUARD_LIMIT: Duration = Duration::from_secs(5);

const CREATE_NO_WINDOW: u32 = 0x0800_0000;

pub struct Session {
    folder: PathBuf,
    record: Record,
    taskbar: Taskbar,
    guard: Child,
    /// Held while running, so two copies never share one record.
    lock: File,
}

impl Session {
    /// Repairs whatever an earlier run left behind, then starts the guard.
    ///
    /// # Errors
    /// `WouldBlock` if another copy is running. Others if the data folder or guard can't be used.
    pub fn start(folder: &Path) -> io::Result<Self> {
        fs::create_dir_all(folder)?;
        let lock = lock(folder, LOCK_LIMIT)?;
        let mut record = Record::load(folder);
        let taskbar = first_taskbar()?;
        repair(&mut record, &taskbar)?;
        Ok(Self {
            folder: folder.to_path_buf(),
            record,
            taskbar,
            guard: start_guard(folder)?,
            lock,
        })
    }

    /// Takes a window into care. It must be recorded, and guarded, before its button can go.
    ///
    /// # Errors
    /// If it isn't an Explorer window, or can't be recorded or guarded.
    pub fn adopt(&mut self, window: WindowId) -> io::Result<()> {
        self.keep_guard_running()?;
        let identity = tabs::identity(window).ok_or(io::ErrorKind::NotFound)?;
        self.record.add(identity)
    }

    /// Puts one window back as it was and stops caring for it.
    ///
    /// # Errors
    /// If the record can't be written. The window is then put back again at the end.
    pub fn release(&mut self, window: WindowId) -> io::Result<()> {
        repair_some(&mut self.record, &self.taskbar, |w| w == window)
    }

    /// Puts every window back as it was and stops caring for them. Returns whether all of it worked.
    pub fn release_all(&mut self) -> bool {
        repair(&mut self.record, &self.taskbar).is_ok() && self.record.windows().is_empty()
    }

    /// Tries again to let go of windows that `release_all` couldn't. The user may have moved them since,
    /// so only their buttons come back, not their places.
    pub fn retry_release(&mut self) {
        let taskbar = &self.taskbar;
        let _ = self.record.retain(|entry| {
            tabs::still_exists(&entry.identity) && taskbar.add(entry.identity.window).is_err()
        });
    }

    /// Gives a tab a place of its own, with a taskbar button. It stays in care, and this place is now
    /// the one it keeps at the end.
    ///
    /// # Errors
    /// If the taskbar can't be reached or the record can't be written.
    pub fn move_out(&mut self, window: &Identity, to: Place) -> io::Result<()> {
        tabs::put_back(window, to);
        self.taskbar.add(window.window).map_err(io::Error::other)?;
        self.forget(window.window)?;
        self.record.add(*window)
    }

    /// Where a window was before `TabNest` moved it, or else where it is.
    #[must_use]
    pub fn old_place(&self, window: WindowId) -> Option<Place> {
        let entry = self.record.find(window)?;
        entry.before.or_else(|| tabs::place(window))
    }

    /// Stops caring for a window that has closed.
    ///
    /// # Errors
    /// If the record can't be written.
    pub fn forget(&mut self, window: WindowId) -> io::Result<()> {
        self.record.retain(|e| e.identity.window != window)
    }

    #[must_use]
    pub fn find(&self, window: WindowId) -> Option<Identity> {
        self.record.find(window).map(|e| e.identity)
    }

    /// Call right before moving or resizing a window, so it can be put back. Returns what
    /// identifies it, which is needed to move it.
    ///
    /// # Errors
    /// If the window was never adopted, is gone, or can't be recorded. It must then not be moved.
    pub fn before_moving(&mut self, window: WindowId) -> io::Result<Identity> {
        let entry = self.record.find(window).ok_or(io::ErrorKind::NotFound)?;
        if entry.before.is_none() {
            let mut place = tabs::place(window).ok_or(io::ErrorKind::NotFound)?;
            // An earlier repair may not have reached it yet. It must never be put back where nobody sees it.
            place.area = tabs::on_screen(place.area);
            self.record.remember_place(window, place)?;
        }
        Ok(entry.identity)
    }

    /// Gives a window in care its taskbar button, or takes it away.
    ///
    /// # Errors
    /// If the window was never adopted or is gone, or the taskbar can't be reached.
    pub fn set_button(&self, window: WindowId, shown: bool) -> io::Result<()> {
        let known = self.find(window).is_some_and(|i| tabs::still_exists(&i));
        if !known {
            return Err(io::ErrorKind::NotFound.into());
        }
        let done = if shown {
            self.taskbar.add(window)
        } else {
            self.taskbar.remove(window)
        };
        done.map_err(io::Error::other)
    }

    /// Finds the new taskbar after Explorer has restarted.
    ///
    /// # Errors
    /// If there is no taskbar yet.
    pub fn reconnect_taskbar(&mut self) -> io::Result<()> {
        self.taskbar = Taskbar::connect().map_err(io::Error::other)?;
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
        let _ = repair(&mut self.record, &self.taskbar);
        // Without its pipe and with the lock free, the guard finds the record empty, or finishes the job.
        let _ = self.lock.unlock();
        drop(self.guard.stdin.take());
        // It runs from the same file, which an update or the uninstaller couldn't replace until it ends.
        let start = Instant::now();
        while matches!(self.guard.try_wait(), Ok(None)) && start.elapsed() < GUARD_LIMIT {
            std::thread::sleep(Duration::from_millis(5));
        }
    }
}

/// The guard holds the other end of a pipe from this process. Windows closes the pipe however
/// this process ends, so the guard always finds out.
fn start_guard(folder: &Path) -> io::Result<Child> {
    Command::new(std::env::current_exe()?)
        .arg(GUARD)
        .arg(folder)
        // A console of its own, so Ctrl+C or closing the terminal can't end the guard too.
        .creation_flags(CREATE_NO_WINDOW)
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
}

/// The guard process: waits for `TabNest` to end, puts the windows back, and stops.
///
/// # Errors
/// If a new copy of `TabNest` is already running, which has then done the repair itself.
pub fn guard(folder: &Path) -> io::Result<()> {
    let mut pipe = io::stdin().lock();
    let mut byte = [0];
    // Nothing is ever sent. A read only returns when the other end is gone.
    while matches!(pipe.read(&mut byte), Ok(1)) {}
    after_a_crash(folder, put_back, first_taskbar, repair)
}

/// The places come back at once. The buttons wait for a taskbar, because Explorer may be restarting. Until
/// there is one, the lock is free, so that a new copy of `TabNest` can start and take over.
fn after_a_crash<T>(
    folder: &Path,
    put_back: impl Fn(&Entry),
    taskbar: impl FnOnce() -> io::Result<T>,
    repair: impl FnOnce(&mut Record, &T) -> io::Result<()>,
) -> io::Result<()> {
    {
        let _lock = lock(folder, LOCK_LIMIT)?;
        put_places_back(&mut Record::load(folder), put_back)?;
    }
    let taskbar = taskbar()?;
    let _lock = lock(folder, LOCK_LIMIT)?;
    repair(&mut Record::load(folder), &taskbar)
}

fn put_places_back(record: &mut Record, put_back: impl Fn(&Entry)) -> io::Result<()> {
    record.windows().iter().for_each(put_back);
    record.forget_places()
}

fn put_back(entry: &Entry) {
    // Off for a moment during a switch, which may be when TabNest crashed.
    tabs::animate(&entry.identity, true);
    if let Some(before) = entry.before {
        tabs::put_back(&entry.identity, before);
    }
}

/// Asks the running copy, if there is one, to quit, and makes sure that every window is back. Returns
/// false if a copy still runs or a window isn't back. Then nothing of `TabNest` may be removed.
#[must_use]
pub fn quit(name: &str, folder: &Path, limit: Duration) -> bool {
    let ended = tabnest_win::tray::running(name).is_none_or(|first| first.quit(limit));
    ended && finish(folder, LOCK_LIMIT).is_ok()
}

/// Puts back what is still recorded, for example after both processes were force-ended.
fn finish(folder: &Path, limit: Duration) -> io::Result<()> {
    if !folder.exists() {
        return Ok(());
    }
    // A copy that is still starting has no icon yet, but it holds the lock.
    let _lock = lock(folder, limit)?;
    let mut record = Record::load(folder);
    record.retain(|entry| tabs::still_exists(&entry.identity))?;
    if record.windows().is_empty() {
        return Ok(());
    }
    put_places_back(&mut record, put_back)?;
    repair(&mut record, &Taskbar::connect().map_err(io::Error::other)?)?;
    if record.windows().is_empty() {
        Ok(())
    } else {
        Err(io::Error::other("a window isn't back"))
    }
}

fn first_taskbar() -> io::Result<Taskbar> {
    let start = Instant::now();
    loop {
        match Taskbar::connect() {
            Ok(taskbar) => return Ok(taskbar),
            Err(_) if start.elapsed() < TASKBAR_LIMIT => {
                std::thread::sleep(Duration::from_millis(250));
            }
            Err(error) => return Err(io::Error::other(error)),
        }
    }
}

fn lock(folder: &Path, limit: Duration) -> io::Result<File> {
    let file = File::create(folder.join("tabnest.lock"))?;
    let start = Instant::now();
    loop {
        match file.try_lock() {
            Ok(()) => return Ok(file),
            Err(TryLockError::WouldBlock) if start.elapsed() < limit => {
                std::thread::sleep(Duration::from_millis(20));
            }
            Err(error) => return Err(error.into()),
        }
    }
}

/// Puts every recorded window that still exists back as it was. If the taskbar can't be reached,
/// the window stays recorded and the next start tries again.
fn repair(record: &mut Record, taskbar: &Taskbar) -> io::Result<()> {
    repair_some(record, taskbar, |_| true)
}

fn repair_some(
    record: &mut Record,
    taskbar: &Taskbar,
    wanted: impl Fn(WindowId) -> bool,
) -> io::Result<()> {
    record.retain(|entry| {
        let window = &entry.identity;
        if !wanted(window.window) {
            return true;
        }
        if !tabs::still_exists(window) {
            return false;
        }
        put_back(entry);
        taskbar.add(window.window).is_err()
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Data(PathBuf);

    impl Data {
        fn new(name: &str) -> Self {
            let name = format!("tabnest-session-{}-{name}", std::process::id());
            let folder = std::env::temp_dir().join(name);
            fs::create_dir(&folder).unwrap();
            Self(folder)
        }
    }

    impl Drop for Data {
        fn drop(&mut self) {
            for file in ["recovery.txt", "tabnest.lock"] {
                let _ = fs::remove_file(self.0.join(file));
            }
            let _ = fs::remove_dir(&self.0);
        }
    }

    const SHORT: Duration = Duration::from_millis(50);

    #[test]
    fn without_a_data_folder_nothing_is_left_to_do() {
        let folder = std::env::temp_dir().join("tabnest-session-that-never-was");
        assert!(finish(&folder, SHORT).is_ok());
        assert!(!folder.exists(), "it made one");
    }

    #[test]
    fn a_copy_that_is_still_starting_counts_as_running() {
        let data = Data::new("lock");
        let held = lock(&data.0, SHORT).unwrap();
        let refused = finish(&data.0, SHORT).unwrap_err();
        assert_eq!(refused.kind(), io::ErrorKind::WouldBlock);
        drop(held);
        assert!(finish(&data.0, SHORT).is_ok());
    }

    /// Explorer may be restarting at that moment, and its folder windows can live in another process.
    #[test]
    fn places_come_back_although_there_is_no_taskbar() {
        use std::cell::Cell;
        use tabnest_core::layout::{Area, Shown};

        let data = Data::new("no-taskbar");
        let window = WindowId(1);
        let identity = Identity {
            window,
            process: 2,
            started: 3,
        };
        let area = Area {
            left: 10,
            top: 20,
            width: 300,
            height: 200,
        };
        let old = Place {
            shown: Shown::Normal,
            area,
        };
        let mut record = Record::load(&data.0);
        record.add(identity).unwrap();
        record.remember_place(window, old).unwrap();

        let back = Cell::new(None);
        let ended = after_a_crash(
            &data.0,
            |entry| back.set(entry.before),
            || {
                assert_eq!(back.get(), Some(old), "it waited for the taskbar first");
                assert!(lock(&data.0, SHORT).is_ok(), "a new copy can't start");
                Err::<(), _>(io::ErrorKind::NotFound.into())
            },
            |_, ()| panic!("there is no taskbar"),
        );
        assert!(ended.is_err());
        // The next start gives it its button. The user may have moved it by then.
        let left = Record::load(&data.0).find(window).unwrap();
        assert_eq!((left.identity, left.before), (identity, None));
    }

    #[test]
    fn windows_that_are_gone_need_no_repair() {
        let data = Data::new("gone");
        let gone = Identity {
            window: WindowId(1),
            process: 1,
            started: 1,
        };
        Record::load(&data.0).add(gone).unwrap();
        assert!(finish(&data.0, SHORT).is_ok());
        assert_eq!(Record::load(&data.0).windows(), []);
    }
}
