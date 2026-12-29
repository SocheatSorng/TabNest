//! Remembers where closed tabs were, so that Ctrl+Shift+T can bring them back. Kept in memory only.

use crate::explorer::{Location, WindowId};
use std::collections::HashMap;
use std::time::{Duration, Instant};

/// How many times something closed that can be undone. All tabs of one window count once.
const KEPT: usize = 20;

/// How long the tabs of one window may take to close after a click on its ×. One that takes longer asked
/// something first, and counts on its own.
const TOGETHER: Duration = Duration::from_secs(3);

/// Tabs that closed at once.
#[derive(Debug)]
struct Batch {
    /// The tabs that were in the window, in their order, while they may still close.
    tabs: Vec<WindowId>,
    since: Instant,
    /// Where they were, and at which position.
    places: Vec<(usize, Location)>,
}

#[derive(Debug, Default)]
pub struct Reopen {
    /// Where the open tabs are. A closed window can't be asked any more.
    open: HashMap<WindowId, Location>,
    closed: Vec<Batch>,
}

impl Reopen {
    /// A tab shows this now.
    pub fn learn(&mut self, tab: WindowId, place: Location) {
        if place.can_reopen() {
            self.open.insert(tab, place);
        } else {
            self.open.remove(&tab);
        }
    }

    /// A window that isn't a tab has closed. Windows may use its number again.
    pub fn forget(&mut self, window: WindowId) {
        self.open.remove(&window);
    }

    /// These tabs of one window are about to close together.
    pub fn close_together(&mut self, tabs: &[WindowId], now: Instant) {
        self.closed.push(Batch {
            tabs: tabs.to_vec(),
            since: now,
            places: Vec::new(),
        });
        self.trim();
    }

    /// A tab has closed.
    pub fn closed(&mut self, tab: WindowId, now: Instant) {
        let Some(place) = self.open.remove(&tab) else {
            return;
        };
        let batch = self.closed.iter_mut().rev().find_map(|batch| {
            let recent = now.duration_since(batch.since) < TOGETHER;
            let at = batch.tabs.iter().position(|t| *t == tab)?;
            recent.then_some((batch, at))
        });
        if let Some((batch, at)) = batch {
            batch.places.push((at, place));
            batch.places.sort_by_key(|(at, _)| *at);
            return;
        }
        self.closed.push(Batch {
            tabs: Vec::new(),
            since: now,
            places: vec![(0, place)],
        });
        self.trim();
    }

    /// Where the tabs were that closed last, in their order. Empty if there is nothing left.
    pub fn take_last(&mut self) -> Vec<Location> {
        while let Some(batch) = self.closed.pop() {
            if !batch.places.is_empty() {
                return batch.places.into_iter().map(|(_, place)| place).collect();
            }
        }
        Vec::new()
    }

    fn trim(&mut self) {
        let extra = self.closed.len().saturating_sub(KEPT);
        self.closed.drain(..extra);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(name: &str) -> Location {
        Location {
            parsing_name: name.into(),
            display_name: String::new(),
        }
    }

    fn with_tabs(count: isize) -> Reopen {
        let mut reopen = Reopen::default();
        for n in 1..=count {
            reopen.learn(WindowId(n), at(&format!(r"D:\{n}")));
        }
        reopen
    }

    fn last(reopen: &mut Reopen) -> Vec<String> {
        let places = reopen.take_last().into_iter();
        places.map(|place| place.parsing_name).collect()
    }

    #[test]
    fn the_last_closed_tab_comes_back_first() {
        let now = Instant::now();
        let mut reopen = with_tabs(3);
        reopen.closed(WindowId(1), now);
        reopen.closed(WindowId(3), now);
        assert_eq!(last(&mut reopen), [r"D:\3"]);
        assert_eq!(last(&mut reopen), [r"D:\1"]);
        assert_eq!(reopen.take_last().len(), 0, "the second is still open");
    }

    #[test]
    fn tabs_that_closed_together_come_back_together_in_their_order() {
        let now = Instant::now();
        let mut reopen = with_tabs(4);
        reopen.closed(WindowId(4), now);
        reopen.close_together(&[2, 3, 1].map(WindowId), now);
        for n in [1, 2, 3] {
            reopen.closed(WindowId(n), now + Duration::from_millis(400));
        }
        assert_eq!(last(&mut reopen), [r"D:\2", r"D:\3", r"D:\1"]);
        assert_eq!(last(&mut reopen), [r"D:\4"]);
    }

    #[test]
    fn a_tab_that_stayed_open_is_not_brought_back() {
        let now = Instant::now();
        let mut reopen = with_tabs(2);
        reopen.close_together(&[WindowId(1), WindowId(2)], now);
        reopen.closed(WindowId(1), now);
        // The second asked something first, and closes much later.
        assert_eq!(last(&mut reopen), [r"D:\1"]);
        reopen.closed(WindowId(2), now + TOGETHER);
        assert_eq!(last(&mut reopen), [r"D:\2"]);
    }

    #[test]
    fn a_tab_comes_back_where_it_was_last() {
        let now = Instant::now();
        let mut reopen = with_tabs(1);
        reopen.learn(WindowId(1), at(r"D:\1\inner"));
        reopen.closed(WindowId(1), now);
        assert_eq!(last(&mut reopen), [r"D:\1\inner"]);
        // Windows uses the number again for a window that nothing is known about.
        reopen.closed(WindowId(1), now);
        assert_eq!(reopen.take_last().len(), 0);
    }

    #[test]
    fn places_that_cannot_be_opened_are_left_out() {
        let now = Instant::now();
        let mut reopen = with_tabs(2);
        reopen.closed(WindowId(2), now);
        reopen.learn(WindowId(1), at("search-ms:query=secret"));
        reopen.closed(WindowId(1), now);
        reopen.close_together(&[WindowId(9)], now);
        reopen.closed(WindowId(9), now);
        assert_eq!(last(&mut reopen), [r"D:\2"]);
    }

    #[test]
    fn a_window_closed_during_a_pause_is_forgotten() {
        let mut reopen = with_tabs(1);
        reopen.forget(WindowId(1));
        reopen.closed(WindowId(1), Instant::now());
        assert_eq!(reopen.take_last().len(), 0);
    }

    #[test]
    fn only_the_latest_are_kept() {
        let now = Instant::now();
        let mut reopen = with_tabs(30);
        for n in 1..=30 {
            reopen.closed(WindowId(n), now);
        }
        let count = std::iter::from_fn(|| Some(last(&mut reopen)).filter(|l| !l.is_empty()));
        assert_eq!(count.count(), KEPT);
    }

    #[test]
    fn debug_output_hides_folder_names() {
        let mut reopen = with_tabs(2);
        reopen.closed(WindowId(1), Instant::now());
        assert!(!format!("{reopen:?}").contains("D:"));
    }
}
