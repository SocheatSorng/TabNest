//! Tells a click on a window's own × from every other way that a window closes.

use crate::explorer::WindowId;
use std::time::{Duration, Instant};

/// How long a window may take to close after the click. It may still be busy, or ask something first.
const CLOSING: Duration = Duration::from_secs(3);
/// The same if the button was let go beside the ×, which cancels the click. The pointer is read a moment
/// late, so after a real click it may have moved on already.
const LET_GO: Duration = Duration::from_secs(1);

/// The last window whose × was pressed.
#[derive(Debug, Default)]
pub struct Cross {
    /// And until when a closing counts as its doing.
    pressed: Option<(WindowId, Instant)>,
}

impl Cross {
    pub fn press(&mut self, window: WindowId, now: Instant) {
        self.pressed = Some((window, now + CLOSING));
    }

    /// The button was let go, and the pointer isn't on the × any more.
    pub fn let_go_beside(&mut self, window: WindowId, now: Instant) {
        if let Some((pressed, until)) = &mut self.pressed
            && *pressed == window
        {
            *until = (*until).min(now + LET_GO);
        }
    }

    /// The window is about to close for another reason, so an earlier press no longer counts.
    pub fn forget(&mut self, window: WindowId) {
        self.pressed.take_if(|(pressed, _)| *pressed == window);
    }

    /// Whether a window that is closing now does so because its × was clicked. Each press counts once.
    pub fn closed(&mut self, window: WindowId, now: Instant) -> bool {
        self.pressed
            .take_if(|(pressed, _)| *pressed == window)
            .is_some_and(|(_, until)| now < until)
    }
}

/// Which tabs close too after a click on the × of `clicked`. `unknown` are new windows that haven't said yet
/// what they show. One of them may be no folder at all, and then it has nothing to do with the others.
#[must_use]
pub fn closing_too(clicked: WindowId, tabs: &[WindowId], unknown: &[WindowId]) -> Vec<WindowId> {
    if unknown.contains(&clicked) {
        return Vec::new();
    }
    let others = tabs.iter().copied();
    others
        .filter(|tab| *tab != clicked && !unknown.contains(tab))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    const A: WindowId = WindowId(1);
    const B: WindowId = WindowId(2);

    #[test]
    fn only_the_pressed_window_counts_and_only_once() {
        let now = Instant::now();
        let mut cross = Cross::default();
        assert!(!cross.closed(A, now), "nothing was pressed");
        cross.press(A, now);
        assert!(!cross.closed(B, now), "another window closed");
        assert!(cross.closed(A, now + Duration::from_millis(500)));
        assert!(!cross.closed(A, now), "the number is used again");
    }

    /// Press, change your mind, let go beside it, and then close only this tab with Alt+F4.
    #[test]
    fn a_cancelled_press_soon_stops_counting() {
        let now = Instant::now();
        let mut cross = Cross::default();
        cross.press(A, now);
        cross.let_go_beside(A, now);
        assert!(!cross.closed(A, now + LET_GO), "it was cancelled");
        // After a real click the pointer may already have moved on.
        cross.press(A, now);
        cross.let_go_beside(A, now);
        assert!(cross.closed(A, now + Duration::from_millis(500)));
        // Another window's button says nothing about this one, and nothing makes it count for longer.
        cross.press(A, now);
        cross.let_go_beside(B, now);
        assert!(cross.closed(A, now + LET_GO));
        cross.press(A, now);
        cross.let_go_beside(A, now + CLOSING);
        assert!(!cross.closed(A, now + CLOSING));
    }

    #[test]
    fn a_window_that_may_be_no_folder_closes_alone() {
        let tabs = [1, 2, 3].map(WindowId);
        assert_eq!(closing_too(A, &tabs, &[]), [B, WindowId(3)]);
        assert_eq!(closing_too(A, &tabs, &[A]), []);
        assert_eq!(closing_too(A, &tabs, &[WindowId(3)]), [B]);
    }

    #[test]
    fn a_press_that_closed_nothing_is_forgotten() {
        let now = Instant::now();
        let mut cross = Cross::default();
        cross.press(A, now);
        assert!(!cross.closed(A, now + CLOSING), "long ago");
        cross.press(A, now);
        cross.forget(B);
        assert!(cross.closed(A, now));
        cross.press(A, now);
        cross.forget(A);
        assert!(!cross.closed(A, now), "Ctrl+W closed it");
    }
}
