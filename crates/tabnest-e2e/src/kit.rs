//! Opens, checks and closes the tests' own windows.

use crate::is_inside;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicU32, Ordering};
use std::time::{Duration, Instant};
use tabnest_core::explorer::WindowId;
use tabnest_core::recovery::Identity;
use tabnest_win::com::Com;
use tabnest_win::explorer::{ExplorerWindow, open_windows};
use tabnest_win::tabs;
use tabnest_win::test_hooks::{self, Button};

pub const PATIENCE: Duration = Duration::from_secs(10);

/// How often to repeat something: `usual`, or what the variable says, for the phase 1 gate.
#[must_use]
pub fn repeats(variable: &str, usual: usize) -> usize {
    let wanted = std::env::var(variable);
    wanted.ok().and_then(|n| n.parse().ok()).unwrap_or(usual)
}

/// Tries until `check` gives an answer, or gives up after [`PATIENCE`].
pub fn wait_for<T>(mut check: impl FnMut() -> Option<T>) -> Option<T> {
    let start = Instant::now();
    loop {
        if let Some(answer) = check() {
            return Some(answer);
        }
        if start.elapsed() > PATIENCE {
            return None;
        }
        std::thread::sleep(Duration::from_millis(20));
    }
}

/// Right-clicks a strip and chooses the menu item with this letter. Call right after
/// `Shortcut::press`, as for any click.
///
/// # Errors
/// If the strip is gone or no menu appears.
pub fn choose(process: u32, strip: WindowId, x: u16, letter: char) -> Result<(), String> {
    test_hooks::click_strip(process, strip, x, Button::Right).map_err(|e| e.to_string())?;
    wait_for(|| test_hooks::has_menu(process).then_some(())).ok_or("no menu appeared")?;
    test_hooks::type_in_menu(strip, letter).map_err(|e| e.to_string())?;
    let gone = wait_for(|| (!test_hooks::has_menu(process)).then_some(()));
    gone.ok_or_else(|| "the menu stayed open".into())
}

/// Clicks the icon beside the clock and chooses the menu item with this letter. Call right after
/// `Shortcut::press`.
///
/// # Errors
/// If there is no such window or no menu appears.
pub fn choose_at_icon(process: u32, letter: char) -> Result<(), String> {
    let window = test_hooks::click_tray(process).map_err(|e| e.to_string())?;
    wait_for(|| test_hooks::has_menu(process).then_some(())).ok_or("no menu appeared")?;
    test_hooks::type_in_menu(window, letter).map_err(|e| e.to_string())?;
    let gone = wait_for(|| (!test_hooks::has_menu(process)).then_some(()));
    gone.ok_or_else(|| "the menu stayed open".into())
}

/// An Explorer window this test opened, on its own temporary folder. Closed when dropped.
pub struct TestWindow<'a> {
    com: &'a Com,
    pub id: WindowId,
    root: PathBuf,
}

impl<'a> TestWindow<'a> {
    /// # Errors
    /// If the folder can't be made or the window doesn't appear in time.
    pub fn open(com: &'a Com) -> Result<Self, String> {
        Self::open_with(com, |folder| {
            Command::new("explorer.exe").arg(folder).spawn().map(drop)
        })
    }

    /// Opens the window inside the process that owns the desktop, by asking the desktop to do it.
    ///
    /// # Errors
    /// If the folder can't be made or the window doesn't appear in time.
    pub fn open_in_shell(com: &'a Com) -> Result<Self, String> {
        const ASK: &str = "$n = 0; $h = 0; \
            $all = (New-Object -ComObject Shell.Application).Windows(); \
            $desktop = $all.FindWindowSW([ref]$n, [ref]$n, 8, [ref]$h, 1); \
            $desktop.Document.Application.ShellExecute($env:TABNEST_FOLDER, '', '', 'open', 1)";
        Self::open_with(com, |folder| {
            Command::new("powershell.exe")
                .args(["-NoProfile", "-Command", ASK])
                .env("TABNEST_FOLDER", folder)
                .status()
                .map(drop)
        })
    }

    /// Opens the window in the test's own way. `launch` gets the folder it must show.
    ///
    /// # Errors
    /// If the folder can't be made or the window doesn't appear in time.
    pub fn open_with(
        com: &'a Com,
        launch: impl FnOnce(&Path) -> std::io::Result<()>,
    ) -> Result<Self, String> {
        static NEXT: AtomicU32 = AtomicU32::new(0);
        let number = NEXT.fetch_add(1, Ordering::Relaxed);
        let name = format!("tabnest-test-{}-{number}", std::process::id());
        let root = std::env::temp_dir().join(&name);
        std::fs::create_dir(&root).map_err(|e| e.to_string())?;
        std::fs::create_dir(root.join("inner")).map_err(|e| e.to_string())?;

        let before = windows(com);
        launch(&root).map_err(|e| e.to_string())?;
        let path = root.to_string_lossy().into_owned();
        let found = wait_for(|| {
            windows(com).into_iter().find(|window| {
                is_inside(&path, &window.location.parsing_name)
                    && !before.iter().any(|old| old.id == window.id)
            })
        });
        match found {
            Some(window) => Ok(Self {
                com,
                id: window.id,
                root,
            }),
            None => Err(format!(
                "the test window did not appear; close any window named {name} by hand"
            )),
        }
    }

    #[must_use]
    pub fn folder(&self) -> String {
        self.root.to_string_lossy().into_owned()
    }

    /// Checks a window again right before acting on it: it must be ours and still show our folder.
    ///
    /// # Errors
    /// If it is any other window.
    pub fn check_mine(&self, id: WindowId) -> Result<(), String> {
        let mine = id == self.id
            && windows(self.com).iter().any(|window| {
                window.id == id && is_inside(&self.folder(), &window.location.parsing_name)
            });
        mine.then_some(())
            .ok_or_else(|| "refused: not this test's window".into())
    }

    /// Gives the window its normal size at this place. Explorer may have opened it maximized, as
    /// the last window someone closed.
    ///
    /// # Errors
    /// If the window isn't ours any more.
    pub fn move_to(&self, x: i32, y: i32) -> Result<(), String> {
        tabs::restore(&self.identity()?);
        test_hooks::move_to(self.id, x, y, 700, 450).map_err(|e| e.to_string())
    }

    /// # Errors
    /// If the window isn't ours any more.
    pub fn show_inner_folder(&self) -> Result<(), String> {
        self.check_mine(self.id)?;
        let inner = format!(r"{}\inner", self.folder());
        test_hooks::navigate(self.com, self.id, &inner).map_err(|e| e.to_string())
    }

    /// What identifies this window to the code under test.
    ///
    /// # Errors
    /// If the window isn't ours any more.
    pub fn identity(&self) -> Result<Identity, String> {
        self.check_mine(self.id)?;
        tabs::identity(self.id).ok_or_else(|| "the test window is gone".into())
    }

    /// # Errors
    /// If the window isn't ours any more, or doesn't close in time.
    pub fn close(&self) -> Result<(), String> {
        self.check_mine(self.id)?;
        test_hooks::close(self.id).map_err(|e| e.to_string())?;
        wait_for(|| {
            windows(self.com)
                .iter()
                .all(|w| w.id != self.id)
                .then_some(())
        })
        .ok_or_else(|| "the test window did not close".into())
    }
}

impl Drop for TestWindow<'_> {
    fn drop(&mut self) {
        let _ = self.close();
        // A tab that a failed test had reopened. The folder is this test's own, so its windows are too.
        for window in windows(self.com) {
            if is_inside(&self.folder(), &window.location.parsing_name) {
                let _ = test_hooks::close(window.id);
            }
        }
        // Only ever removes empty folders, so nothing of anyone's can be lost.
        let _ = std::fs::remove_dir(self.root.join("inner"));
        let _ = std::fs::remove_dir(&self.root);
    }
}

#[must_use]
pub fn windows(com: &Com) -> Vec<ExplorerWindow> {
    open_windows(com).unwrap_or_default()
}

/// The name of a stand-in, never the real program's.
#[must_use]
pub fn name_of(folder: &Path) -> String {
    let name = folder.file_name().unwrap_or_default();
    format!("test {}", name.to_string_lossy())
}

/// The stand-in's own data folder, so the real one is never used.
pub struct DataFolder(PathBuf);

impl DataFolder {
    /// # Errors
    /// If the folder can't be made.
    pub fn new(name: &str) -> std::io::Result<Self> {
        let name = format!("tabnest-data-{}-{name}", std::process::id());
        let path = std::env::temp_dir().join(name);
        std::fs::create_dir(&path)?;
        Ok(Self(path))
    }

    #[must_use]
    pub fn path(&self) -> &Path {
        &self.0
    }

    /// By which the stand-in that uses this folder can be found.
    #[must_use]
    pub fn name(&self) -> String {
        name_of(&self.0)
    }
}

impl Drop for DataFolder {
    fn drop(&mut self) {
        // A guard may still be letting go of its lock file.
        wait_for(|| {
            for file in [
                "recovery.txt",
                "recovery.tmp",
                "tabnest.lock",
                "new-tab.txt",
                "settings.txt",
                "settings.tmp",
            ] {
                let _ = std::fs::remove_file(self.0.join(file));
            }
            std::fs::remove_dir(&self.0).ok()
        });
    }
}
