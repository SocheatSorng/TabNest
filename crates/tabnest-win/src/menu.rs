//! The strip's right-click menu.

use crate::strip::Ask;
use tabnest_core::explorer::WindowId;
use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
use windows::Win32::UI::WindowsAndMessaging::{
    AppendMenuW, CreatePopupMenu, DestroyMenu, GetForegroundWindow, MF_SEPARATOR, MF_STRING,
    PostMessageW, SetForegroundWindow, TPM_NONOTIFY, TPM_RETURNCMD, TrackPopupMenuEx, WM_NULL,
};
use windows::core::{PCWSTR, w};

/// What the menu offers for a tab, or for the rest of the strip. `None` is a line between items. A tab
/// that is `alone` already has a window of its own.
fn items(tab: Option<WindowId>, alone: bool) -> Vec<Option<(PCWSTR, Ask)>> {
    let mut items = Vec::new();
    if let Some(tab) = tab {
        items.push(Some((w!("&Close"), Ask::Close(tab))));
        if !alone {
            items.push(Some((w!("&Move to its own window"), Ask::MoveOut(tab))));
        }
        items.push(None);
    }
    items.push(Some((w!("&Quit TabNest"), Ask::Stop)));
    items
}

/// Shows the menu at a point on the screen and waits for a choice. `None` if there was none.
///
/// Windows only closes a menu on a click elsewhere if its window has the focus. So the strip takes
/// it, and gives it back afterwards. Not for a tab that moves out, which gets the focus itself: two
/// requests right after each other can overtake one another.
pub(crate) fn choose(
    strip: HWND,
    tab: Option<WindowId>,
    alone: bool,
    x: i32,
    y: i32,
) -> Option<Ask> {
    let items = items(tab, alone);
    // SAFETY: takes nothing. The menu is destroyed once below.
    let menu = unsafe { CreatePopupMenu() }.ok()?;
    for (number, item) in (1..).zip(&items) {
        let (kind, text) = match item {
            Some((text, _)) => (MF_STRING, *text),
            None => (MF_SEPARATOR, PCWSTR::null()),
        };
        // SAFETY: our own live menu, and fixed text or none.
        let _ = unsafe { AppendMenuW(menu, kind, number, text) };
    }
    // SAFETY: takes nothing.
    let before = unsafe { GetForegroundWindow() };
    // SAFETY: our own live window.
    let _ = unsafe { SetForegroundWindow(strip) };
    let flags = (TPM_RETURNCMD | TPM_NONOTIFY).0;
    // SAFETY: our own live menu and window. It calls the strip's `on_message` until it closes, so
    // nothing may be borrowed here.
    let chosen = unsafe { TrackPopupMenuEx(menu, flags, x, y, strip, None) }.0;
    // SAFETY: a message without content, which Windows' documentation asks for after a menu.
    let _ = unsafe { PostMessageW(Some(strip), WM_NULL, WPARAM(0), LPARAM(0)) };
    // SAFETY: made above, and not used again.
    let _ = unsafe { DestroyMenu(menu) };
    let index = usize::try_from(chosen).ok().and_then(|n| n.checked_sub(1));
    let ask = index
        .and_then(|i| items.get(i).copied().flatten())
        .map(|(_, ask)| ask);
    // SAFETY: takes nothing.
    let ours = unsafe { GetForegroundWindow() } == strip;
    if ours && !matches!(ask, Some(Ask::MoveOut(_))) {
        // SAFETY: takes a plain window number. A stale one fails harmlessly.
        let _ = unsafe { SetForegroundWindow(before) };
    }
    ask
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_tabs_menu_acts_on_that_tab_only() {
        let tab = WindowId(5);
        let asks = |tab, alone| -> Vec<Ask> {
            items(tab, alone)
                .into_iter()
                .flatten()
                .map(|i| i.1)
                .collect()
        };
        assert_eq!(
            asks(Some(tab), false),
            [Ask::Close(tab), Ask::MoveOut(tab), Ask::Stop]
        );
        assert_eq!(asks(Some(tab), true), [Ask::Close(tab), Ask::Stop]);
        assert_eq!(asks(None, false), [Ask::Stop]);
    }
}
