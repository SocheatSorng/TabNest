//! One tab strip's tabs: their order, and which one is active.

use crate::explorer::WindowId;

/// Has an active tab whenever it has any tab.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Group {
    tabs: Vec<WindowId>,
    active: Option<WindowId>,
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

/// Which tab a shortcut asks for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Pick {
    /// To the right, and from the last tab back to the first.
    Next,
    Previous,
    /// Counted from 0.
    Nth(usize),
    Last,
}

impl Group {
    /// The first window is active.
    #[must_use]
    pub fn new(windows: &[WindowId]) -> Self {
        let mut group = Self::default();
        for window in windows {
            if !group.contains(*window) {
                group.tabs.push(*window);
            }
        }
        group.active = group.tabs.first().copied();
        group
    }

    #[must_use]
    pub fn tabs(&self) -> &[WindowId] {
        &self.tabs
    }

    #[must_use]
    pub fn active(&self) -> Option<WindowId> {
        self.active
    }

    #[must_use]
    pub fn contains(&self, window: WindowId) -> bool {
        self.tabs.contains(&window)
    }

    /// Every tab but the active one.
    pub fn others(&self) -> impl Iterator<Item = WindowId> + '_ {
        let others = self.tabs.iter().copied();
        others.filter(|w| Some(*w) != self.active)
    }

    /// Returns whether the active tab changed.
    pub fn activate(&mut self, window: WindowId) -> bool {
        let changed = self.contains(window) && Some(window) != self.active;
        if changed {
            self.active = Some(window);
        }
        changed
    }

    /// Adds a tab at the end and makes it active, like a folder opened in Windows 11.
    pub fn open(&mut self, window: WindowId) {
        if !self.contains(window) {
            self.tabs.push(window);
        }
        self.active = Some(window);
    }

    /// The tab a shortcut asks for. `None` if there is no such tab.
    #[must_use]
    pub fn pick(&self, pick: Pick) -> Option<WindowId> {
        let count = self.tabs.len();
        let now = self.tabs.iter().position(|w| Some(*w) == self.active)?;
        let index = match pick {
            Pick::Next => (now + 1) % count,
            Pick::Previous => (now + count - 1) % count,
            Pick::Nth(index) => index,
            Pick::Last => count - 1,
        };
        self.tabs.get(index).copied()
    }

    /// The tab that takes over if the active one closes.
    #[must_use]
    pub fn successor(&self) -> Option<WindowId> {
        match self.clone().close(self.active?) {
            Closed::Next(next) => Some(next),
            Closed::Quiet | Closed::Last => None,
        }
    }

    /// Removes a tab. If it was active, the one to its right takes over, or else the last one.
    pub fn close(&mut self, window: WindowId) -> Closed {
        let Some(index) = self.tabs.iter().position(|w| *w == window) else {
            return Closed::Quiet;
        };
        self.tabs.remove(index);
        let Some(next) = self.tabs.get(index).or(self.tabs.last()).copied() else {
            self.active = None;
            return Closed::Last;
        };
        if Some(window) != self.active {
            return Closed::Quiet;
        }
        self.active = Some(next);
        Closed::Next(next)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const A: WindowId = WindowId(1);
    const B: WindowId = WindowId(2);
    const C: WindowId = WindowId(3);

    fn group(active: WindowId) -> Group {
        let mut group = Group::new(&[A, B, C]);
        group.activate(active);
        group
    }

    #[test]
    fn a_group_ignores_repeats_and_may_be_empty() {
        assert_eq!(Group::new(&[A, A, B]).tabs(), [A, B]);
        let empty = Group::new(&[]);
        assert_eq!((empty.active(), empty.pick(Pick::Next)), (None, None));
    }

    #[test]
    fn only_another_tab_of_the_group_can_take_over() {
        let mut group = group(A);
        assert!(!group.activate(A));
        assert!(!group.activate(WindowId(9)));
        assert!(group.activate(C));
        assert_eq!(group.active(), Some(C));
        assert_eq!(group.others().collect::<Vec<_>>(), [A, B]);
    }

    #[test]
    fn an_opened_folder_becomes_the_last_and_active_tab() {
        let mut group = Group::new(&[A, B]);
        group.open(C);
        assert_eq!(
            (group.tabs(), group.active()),
            ([A, B, C].as_slice(), Some(C))
        );
        group.open(A);
        assert_eq!(
            (group.tabs(), group.active()),
            ([A, B, C].as_slice(), Some(A))
        );
    }

    #[test]
    fn shortcuts_go_round_and_find_tabs_by_number() {
        for (from, next, previous) in [(A, B, C), (B, C, A), (C, A, B)] {
            assert_eq!(group(from).pick(Pick::Next), Some(next));
            assert_eq!(group(from).pick(Pick::Previous), Some(previous));
        }
        assert_eq!(group(A).pick(Pick::Nth(1)), Some(B));
        assert_eq!(group(A).pick(Pick::Nth(3)), None);
        assert_eq!(group(A).pick(Pick::Last), Some(C));
    }

    #[test]
    fn closing_the_active_tab_shows_its_right_neighbour() {
        for (active, next) in [(A, B), (B, C), (C, B)] {
            assert_eq!(group(active).successor(), Some(next));
        }
        assert_eq!(Group::new(&[A]).successor(), None);
        assert_eq!(group(A).close(A), Closed::Next(B));
        assert_eq!(group(B).close(B), Closed::Next(C));
        assert_eq!(group(C).close(C), Closed::Next(B));
    }

    #[test]
    fn closing_another_tab_keeps_the_active_one() {
        let mut group = group(B);
        assert_eq!(group.close(A), Closed::Quiet);
        assert_eq!(group.close(WindowId(9)), Closed::Quiet);
        assert_eq!((group.active(), group.tabs()), (Some(B), [B, C].as_slice()));
    }

    #[test]
    fn a_group_can_start_again_after_its_last_tab() {
        let mut group = Group::new(&[A]);
        assert_eq!(group.close(A), Closed::Last);
        assert_eq!(group, Group::default());
        group.open(B);
        assert_eq!((group.tabs(), group.active()), ([B].as_slice(), Some(B)));
    }
}
