//! The record of windows in `TabNest`'s care, kept on disk so they can always be put back to normal.
//!
//! A window is recorded before anything happens to it. The record holds numbers only, never
//! folder names.

use crate::explorer::WindowId;
use crate::layout::{Area, Place, Shown};
use std::fmt::Write as _;
use std::fs::{self, File};
use std::io::{self, Write as _};
use std::path::{Path, PathBuf};

/// Changes whenever the format does, so an old record is never read as a new one.
const HEADER: &str = "tabnest-recovery 2";
const FILE: &str = "recovery.txt";

/// Tells one window from every other, also if another process gets its number later. Within one process Windows
/// changes the number on each reuse, so a mix-up is very unlikely.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Identity {
    pub window: WindowId,
    pub process: u32,
    /// When the process started, in Windows' own units.
    pub started: u64,
}

/// A window in care.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Entry {
    pub identity: Identity,
    /// Where it was before `TabNest` first moved it. `None` if it never has.
    pub before: Option<Place>,
}

/// The windows in `TabNest`'s care, always the same on disk as in memory.
#[derive(Debug)]
pub struct Record {
    path: PathBuf,
    windows: Vec<Entry>,
}

impl Record {
    /// Reads the record in `folder`. A missing or unreadable one counts as empty.
    #[must_use]
    pub fn load(folder: &Path) -> Self {
        let path = folder.join(FILE);
        let bytes = fs::read(&path).unwrap_or_default();
        let windows = parse(&String::from_utf8_lossy(&bytes));
        Self { path, windows }
    }

    #[must_use]
    pub fn windows(&self) -> &[Entry] {
        &self.windows
    }

    #[must_use]
    pub fn find(&self, window: WindowId) -> Option<Entry> {
        let mut all = self.windows.iter().copied();
        all.find(|e| e.identity.window == window)
    }

    /// Records a window. Only touch the window if this succeeds.
    ///
    /// # Errors
    /// If the record can't be written. The window is then not recorded.
    pub fn add(&mut self, identity: Identity) -> io::Result<()> {
        let mut windows = self.windows.clone();
        windows.retain(|e| e.identity.window != identity.window);
        windows.push(Entry {
            identity,
            before: None,
        });
        self.replace(windows)
    }

    /// Records where a window is, right before `TabNest` moves it for the first time. Later calls
    /// change nothing. Only move the window if this succeeds.
    ///
    /// # Errors
    /// If the window isn't recorded, or the record can't be written.
    pub fn remember_place(&mut self, window: WindowId, place: Place) -> io::Result<()> {
        let mut windows = self.windows.clone();
        let entry = windows.iter_mut().find(|e| e.identity.window == window);
        let entry = entry.ok_or(io::ErrorKind::NotFound)?;
        if entry.before.is_some() {
            return Ok(());
        }
        entry.before = Some(place);
        self.replace(windows)
    }

    /// The windows are back in their places. Only their taskbar buttons are left to do.
    ///
    /// # Errors
    /// If the record can't be written.
    pub fn forget_places(&mut self) -> io::Result<()> {
        if self.windows.iter().all(|entry| entry.before.is_none()) {
            return Ok(());
        }
        let mut windows = self.windows.clone();
        for entry in &mut windows {
            entry.before = None;
        }
        self.replace(windows)
    }

    /// Keeps only the windows `keep` accepts.
    ///
    /// # Errors
    /// If the record can't be written. It then stays as it was.
    pub fn retain(&mut self, keep: impl FnMut(&Entry) -> bool) -> io::Result<()> {
        let mut windows = self.windows.clone();
        windows.retain(keep);
        if windows.len() == self.windows.len() {
            return Ok(());
        }
        self.replace(windows)
    }

    /// Writes a new file and swaps it in, so a crash halfway leaves the old record whole.
    fn replace(&mut self, windows: Vec<Entry>) -> io::Result<()> {
        let mut text = format!("{HEADER}\n");
        for entry in &windows {
            let i = entry.identity;
            let _ = write!(text, "{} {} {}", i.window.0, i.process, i.started);
            if let Some(Place { shown, area }) = entry.before {
                let shown = match shown {
                    Shown::Normal => "normal",
                    Shown::Maximized => "maximized",
                    Shown::Minimized => "minimized",
                };
                let Area {
                    left,
                    top,
                    width,
                    height,
                } = area;
                let _ = write!(text, " {shown} {left} {top} {width} {height}");
            }
            text.push('\n');
        }
        let draft = self.path.with_extension("tmp");
        let mut file = File::create(&draft)?;
        file.write_all(text.as_bytes())?;
        file.sync_all()?;
        drop(file);
        fs::rename(&draft, &self.path)?;
        self.windows = windows;
        Ok(())
    }
}

/// A damaged line is skipped: every other window still comes back.
fn parse(text: &str) -> Vec<Entry> {
    let mut lines = text.lines();
    if lines.next() != Some(HEADER) {
        return Vec::new();
    }
    lines.filter_map(parse_line).collect()
}

fn parse_line(line: &str) -> Option<Entry> {
    let mut parts = line.split(' ');
    let identity = Identity {
        window: WindowId(parts.next()?.parse().ok()?),
        process: parts.next()?.parse().ok()?,
        started: parts.next()?.parse().ok()?,
    };
    let before = match parts.next() {
        None => None,
        Some(shown) => Some(Place {
            shown: match shown {
                "normal" => Shown::Normal,
                "maximized" => Shown::Maximized,
                "minimized" => Shown::Minimized,
                _ => return None,
            },
            area: Area {
                left: parts.next()?.parse().ok()?,
                top: parts.next()?.parse().ok()?,
                width: parts.next()?.parse().ok()?,
                height: parts.next()?.parse().ok()?,
            },
        }),
    };
    parts.next().is_none().then_some(Entry { identity, before })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// An empty folder for one test, removed afterwards.
    struct Folder(PathBuf);

    impl Folder {
        fn new(name: &str) -> Self {
            let path = std::env::temp_dir().join(format!("tabnest-{}-{name}", std::process::id()));
            fs::create_dir(&path).unwrap();
            Self(path)
        }
    }

    impl Drop for Folder {
        fn drop(&mut self) {
            for file in ["recovery.txt", "recovery.tmp"] {
                let _ = fs::remove_file(self.0.join(file));
            }
            let _ = fs::remove_dir(&self.0);
        }
    }

    fn identity(window: isize) -> Identity {
        Identity {
            window: WindowId(window),
            process: 42,
            started: 133_000_000_000_000_000,
        }
    }

    fn entry(window: isize) -> Entry {
        Entry {
            identity: identity(window),
            before: None,
        }
    }

    fn place(left: i32) -> Place {
        Place {
            shown: Shown::Normal,
            area: Area {
                left,
                top: -8,
                width: 700,
                height: 450,
            },
        }
    }

    #[test]
    fn the_first_place_is_on_disk_and_never_replaced() {
        let folder = Folder::new("place");
        let mut record = Record::load(&folder.0);
        for (window, shown) in [
            (1, Shown::Normal),
            (2, Shown::Maximized),
            (3, Shown::Minimized),
        ] {
            record.add(identity(window)).unwrap();
            let first = Place {
                shown,
                ..place(-1366)
            };
            record.remember_place(WindowId(window), first).unwrap();
            record.remember_place(WindowId(window), place(500)).unwrap();
            let read = Record::load(&folder.0).find(WindowId(window)).unwrap();
            assert_eq!(read.before, Some(first));
        }
        assert!(record.remember_place(WindowId(9), place(0)).is_err());
    }

    #[test]
    fn a_recorded_window_is_on_disk_at_once() {
        let folder = Folder::new("on-disk");
        let mut record = Record::load(&folder.0);
        record.add(identity(1)).unwrap();
        record.add(identity(2)).unwrap();
        // `record` is still alive: this is what a guard sees after a crash.
        assert_eq!(Record::load(&folder.0).windows(), [entry(1), entry(2)]);
    }

    #[test]
    fn a_released_window_is_gone_from_disk() {
        let folder = Folder::new("released");
        let mut record = Record::load(&folder.0);
        record.add(identity(1)).unwrap();
        record.add(identity(2)).unwrap();
        record.retain(|e| e.identity.window != WindowId(1)).unwrap();
        assert_eq!(Record::load(&folder.0).windows(), [entry(2)]);
    }

    #[test]
    fn a_reused_window_number_replaces_the_old_window() {
        let folder = Folder::new("reused");
        let mut record = Record::load(&folder.0);
        record.add(identity(1)).unwrap();
        let newer = Identity {
            process: 43,
            ..identity(1)
        };
        record.add(newer).unwrap();
        assert_eq!(record.windows().len(), 1);
        assert_eq!(record.find(WindowId(1)).unwrap().identity, newer);
    }

    #[test]
    fn a_window_that_cannot_be_recorded_is_not_counted() {
        let mut record = Record::load(Path::new("this-folder-does-not-exist"));
        assert!(record.add(identity(1)).is_err());
        assert_eq!(record.windows(), []);
    }

    #[test]
    fn damaged_lines_do_not_lose_the_others() {
        let good = "tabnest-recovery 2\n1 42 133000000000000000\n";
        for damage in [
            "",
            "x 1 2\n",
            "5 42\n",
            "5 42 1 9\n",
            "5 42 1 normal 1 2 3\n",
            "5 42 1 normal 1 2 3 4 5\n",
            "\u{fffd}\n",
            "-\n",
        ] {
            assert_eq!(parse(&format!("{good}{damage}")), [entry(1)], "{damage:?}");
        }
    }

    #[test]
    fn other_formats_are_never_read() {
        for text in [
            "",
            "tabnest-recovery 1\n1 42 7\n",
            "tabnest-recovery 20\n1 42 7\n",
            "1 42 7\n",
        ] {
            assert_eq!(parse(text), [], "{text:?}");
        }
    }
}
