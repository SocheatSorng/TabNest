//! The tab shortcuts. They are claimed only while a tab has the focus, and there is no keyboard hook,
//! so `TabNest` never sees any other key.

use crate::strip::Ask;
use tabnest_core::explorer::WindowId;
use tabnest_core::group::Pick;
use windows::Win32::Foundation::HWND;
use windows::Win32::UI::Input::KeyboardAndMouse::{
    HOT_KEY_MODIFIERS, MOD_CONTROL, MOD_NOREPEAT, MOD_SHIFT, RegisterHotKey, UnregisterHotKey,
    VK_ESCAPE,
};

const TAB: u32 = 0x09;
const DIGIT_1: u32 = 0x31;
const DIGIT_9: u32 = 0x39;
const T: u32 = 0x54;
const W: u32 = 0x57;

/// `front` is the tab that has the focus. Explorer has a Ctrl+W of its own, but after that one Windows
/// decides which tab comes next.
fn all(front: WindowId) -> Vec<(HOT_KEY_MODIFIERS, u32, Ask)> {
    let mut all = vec![
        (MOD_CONTROL, T, Ask::New),
        (MOD_CONTROL, W, Ask::Close(front)),
        (MOD_CONTROL | MOD_SHIFT, T, Ask::Reopen),
        (MOD_CONTROL, TAB, Ask::Pick(Pick::Next)),
        (MOD_CONTROL | MOD_SHIFT, TAB, Ask::Pick(Pick::Previous)),
        (MOD_CONTROL, DIGIT_9, Ask::Pick(Pick::Last)),
    ];
    let digits = (DIGIT_1..DIGIT_9).zip(0..);
    all.extend(digits.map(|(key, tab)| (MOD_CONTROL, key, Ask::Pick(Pick::Nth(tab)))));
    all
}

/// What the shortcut with this number asks for, pressed while the tab `front` had the focus.
pub(crate) fn asked(number: usize, front: WindowId) -> Option<Ask> {
    all(front).get(number).map(|(_, _, ask)| *ask)
}

/// The number of Esc, after those of all tab shortcuts.
pub(crate) const ESCAPE: usize = 100;

/// Claims Esc for a strip, only while one of its tabs is being dragged.
pub(crate) fn claim_escape(window: HWND, wanted: bool) {
    let number = i32::try_from(ESCAPE).unwrap_or_default();
    let _ = if wanted {
        // SAFETY: our own window on its own thread. Fails harmlessly if another program owns Esc.
        unsafe { RegisterHotKey(Some(window), number, MOD_NOREPEAT, u32::from(VK_ESCAPE.0)) }
    } else {
        // SAFETY: as above. Fails harmlessly if it wasn't claimed.
        unsafe { UnregisterHotKey(Some(window), number) }
    };
}

/// Sent to `window` while claimed.
pub(crate) struct Shortcuts {
    window: HWND,
    claimed: Vec<i32>,
}

impl Shortcuts {
    pub(crate) fn new(window: HWND) -> Self {
        Self {
            window,
            claimed: Vec::new(),
        }
    }

    /// Skips a shortcut that another program owns. The rest still work.
    pub(crate) fn claim(&mut self) {
        if !self.claimed.is_empty() {
            return;
        }
        for (number, (modifiers, key, _)) in (0..).zip(all(WindowId(0))) {
            let modifiers = modifiers | MOD_NOREPEAT;
            // SAFETY: our own window on its own thread, and plain values.
            if unsafe { RegisterHotKey(Some(self.window), number, modifiers, key) }.is_ok() {
                self.claimed.push(number);
            }
        }
    }

    pub(crate) fn release(&mut self) {
        for number in self.claimed.drain(..) {
            // SAFETY: gives back a shortcut that this thread claimed for this window.
            let _ = unsafe { UnregisterHotKey(Some(self.window), number) };
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_shortcut_is_different_and_needs_ctrl() {
        let front = WindowId(7);
        let all = all(front);
        assert_eq!(all.len(), 14);
        for (n, (modifiers, key, ask)) in all.iter().enumerate() {
            assert!(modifiers.contains(MOD_CONTROL));
            assert_eq!(asked(n, front), Some(*ask));
            let same = |(m, k, _): &&(HOT_KEY_MODIFIERS, u32, Ask)| (m, k) == (modifiers, key);
            assert_eq!(all.iter().filter(same).count(), 1);
        }
        assert_eq!(asked(all.len(), front), None);
    }
}
