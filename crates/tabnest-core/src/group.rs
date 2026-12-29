//! One tab strip's tabs: their order, and which one is active.

use crate::explorer::WindowId;

/// Never empty: a group ends when its last tab closes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Group {
    tabs: Vec<WindowId>,
    active: WindowId,
}

/// What closing a tab leads to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Closed {
    /// The active tab stays the same.
    Quiet,
    /// The active tab closed, and this one takes over.
    Next(WindowId),
    /// That was the last tab.
    Last,
}

impl Group {
    /// The first window is active. `None` without any windows.
    #[must_use]
    pub fn new(windows: &[WindowId]) -> Option<Self> {
        let mut tabs: Vec<WindowId> = Vec::new();
        for window in windows {
            if !tabs.contains(window) {
                tabs.push(*window);
            }
        }
        let active = *tabs.first()?;
        Some(Self { tabs, active })
    }

    #[must_use]
    pub fn tabs(&self) -> &[WindowId] {
        &self.tabs
    }

    #[must_use]
    pub fn active(&self) -> WindowId {
        self.active
    }

    #[must_use]
    pub fn contains(&self, window: WindowId) -> bool {
        self.tabs.contains(&window)
    }

    /// Every tab but the active one.
    pub fn others(&self) -> impl Iterator<Item = WindowId> + '_ {
        self.tabs.iter().copied().filter(|w| *w != self.active)
    }

    /// Returns whether the active tab changed.
    pub fn activate(&mut self, window: WindowId) -> bool {
        let changed = self.contains(window) && window != self.active;
        if changed {
            self.active = window;
        }
        changed
    }

    /// Adds a tab at the end and makes it active, like a folder opened in Windows 11.
    pub fn open(&mut self, window: WindowId) {
        if !self.contains(window) {
            self.tabs.push(window);
        }
        self.active = window;
    }

    /// Removes a tab. If it was active, the one to its right takes over, or else the last one.
    pub fn close(&mut self, window: WindowId) -> Closed {
        let Some(index) = self.tabs.iter().position(|w| *w == window) else {
            return Closed::Quiet;
        };
        self.tabs.remove(index);
        let Some(next) = self.tabs.get(index).or(self.tabs.last()) else {
            return Closed::Last;
        };
        if window != self.active {
            return Closed::Quiet;
        }
        self.active = *next;
        Closed::Next(*next)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const A: WindowId = WindowId(1);
    const B: WindowId = WindowId(2);
    const C: WindowId = WindowId(3);

    fn group(active: WindowId) -> Group {
        let mut group = Group::new(&[A, B, C]).unwrap();
        group.activate(active);
        group
    }

    #[test]
    fn a_group_needs_a_window_and_ignores_repeats() {
        assert_eq!(Group::new(&[]), None);
        assert_eq!(Group::new(&[A, A, B]).unwrap().tabs(), [A, B]);
    }

    #[test]
    fn only_another_tab_of_the_group_can_take_over() {
        let mut group = group(A);
        assert!(!group.activate(A));
        assert!(!group.activate(WindowId(9)));
        assert!(group.activate(C));
        assert_eq!(group.active(), C);
        assert_eq!(group.others().collect::<Vec<_>>(), [A, B]);
    }

    #[test]
    fn an_opened_folder_becomes_the_last_and_active_tab() {
        let mut group = Group::new(&[A, B]).unwrap();
        group.open(C);
        assert_eq!((group.tabs(), group.active()), ([A, B, C].as_slice(), C));
        group.open(A);
        assert_eq!((group.tabs(), group.active()), ([A, B, C].as_slice(), A));
    }

    #[test]
    fn closing_the_active_tab_shows_its_right_neighbour() {
        assert_eq!(group(A).close(A), Closed::Next(B));
        assert_eq!(group(B).close(B), Closed::Next(C));
        assert_eq!(group(C).close(C), Closed::Next(B));
    }

    #[test]
    fn closing_another_tab_keeps_the_active_one() {
        let mut group = group(B);
        assert_eq!(group.close(A), Closed::Quiet);
        assert_eq!(group.close(WindowId(9)), Closed::Quiet);
        assert_eq!((group.active(), group.tabs()), (B, [B, C].as_slice()));
    }

    #[test]
    fn closing_the_last_tab_ends_the_group() {
        let mut group = Group::new(&[A]).unwrap();
        assert_eq!(group.close(A), Closed::Last);
    }
}
