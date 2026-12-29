//! Tells a click on a window's own × from every other way that a window closes.

use crate::explorer::WindowId;
use std::time::{Duration, Instant};

/// How long a window may take to close after the click. It may still be busy, or ask something first.
const CLOSING: Duration = Duration::from_secs(3);

/// The last window whose × was pressed.
#[derive(Debug, Default)]
pub struct Cross {
    pressed: Option<(WindowId, Instant)>,
}

impl Cross {
    pub fn press(&mut self, window: WindowId, now: Instant) {
        self.pressed = Some((window, now));
    }

    /// The window is about to close for another reason, so an earlier press no longer counts.
    pub fn forget(&mut self, window: WindowId) {
        self.pressed.take_if(|(pressed, _)| *pressed == window);
    }

    /// Whether a window that is closing now does so because its × was clicked. Each press counts once.
    pub fn closed(&mut self, window: WindowId, now: Instant) -> bool {
        self.pressed
            .take_if(|(pressed, _)| *pressed == window)
            .is_some_and(|(_, when)| now.duration_since(when) < CLOSING)
    }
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
