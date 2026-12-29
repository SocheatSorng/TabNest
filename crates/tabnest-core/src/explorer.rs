//! Which Explorer windows matter, and what happened to them.

use std::collections::HashSet;
use std::fmt;

/// A window's number. Windows reuses these after a window closes.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct WindowId(pub isize);

/// The place an Explorer window shows.
#[derive(Clone, PartialEq, Eq)]
pub struct Location {
    /// Windows' full name for it: a path, or `::{…}` for places like This PC.
    pub parsing_name: String,
    /// The name people see.
    pub display_name: String,
}

/// Hides the names, so a folder can't end up in a log by accident.
impl fmt::Debug for Location {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Location(hidden)")
    }
}

/// Control Panel's two layouts. They use Explorer's window but aren't folders.
const CONTROL_PANEL: [&str; 2] = [
    "::{26EE0668-A00A-44D7-9371-BEB064C98683}",
    "::{21EC2020-3AEA-1069-A2DD-08002B30309D}",
];

impl Location {
    #[must_use]
    pub fn is_folder(&self) -> bool {
        let name = self.parsing_name.to_ascii_uppercase();
        !CONTROL_PANEL.iter().any(|panel| name.contains(panel))
    }

    /// Whether its full name is enough to open it again: a path, or a place like This PC. A search isn't.
    #[must_use]
    pub fn can_reopen(&self) -> bool {
        let name = &self.parsing_name;
        let drive =
            matches!(name.as_bytes(), [letter, b':', b'\\', ..] if letter.is_ascii_alphabetic());
        self.is_folder() && (drive || name.starts_with(r"\\") || name.starts_with("::{"))
    }
}

/// What Windows reported about some window, on any program.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Signal {
    Shown,
    Destroyed,
    Moved,
    Renamed,
    /// Got the focus.
    Focused,
    /// The mouse button went down or up on its ×.
    OnCross,
    /// It went down on its ×, and up somewhere else.
    BesideCross,
}

/// What it means for an Explorer window.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Change {
    Opened,
    Closed,
    /// Moved, resized, minimized or restored.
    Moved,
    /// The title changed, so it probably shows another folder now.
    Renamed,
    /// Got the focus, for example through Alt+Tab.
    Focused,
}

/// Remembers which windows are Explorer's, because a closed window can't be asked any more.
#[derive(Debug, Default)]
pub struct Tracker {
    known: HashSet<WindowId>,
}

impl Tracker {
    /// Starts with windows that were already open.
    #[must_use]
    pub fn new(open: impl IntoIterator<Item = WindowId>) -> Self {
        Self {
            known: open.into_iter().collect(),
        }
    }

    /// Adds windows that were found in another way, so their closing is noticed.
    pub fn learn(&mut self, open: impl IntoIterator<Item = WindowId>) {
        self.known.extend(open);
    }

    /// `is_explorer` is only asked about windows not seen before.
    pub fn handle(
        &mut self,
        window: WindowId,
        signal: Signal,
        is_explorer: impl FnOnce() -> bool,
    ) -> Option<Change> {
        let known = self.known.contains(&window);
        match signal {
            Signal::Shown if !known && is_explorer() => {
                self.known.insert(window);
                Some(Change::Opened)
            }
            Signal::Destroyed => self.known.remove(&window).then_some(Change::Closed),
            Signal::Moved if known => Some(Change::Moved),
            Signal::Renamed if known => Some(Change::Renamed),
            Signal::Focused if known => Some(Change::Focused),
            _ => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const WINDOW: WindowId = WindowId(7);

    fn at(parsing_name: &str) -> Location {
        Location {
            parsing_name: parsing_name.into(),
            display_name: "Secret".into(),
        }
    }

    #[test]
    fn folders_and_places_like_this_pc_are_folders() {
        for name in [
            r"D:\Photos",
            r"\\server\share",
            "::{20D04FE0-3AEA-1069-A2D8-08002B30309D}",
        ] {
            assert!(at(name).is_folder(), "{name}");
        }
    }

    #[test]
    fn control_panel_pages_are_not_folders() {
        for name in [
            "::{26EE0668-A00A-44D7-9371-BEB064C98683}",
            r"::{26ee0668-a00a-44d7-9371-beb064c98683}\0\::{7B81BE6A-CE2B-4676-A29E-EB907A5126C5}",
            "::{21EC2020-3AEA-1069-A2DD-08002B30309D}",
        ] {
            assert!(!at(name).is_folder(), "{name}");
        }
    }

    #[test]
    fn folders_and_places_can_be_opened_again() {
        for (name, can) in [
            (r"D:\Photos", true),
            (r"D:\", true),
            (r"\\server\share", true),
            ("::{20D04FE0-3AEA-1069-A2D8-08002B30309D}", true),
            ("::{26EE0668-A00A-44D7-9371-BEB064C98683}", false),
            ("search-ms:displayname=x", false),
            ("https://example.com", false),
            ("program.exe", false),
            ("", false),
        ] {
            assert_eq!(at(name).can_reopen(), can, "{name}");
        }
    }

    #[test]
    fn debug_output_hides_folder_names() {
        let text = format!("{:?}", at(r"D:\Photos"));
        assert!(
            !text.contains("Photos") && !text.contains("Secret"),
            "{text}"
        );
    }

    #[test]
    fn a_new_explorer_window_is_opened_once() {
        let mut tracker = Tracker::default();
        assert_eq!(
            tracker.handle(WINDOW, Signal::Shown, || true),
            Some(Change::Opened)
        );
        assert_eq!(tracker.handle(WINDOW, Signal::Shown, || true), None);
    }

    #[test]
    fn other_programs_are_ignored() {
        let mut tracker = Tracker::default();
        for signal in [
            Signal::Shown,
            Signal::Moved,
            Signal::Renamed,
            Signal::Destroyed,
        ] {
            assert_eq!(tracker.handle(WINDOW, signal, || false), None);
        }
    }

    #[test]
    fn a_window_counts_only_once_it_is_shown() {
        let mut tracker = Tracker::default();
        assert_eq!(tracker.handle(WINDOW, Signal::Moved, || true), None);
        assert_eq!(
            tracker.handle(WINDOW, Signal::Shown, || true),
            Some(Change::Opened)
        );
    }

    #[test]
    fn known_windows_report_moves_renames_and_closing() {
        let mut tracker = Tracker::new([WINDOW]);
        let unasked = || panic!("a known window needs no check");
        assert_eq!(
            tracker.handle(WINDOW, Signal::Focused, unasked),
            Some(Change::Focused)
        );
        assert_eq!(
            tracker.handle(WINDOW, Signal::Moved, unasked),
            Some(Change::Moved)
        );
        assert_eq!(
            tracker.handle(WINDOW, Signal::Renamed, unasked),
            Some(Change::Renamed)
        );
        assert_eq!(
            tracker.handle(WINDOW, Signal::Destroyed, unasked),
            Some(Change::Closed)
        );
    }

    #[test]
    fn a_reused_window_number_is_checked_again() {
        let mut tracker = Tracker::new([WINDOW]);
        tracker.handle(WINDOW, Signal::Destroyed, || true);
        assert_eq!(tracker.handle(WINDOW, Signal::Moved, || true), None);
        assert_eq!(tracker.handle(WINDOW, Signal::Shown, || false), None);
    }

    #[test]
    fn a_learned_window_reports_that_it_closed() {
        let mut tracker = Tracker::default();
        let window = WindowId(9);
        assert_eq!(tracker.handle(window, Signal::Destroyed, || true), None);
        tracker.learn([window]);
        assert_eq!(
            tracker.handle(window, Signal::Destroyed, || false),
            Some(Change::Closed)
        );
    }
}
