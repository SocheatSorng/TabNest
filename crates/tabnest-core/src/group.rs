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

    /// Adds a tab in front of the one at `index`, or at the end, and makes it active.
    pub fn insert(&mut self, window: WindowId, index: usize) {
        if !self.contains(window) {
            self.tabs.insert(index.min(self.tabs.len()), window);
        }
        self.active = Some(window);
    }

    /// Whether dropping a tab in front of the one at `index` would change anything.
    #[must_use]
    pub fn would_shift(&self, window: WindowId, index: usize) -> bool {
        let now = self.tabs.iter().position(|w| *w == window);
        now.is_some_and(|now| index != now && index != now + 1)
    }

    /// Moves a tab in front of the one that is at `index` now, or to the end. The active tab stays
    /// active.
    pub fn shift(&mut self, window: WindowId, index: usize) {
        let Some(now) = self.tabs.iter().position(|w| *w == window) else {
            return;
        };
        self.tabs.remove(now);
        // Everything to its right has just moved up by one.
        let index = if index > now { index - 1 } else { index };
        self.tabs.insert(index.min(self.tabs.len()), window);
    }

    /// Moves a tab to another group, in front of the tab at `index` there. Returns what that means
    /// for this group. In one step, so a window is never in both groups or in neither.
    pub fn hand_over(&mut self, window: WindowId, to: &mut Self, index: usize) -> Closed {
        if !self.contains(window) || to.contains(window) {
            return Closed::Quiet;
        }
        to.insert(window, index);
        self.close(window)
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
    fn a_dragged_tab_lands_in_front_of_the_chosen_one() {
        for (window, index, wanted) in [
            (A, 0, [A, B, C]),
            (A, 1, [A, B, C]),
            (A, 2, [B, A, C]),
            (A, 3, [B, C, A]),
            (A, 99, [B, C, A]),
            (B, 0, [B, A, C]),
            (B, 3, [A, C, B]),
            (C, 0, [C, A, B]),
            (C, 1, [A, C, B]),
            (C, 2, [A, B, C]),
        ] {
            let mut group = group(B);
            let changes = group.would_shift(window, index);
            group.shift(window, index);
            assert_eq!(group.tabs(), wanted, "{window:?} to {index}");
            assert_eq!(changes || index == 99, wanted != [A, B, C]);
            assert_eq!(group.active(), Some(B));
        }
    }

    /// Every way to make three moves between three groups, checked after each one.
    #[test]
    fn a_window_is_always_in_exactly_one_group() {
        let windows = [A, B, C];
        for mut plan in 0..36_usize.pow(3) {
            let mut groups = [Group::new(&windows), Group::default(), Group::default()];
            for _ in 0..3 {
                let (window, to, index) = (windows[plan % 3], plan / 3 % 3, plan / 9 % 4);
                plan /= 36;
                let from = groups.iter().position(|g| g.contains(window)).unwrap();
                if from == to {
                    groups[to].shift(window, index);
                } else {
                    let [from, to] = groups.get_disjoint_mut([from, to]).unwrap();
                    let was_active = from.active() == Some(window);
                    let closed = from.hand_over(window, to, index);
                    assert_eq!(to.active(), Some(window));
                    match closed {
                        Closed::Last => assert_eq!(*from, Group::default()),
                        Closed::Next(next) => {
                            assert!(was_active);
                            assert_eq!(from.active(), Some(next));
                        }
                        Closed::Quiet => assert!(!was_active),
                    }
                }
                for window in windows {
                    let homes = groups
                        .iter()
                        .map(|g| g.tabs().iter().filter(|w| **w == window));
                    assert_eq!(homes.map(Iterator::count).sum::<usize>(), 1);
                }
                for group in &groups {
                    assert_eq!(group.active().is_none(), group.tabs().is_empty());
                    assert!(group.active().is_none_or(|w| group.contains(w)));
                }
            }
        }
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
