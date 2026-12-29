//! What the user can switch on and off, kept in a small file of its own.

use std::fs::{self, File};
use std::io::{self, Write};
use std::path::Path;

/// Goes up when the lines below it change, so an old file is never read as a new one.
const HEADER: &str = "TabNest settings 1";
const FILE: &str = "settings.txt";
const OPEN_AS_TABS: &str = "open folders as tabs";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Settings {
    /// Folders opened elsewhere become tabs. If not, each gets a window with tabs of its own.
    pub open_as_tabs: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Self { open_as_tabs: true }
    }
}

impl Settings {
    /// Reads the settings in `folder`. A missing or damaged file counts as the standard settings.
    #[must_use]
    pub fn load(folder: &Path) -> Self {
        let bytes = fs::read(folder.join(FILE)).unwrap_or_default();
        parse(&String::from_utf8_lossy(&bytes)).unwrap_or_default()
    }

    /// Writes a new file and swaps it in, so a crash halfway leaves the old one whole.
    ///
    /// # Errors
    /// If the file can't be written. The old one then stays.
    pub fn save(self, folder: &Path) -> io::Result<()> {
        let answer = if self.open_as_tabs { "yes" } else { "no" };
        let path = folder.join(FILE);
        let draft = path.with_extension("tmp");
        let mut file = File::create(&draft)?;
        file.write_all(format!("{HEADER}\n{OPEN_AS_TABS}: {answer}\n").as_bytes())?;
        file.sync_all()?;
        drop(file);
        fs::rename(&draft, &path)
    }
}

fn parse(text: &str) -> Option<Settings> {
    let mut lines = text.lines();
    if lines.next()? != HEADER {
        return None;
    }
    let answer = lines.next()?.strip_prefix(OPEN_AS_TABS)?;
    let open_as_tabs = match answer {
        ": yes" => true,
        ": no" => false,
        _ => return None,
    };
    Some(Settings { open_as_tabs })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn both_answers_survive_a_restart() {
        let folder = std::env::temp_dir().join(format!("tabnest-settings-{}", std::process::id()));
        fs::create_dir_all(&folder).unwrap();
        assert_eq!(Settings::load(&folder), Settings::default());
        for open_as_tabs in [false, true] {
            let settings = Settings { open_as_tabs };
            settings.save(&folder).unwrap();
            assert_eq!(Settings::load(&folder), settings);
        }
        fs::remove_file(folder.join(FILE)).unwrap();
        fs::remove_dir(&folder).unwrap();
    }

    #[test]
    fn a_damaged_file_counts_as_the_standard_settings() {
        for text in [
            "",
            "TabNest settings 1",
            "TabNest settings 1\nopen folders as tabs: maybe",
            "TabNest settings 1\nsomething else: no",
            "TabNest settings 2\nopen folders as tabs: no",
            "\u{fffd}\u{fffd}",
        ] {
            assert_eq!(parse(text), None, "{text:?}");
        }
        let good = parse("TabNest settings 1\nopen folders as tabs: no\n");
        assert_eq!(
            good,
            Some(Settings {
                open_as_tabs: false
            })
        );
    }
}
