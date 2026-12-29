//! Where the strip and its tabs go. Sizes are for a 100% display and scale with `dpi`.

use std::time::Duration;

/// A rectangle on the screen.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Area {
    pub left: i32,
    pub top: i32,
    pub width: i32,
    pub height: i32,
}

/// How a window is shown.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Shown {
    Normal,
    Maximized,
    Minimized,
}

/// How a window is shown, and where. For a maximized or minimized window, `area` is the place it
/// goes back to when it returns to its normal size.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Place {
    pub shown: Shown,
    pub area: Area,
}

/// The display's scale at 100%.
pub const NORMAL_DPI: i32 = 96;
/// How far a window that leaves the tabs must be from them, so both can be seen.
const APART: i32 = 40;

/// Where a tab goes when it gets its own window: where it was before it became a tab, but never
/// exactly on top of the others.
#[must_use]
pub fn own_place(before: Area, group: Area, dpi: i32) -> Area {
    let apart = scaled(APART, dpi);
    let near = |a: i32, b: i32| (a - b).abs() < apart;
    if !near(before.left, group.left) || !near(before.top, group.top) {
        return before;
    }
    Area {
        left: group.left + apart,
        top: group.top + apart,
        ..before
    }
}

/// Moves an area, and shrinks it if needed, so that all of it lies in `room`.
#[must_use]
pub fn fit(area: Area, room: Area) -> Area {
    let (width, height) = (area.width.min(room.width), area.height.min(room.height));
    Area {
        left: area.left.min(room.left + room.width - width).max(room.left),
        top: area.top.min(room.top + room.height - height).max(room.top),
        width,
        height,
    }
}

const WIDEST_TAB: i32 = 200;
/// The **+** button.
const PLUS: i32 = 30;
/// The × at a tab's right end.
const CROSS: i32 = 24;
/// Narrower tabs have a × only while they are active, so that a click on one can't close it by accident.
const WITH_CROSS: i32 = 72;
/// The active tab stays at least this wide, so its name can be read among many.
const ACTIVE_TAB: i32 = 100;
/// No tab shrinks below this to make room for the active one.
const NARROWEST_TAB: i32 = 8;
/// A tab that shows only an emoji. It has room for a ×, also while it has none, so that no tab moves when
/// another one becomes active.
const EMOJI_TAB: i32 = 52;
/// The toolbar starts at most this far after the icon.
const TOOLBAR_GAP: i32 = 24;
/// Title bar kept free so the window can still be dragged.
const DRAG_SPACE: i32 = 60;

/// Where a tab is drawn, from the strip's own left edge.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Tab {
    pub left: i32,
    pub width: i32,
    /// The left edge and width of the ×, from the tab's own left edge. `None` if tabs are too narrow.
    pub cross: Option<(i32, i32)>,
    /// The × is there only while the tab is active, so it can appear under the pointer. See `is_early`.
    pub comes_and_goes: bool,
}

/// What is at a point of the strip.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Spot {
    Tab(usize),
    /// The × of a tab.
    Cross(usize),
    Plus,
}

/// Where a title bar is free after its icon and the small toolbar beside it. `is_empty` says whether
/// nothing is at a distance from the window's left edge, or `None` if Explorer doesn't answer.
///
/// Headings like **Manage** over the picture tools come further to the right and don't count. The ribbon
/// tab below them does the same, and the strip has to stay in one place when the user switches tabs.
#[must_use]
pub fn after_toolbar(
    end: i32,
    dpi: i32,
    mut is_empty: impl FnMut(i32) -> Option<bool>,
) -> Option<i32> {
    const STEP: usize = 4;
    let mut next = |from: i32, wanted: bool| {
        for x in (from..end).step_by(STEP) {
            if is_empty(x)? == wanted {
                return Some(x);
            }
        }
        Some(end)
    };
    let after_icon = next(0, true)?;
    let toolbar = next(after_icon, false)?;
    let left = if toolbar - after_icon <= scaled(TOOLBAR_GAP, dpi) {
        next(toolbar, true)?
    } else {
        // The user has removed the buttons, or moved them below the ribbon.
        after_icon
    };
    (left < end).then_some(left)
}

/// Fits the tabs and the **+** into the free part of a title bar. `emoji` says for each tab whether it
/// shows only an emoji. `None` if there is no useful room.
#[must_use]
pub fn strip(free: Area, emoji: &[bool], dpi: i32) -> Option<Area> {
    let count = i32::try_from(emoji.len()).ok().filter(|c| *c > 0)?;
    let plus = scaled(PLUS, dpi);
    let room = free.width - scaled(DRAG_SPACE, dpi) - plus;
    let (short, named) = (short_tab(room, count, dpi), named(emoji));
    let all_short = short * (count - named);
    let tab = scaled(WIDEST_TAB, dpi).min((room - all_short) / named.max(1));
    (short > 0 && tab > 0 && free.height > 0).then_some(Area {
        width: tab * named + all_short + plus,
        ..free
    })
}

/// How many tabs show their name.
fn named(emoji: &[bool]) -> i32 {
    let count = emoji.iter().filter(|emoji| !**emoji).count();
    i32::try_from(count).unwrap_or(i32::MAX)
}

/// How wide the emoji tabs are. Never wider than the others.
fn short_tab(room: i32, count: i32, dpi: i32) -> i32 {
    scaled(EMOJI_TAB, dpi).min(room / count.max(1))
}

/// Where each tab goes. All with a name are equally wide, until that makes the active one too narrow to
/// read.
#[must_use]
pub fn tabs(strip_width: i32, emoji: &[bool], active: usize, dpi: i32) -> Vec<Tab> {
    let room = (strip_width - scaled(PLUS, dpi)).max(0);
    let count = i32::try_from(emoji.len()).unwrap_or(i32::MAX);
    let (short, named) = (short_tab(room, count, dpi), named(emoji));
    let room = room - short * (count - named);
    let even = room / named.max(1);
    let others = (room - scaled(ACTIVE_TAB, dpi)) / (named - 1).max(1);
    let grows = emoji.get(active) == Some(&false)
        && even < scaled(ACTIVE_TAB, dpi)
        && others >= scaled(NARROWEST_TAB, dpi);
    let (wide, narrow) = if grows {
        (room - others * (named - 1), others)
    } else {
        (even, even)
    };
    // Either every tab with a name has a × or only the active one. Tabs shift when that changes, and a click
    // on one must never end up on the × of another. Beside emoji tabs they could shift further than one × is
    // wide, so there it takes tabs that never shift.
    let cross = scaled(CROSS, dpi);
    let enough = if named == count {
        WITH_CROSS
    } else {
        ACTIVE_TAB
    };
    let with_cross = even >= scaled(enough, dpi);
    let mut left = 0;
    emoji
        .iter()
        .enumerate()
        .map(|(index, emoji)| {
            let is_active = index == active;
            let (width, always, room) = match (emoji, is_active) {
                (true, _) => (short, false, scaled(EMOJI_TAB, dpi)),
                (false, true) => (wide, with_cross, scaled(WITH_CROSS, dpi)),
                (false, false) => (narrow, with_cross, scaled(WITH_CROSS, dpi)),
            };
            // `is_early` keeps the second half of a double-click off the one on the active tab.
            let comes_and_goes = !always && is_active && width >= room;
            let tab = Tab {
                left,
                width,
                cross: (always || comes_and_goes).then_some((width - cross, cross)),
                comes_and_goes,
            };
            left += width;
            tab
        })
        .collect()
}

/// Whether a click on a × that comes and goes comes too soon after its tab became active. The × has only just
/// appeared then, and the click was meant for the tab.
#[must_use]
pub fn is_early(since_active: Duration, double_click: Duration) -> bool {
    since_active <= double_click
}

/// Lower title bars than this are those of maximized windows: 22 instead of 30.
const LOW: i32 = 26;

/// How far things stay from the strip's upper and lower edge.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Gaps {
    /// Above the active tab. It always reaches the lower edge.
    pub tab: i32,
    /// Above and below the shape behind a tab that is pointed at.
    pub hover: (i32, i32),
    /// Above and below the line between two tabs.
    pub line: (i32, i32),
    /// How far below the middle icons, names and signs are, to be in the middle of the active tab.
    pub down: i32,
}

/// In a low title bar the tabs reach the top, or there would be nothing left above their icons.
#[must_use]
pub fn gaps(strip_height: i32, dpi: i32) -> Gaps {
    let px = |size| scaled(size, dpi);
    if strip_height < px(LOW) {
        Gaps {
            tab: 0,
            hover: (px(2), px(2)),
            line: (px(5), px(5)),
            down: 0,
        }
    } else {
        Gaps {
            tab: px(3),
            hover: (px(5), px(3)),
            line: (px(9), px(7)),
            down: px(1),
        }
    }
}

/// Whether a point is on a window's own ×, the last of its three buttons. `buttons` is around all three.
/// `edge` is where a click no longer reaches it: a bit further right in a maximized window.
#[must_use]
pub fn is_on_cross(buttons: Area, edge: i32, x: i32, y: i32) -> bool {
    let right = buttons.left + buttons.width;
    (right - buttons.width / 3..edge.max(right)).contains(&x)
        && (buttons.top..buttons.top + buttons.height).contains(&y)
}

/// Whether a tab has room for a margin around its name.
#[must_use]
pub fn is_roomy(tab_width: i32, dpi: i32) -> bool {
    tab_width >= scaled(WITH_CROSS, dpi)
}

/// Whether a tab has room for a folder icon and still enough of its name.
#[must_use]
pub fn has_icon(tab_width: i32, dpi: i32) -> bool {
    tab_width >= scaled(ACTIVE_TAB, dpi)
}

/// The left edge and width of the **+**.
#[must_use]
pub fn plus(strip_width: i32, dpi: i32) -> (i32, i32) {
    let plus = scaled(PLUS, dpi);
    (strip_width - plus, plus)
}

/// Where a tab dropped at `x` lands: in front of which tab, and the place of the line that shows it.
/// Both count from the strip's own left edge.
#[must_use]
pub fn landing(x: i32, strip_width: i32, emoji: &[bool], active: usize, dpi: i32) -> (usize, i32) {
    let places = tabs(strip_width, emoji, active, dpi);
    let next = places.iter().position(|tab| x < tab.left + tab.width / 2);
    let line = |index: usize| places.get(index).map(|tab| tab.left);
    let end = places.last().map_or(0, |tab| tab.left + tab.width);
    let index = next.unwrap_or(emoji.len());
    (index, line(index).unwrap_or(end))
}

/// What is at `x`, counted from the strip's own left edge.
#[must_use]
pub fn spot_at(x: i32, strip_width: i32, emoji: &[bool], active: usize, dpi: i32) -> Option<Spot> {
    let inside = |(left, width): (i32, i32), x: i32| (left..left + width).contains(&x);
    if inside(plus(strip_width, dpi), x) {
        return Some(Spot::Plus);
    }
    let places = tabs(strip_width, emoji, active, dpi);
    let index = places
        .iter()
        .position(|tab| inside((tab.left, tab.width), x))?;
    let tab = places.get(index)?;
    let on_cross = tab.cross.is_some_and(|cross| inside(cross, x - tab.left));
    Some(if on_cross {
        Spot::Cross(index)
    } else {
        Spot::Tab(index)
    })
}

#[must_use]
pub fn scaled(size: i32, dpi: i32) -> i32 {
    size * dpi / NORMAL_DPI
}

#[cfg(test)]
mod tests {
    use super::*;

    fn free(width: i32) -> Area {
        Area {
            left: 100,
            top: 5,
            width,
            height: 30,
        }
    }

    fn named_tabs(count: usize) -> Vec<bool> {
        vec![false; count]
    }

    #[test]
    fn a_tab_that_leaves_never_covers_the_others_exactly() {
        let group = free(700);
        let elsewhere = Area { left: 400, ..group };
        assert_eq!(own_place(elsewhere, group, 96), elsewhere);
        for left in [100, 90, 139] {
            let moved = own_place(Area { left, ..group }, group, 96);
            assert_eq!((moved.left, moved.top), (140, 45), "from {left}");
            assert_eq!((moved.width, moved.height), (group.width, group.height));
        }
    }

    #[test]
    fn a_window_always_fits_on_the_display() {
        // A second display to the left of the first has negative positions.
        let room = Area {
            left: -1366,
            top: 0,
            width: 1366,
            height: 728,
        };
        let at = |left, top| Area {
            left,
            top,
            width: 700,
            height: 450,
        };
        assert_eq!(fit(at(-900, 100), room), at(-900, 100));
        assert_eq!(fit(at(-1500, -20), room), at(-1366, 0));
        assert_eq!(fit(at(-100, 700), room), at(-700, 278));
        let huge = Area {
            width: 3000,
            height: 2000,
            ..at(0, 0)
        };
        assert_eq!(fit(huge, room), room);
    }

    #[test]
    fn a_tab_lands_at_the_nearest_edge() {
        let width = strip(free(1600), &named_tabs(3), 96).unwrap().width;
        let at = |x| landing(x, width, &named_tabs(3), 0, 96);
        assert_eq!([at(-50), at(0), at(99)], [(0, 0); 3]);
        assert_eq!([at(100), at(299)], [(1, 200); 2]);
        assert_eq!([at(300), at(499)], [(2, 400); 2]);
        assert_eq!([at(500), at(620), at(5000)], [(3, 600); 3]);
    }

    #[test]
    fn few_tabs_stay_at_their_widest() {
        let area = strip(free(800), &named_tabs(2), 96).unwrap();
        assert_eq!(
            (area.left, area.top, area.width, area.height),
            (100, 5, 430, 30)
        );
    }

    #[test]
    fn many_tabs_shrink_and_leave_room_to_drag_the_window() {
        for count in [4, 10, 30] {
            let area = strip(free(800), &named_tabs(count), 96).unwrap();
            assert!(area.width <= 740, "{count} tabs: {}", area.width);
        }
    }

    #[test]
    fn tabs_grow_with_the_display_scale() {
        assert_eq!(strip(free(2000), &named_tabs(1), 192).unwrap().width, 460);
    }

    /// As measured on a real window: the icon ends at 27, the buttons are at 39 to 96.
    #[test]
    fn the_strip_starts_after_the_small_buttons_on_every_tab() {
        let left = |taken: &[(i32, i32)]| {
            after_toolbar(1230, 96, |x| {
                Some(!taken.iter().any(|(from, to)| (*from..*to).contains(&x)))
            })
        };
        let plain = left(&[(0, 27), (39, 96)]);
        assert_eq!(plain, Some(96));
        // The heading over the picture tools changes nothing.
        assert_eq!(left(&[(0, 27), (39, 96), (237, 333)]), plain);
        // Without the buttons there is more room, with or without the heading.
        assert_eq!(left(&[(0, 27)]), Some(28));
        assert_eq!(left(&[(0, 27), (237, 333)]), Some(28));
        assert_eq!(left(&[(0, 1230)]), None);
        assert_eq!(after_toolbar(1230, 96, |_| None), None);
    }

    #[test]
    fn a_window_too_narrow_has_no_strip() {
        for width in [0, 60, 94] {
            assert_eq!(strip(free(width), &named_tabs(5), 96), None, "{width}");
        }
        assert_eq!(strip(free(800), &named_tabs(0), 96), None);
    }

    #[test]
    fn every_point_belongs_to_what_is_drawn_there() {
        for dpi in [96, 144, 192] {
            let width = strip(free(1600), &named_tabs(3), dpi).unwrap().width;
            for (index, tab) in tabs(width, &named_tabs(3), 1, dpi).into_iter().enumerate() {
                let (cross, size) = tab.cross.unwrap();
                let at = |x| spot_at(tab.left + x, width, &named_tabs(3), 1, dpi);
                assert_eq!(at(0), Some(Spot::Tab(index)));
                assert_eq!(at(cross - 1), Some(Spot::Tab(index)));
                assert_eq!(at(cross), Some(Spot::Cross(index)));
                assert_eq!(at(cross + size - 1), Some(Spot::Cross(index)));
            }
            let (left, size) = plus(width, dpi);
            assert_eq!(
                spot_at(left, width, &named_tabs(3), 1, dpi),
                Some(Spot::Plus)
            );
            assert_eq!(
                spot_at(left + size - 1, width, &named_tabs(3), 1, dpi),
                Some(Spot::Plus)
            );
            assert_eq!(spot_at(-1, width, &named_tabs(3), 1, dpi), None);
            assert_eq!(spot_at(width, width, &named_tabs(3), 1, dpi), None);
        }
    }

    #[test]
    fn the_active_tab_stays_readable_among_many() {
        for active in [0, 7, 19] {
            let width = strip(free(560), &named_tabs(20), 96).unwrap().width;
            let all = tabs(width, &named_tabs(20), active, 96);
            assert!(all[active].width >= 100, "{all:?}");
            assert!(all.iter().all(|t| t.width >= 15), "{all:?}");
            // Side by side, without a gap, up to the +.
            assert!(all.windows(2).all(|t| t[0].left + t[0].width == t[1].left));
            assert!(all[19].left + all[19].width <= plus(width, 96).0);
        }
    }

    #[test]
    fn tabs_stay_equal_when_nothing_would_be_left_for_the_others() {
        let all = tabs(200, &named_tabs(20), 3, 96);
        assert!(all.iter().all(|t| t.width == 8), "{all:?}");
    }

    /// What a second click hits at once, after the first one made this tab active: the tab itself, or its own
    /// ×, but only one that `is_early` protects. Never another tab.
    fn is_safe(second: Option<Spot>, new: usize, tabs_then: &[Tab]) -> bool {
        match second {
            Some(Spot::Tab(index)) => index == new,
            Some(Spot::Cross(index)) => index == new && tabs_then[new].comes_and_goes,
            _ => false,
        }
    }

    #[test]
    fn a_click_on_a_tab_never_puts_an_unprotected_cross_under_the_pointer() {
        for dpi in [96, 120, 144, 192] {
            for (count, room) in (2..30).flat_map(|c| (100..1900).step_by(50).map(move |r| (c, r)))
            {
                let Some(area) = strip(free(room), &named_tabs(count), dpi) else {
                    continue;
                };
                for old in [0, count / 2, count - 1] {
                    // Both ends of what isn't the ×. All points between them lie in the same tab.
                    for (new, tab) in tabs(area.width, &named_tabs(count), old, dpi)
                        .iter()
                        .enumerate()
                    {
                        let end = tab.cross.map_or(tab.width, |(cross, _)| cross) - 1;
                        for x in [tab.left, tab.left + end] {
                            let first = spot_at(x, area.width, &named_tabs(count), old, dpi);
                            let second = spot_at(x, area.width, &named_tabs(count), new, dpi);
                            assert_eq!(
                                first,
                                Some(Spot::Tab(new)),
                                "{x} {count} {room} {old} {dpi}"
                            );
                            let then = tabs(area.width, &named_tabs(count), new, dpi);
                            assert!(
                                is_safe(second, new, &then),
                                "{x} {count} {room} {old} {dpi}"
                            );
                        }
                    }
                }
            }
        }
    }

    #[test]
    fn a_narrow_tab_cannot_be_closed_by_a_click() {
        let width = strip(free(800), &named_tabs(20), 96).unwrap().width;
        for x in 0..plus(width, 96).0 {
            let spot = spot_at(x, width, &named_tabs(20), 4, 96);
            // Only the active one is wide enough.
            assert!(!matches!(spot, Some(Spot::Cross(tab)) if tab != 4), "{x}");
        }
    }

    /// The owner's strip had seven tabs with a name and one with an emoji, and no × at all.
    #[test]
    fn the_active_tab_has_a_cross_among_many() {
        let mut emoji = named_tabs(8);
        emoji[1] = true;
        for emoji in [emoji, named_tabs(8), named_tabs(20)] {
            let width = strip(free(510), &emoji, 96).unwrap().width;
            for active in 0..emoji.len() {
                let all = tabs(width, &emoji, active, 96);
                for (index, tab) in all.iter().enumerate() {
                    assert_eq!(tab.cross.is_some(), index == active, "{index} {all:?}");
                    assert_eq!(tab.comes_and_goes, index == active);
                }
            }
        }
        // With room for all, it is always there.
        let all = tabs(630, &named_tabs(3), 1, 96);
        assert!(all.iter().all(|t| t.cross.is_some() && !t.comes_and_goes));
    }

    #[test]
    fn only_the_last_button_is_the_cross() {
        let buttons = Area {
            left: 1000,
            top: 0,
            width: 139,
            height: 30,
        };
        // Minimize, restore, the edge between that and the ×, the ×, the corner, below, beside.
        for (x, y, on) in [
            (1020, 10, false),
            (1070, 10, false),
            (1092, 10, false),
            (1093, 10, true),
            (1138, 0, true),
            (1120, 30, false),
            (1139, 10, false),
        ] {
            assert_eq!(is_on_cross(buttons, 1139, x, y), on, "{x}, {y}");
        }
        // Maximized, Windows says it ends one pixel before the display does.
        assert!(is_on_cross(buttons, 1148, 1139, 0));
        assert!(!is_on_cross(buttons, 1148, 1070, 0));
    }

    /// A maximized window's title bar is so low that the tabs looked cut off at the top.
    #[test]
    fn an_icon_has_room_above_and_below_in_every_title_bar() {
        for dpi in [96, 120, 144, 168, 192] {
            for height in [22, 23, 25, 26, 30, 31] {
                let (height, icon) = (scaled(height, dpi), scaled(16, dpi));
                let gaps = gaps(height, dpi);
                let top = (height - icon) / 2 + gaps.down;
                let (above, below) = (top - gaps.tab, height - top - icon);
                let enough = scaled(3, dpi) - 1;
                assert!(above >= enough.max(2), "{above} above at {height}, {dpi}");
                assert!(below >= enough.max(2), "{below} below at {height}, {dpi}");
            }
        }
        // The least at 100%, as on the owner's displays.
        assert_eq!((22 - 16) / 2 + gaps(22, 96).down - gaps(22, 96).tab, 3);
    }

    #[test]
    fn an_emoji_tab_is_much_narrower() {
        let mixed = [false, true, false, true];
        let area = strip(free(1600), &mixed, 96).unwrap();
        let widths: Vec<_> = tabs(area.width, &mixed, 0, 96)
            .iter()
            .map(|t| t.width)
            .collect();
        assert_eq!(widths, [200, 52, 200, 52]);
        // The other tabs get the room that they leave.
        let crowded = |emoji: &[bool]| {
            let width = strip(free(700), emoji, 96).unwrap().width;
            tabs(width, emoji, 0, 96)[0].width
        };
        assert!(crowded(&[false, true, true, true]) > crowded(&[false; 4]));
        // Only emoji.
        let all = [true; 3];
        let width = strip(free(1600), &all, 96).unwrap().width;
        assert_eq!(width, 3 * 52 + 30);
    }

    #[test]
    fn tabs_of_both_kinds_lie_side_by_side_up_to_the_plus() {
        for dpi in [96, 120, 144, 192] {
            for (count, room) in (1..30).flat_map(|c| (100..1900).step_by(150).map(move |r| (c, r)))
            {
                for every in 1..4 {
                    let emoji: Vec<_> = (0..count).map(|n| n % every == 0).collect();
                    let Some(area) = strip(free(room), &emoji, dpi) else {
                        continue;
                    };
                    assert!(area.width <= room);
                    for active in [0, count / 2, count - 1] {
                        let all = tabs(area.width, &emoji, active, dpi);
                        assert!(all.iter().all(|t| t.width > 0), "{all:?}");
                        assert!(all.windows(2).all(|t| t[0].left + t[0].width == t[1].left));
                        let end = all.last().map(|t| t.left + t.width).unwrap();
                        assert!(end <= plus(area.width, dpi).0, "{room} {all:?}");
                    }
                }
            }
        }
    }

    /// Also between emoji tabs and others.
    #[test]
    fn a_click_beside_emoji_tabs_never_puts_an_unprotected_cross_under_the_pointer() {
        for dpi in [96, 144] {
            for (count, room) in (2..14).flat_map(|c| (150..1900).step_by(50).map(move |r| (c, r)))
            {
                for every in 2..4 {
                    let emoji: Vec<_> = (0..count).map(|n| n % every == 0).collect();
                    let Some(area) = strip(free(room), &emoji, dpi) else {
                        continue;
                    };
                    for old in 0..count {
                        for (new, tab) in tabs(area.width, &emoji, old, dpi).iter().enumerate() {
                            let end = tab.cross.map_or(tab.width, |(cross, _)| cross) - 1;
                            for x in [tab.left, tab.left + end] {
                                let second = spot_at(x, area.width, &emoji, new, dpi);
                                let then = tabs(area.width, &emoji, new, dpi);
                                // Another tab may come under the pointer here, but never its ×.
                                let shows = matches!(second, Some(Spot::Tab(_)));
                                assert!(
                                    shows || is_safe(second, new, &then),
                                    "{x} {count} {room} {old} {new} {second:?}"
                                );
                            }
                        }
                    }
                }
            }
        }
    }

    #[test]
    fn only_the_active_emoji_tab_has_a_cross_and_not_at_once() {
        let emoji = [true, true, false];
        let width = strip(free(1600), &emoji, 96).unwrap().width;
        let crosses = |active| -> Vec<bool> {
            let all = tabs(width, &emoji, active, 96);
            all.iter().map(|t| t.cross.is_some()).collect()
        };
        assert_eq!(crosses(0), [true, false, true]);
        assert_eq!(crosses(1), [false, true, true]);
        assert_eq!(crosses(2), [false, false, true]);
        let ms = Duration::from_millis;
        assert!(is_early(ms(0), ms(500)) && is_early(ms(500), ms(500)));
        assert!(!is_early(ms(501), ms(500)));
    }
}
