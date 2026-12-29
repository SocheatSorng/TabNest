//! Where the strip and its tabs go. Sizes are for a 100% display and scale with `dpi`.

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
/// Narrower tabs have no ×, so that a click on one can't close it by accident.
const WITH_CROSS: i32 = 72;
/// The active tab stays at least this wide, so its name can be read among many.
const ACTIVE_TAB: i32 = 100;
/// No tab shrinks below this to make room for the active one.
/// The toolbar starts at most this far after the icon.
const TOOLBAR_GAP: i32 = 24;
const NARROWEST_TAB: i32 = 8;
/// Title bar kept free so the window can still be dragged.
const DRAG_SPACE: i32 = 60;

/// Where a tab is drawn, from the strip's own left edge.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Tab {
    pub left: i32,
    pub width: i32,
    /// The left edge and width of the ×, from the tab's own left edge. `None` if tabs are too narrow.
    pub cross: Option<(i32, i32)>,
}

/// What is at a point of the strip.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Spot {
    Tab(usize),
    /// The × of a tab.
    Cross(usize),
    Plus,
}

/// Where hidden tabs wait while the user resizes the window in front of them: behind its middle, at half its
/// size, so it can shrink a lot before they would stick out.
#[must_use]
pub fn tucked(front: Area) -> Area {
    Area {
        left: front.left + front.width / 4,
        top: front.top + front.height / 4,
        width: front.width / 2,
        height: front.height / 2,
    }
}

/// Whether nothing of `back` shows around `front`.
#[must_use]
pub fn hides(front: Area, back: Area) -> bool {
    back.left >= front.left
        && back.top >= front.top
        && back.left + back.width <= front.left + front.width
        && back.top + back.height <= front.top + front.height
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

/// Fits `count` tabs and the **+** into the free part of a title bar. `None` if there is no
/// useful room.
#[must_use]
pub fn strip(free: Area, count: usize, dpi: i32) -> Option<Area> {
    let count = i32::try_from(count).ok().filter(|c| *c > 0)?;
    let plus = scaled(PLUS, dpi);
    let room = free.width - scaled(DRAG_SPACE, dpi) - plus;
    let tab = scaled(WIDEST_TAB, dpi).min(room / count);
    (tab > 0 && free.height > 0).then_some(Area {
        width: tab * count + plus,
        ..free
    })
}

/// Where each tab goes. All are equally wide, until that makes the active one too narrow to read.
#[must_use]
pub fn tabs(strip_width: i32, count: usize, active: usize, dpi: i32) -> Vec<Tab> {
    let room = (strip_width - scaled(PLUS, dpi)).max(0);
    let all = i32::try_from(count).unwrap_or(i32::MAX).max(1);
    let even = room / all;
    let others = (room - scaled(ACTIVE_TAB, dpi)) / (all - 1).max(1);
    let (wide, narrow) = if even < scaled(ACTIVE_TAB, dpi) && others >= scaled(NARROWEST_TAB, dpi) {
        (room - others * (all - 1), others)
    } else {
        (even, even)
    };
    // Either every tab has a × or none has. Tabs shift when the active one changes, so with a × on
    // that one only, the second half of a double-click could close a tab.
    let cross = scaled(CROSS, dpi);
    let with_cross = even >= scaled(WITH_CROSS, dpi);
    let mut left = 0;
    (0..count)
        .map(|index| {
            let width = if index == active { wide } else { narrow };
            let tab = Tab {
                left,
                width,
                cross: with_cross.then_some((width - cross, cross)),
            };
            left += width;
            tab
        })
        .collect()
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
pub fn landing(x: i32, strip_width: i32, count: usize, active: usize, dpi: i32) -> (usize, i32) {
    let places = tabs(strip_width, count, active, dpi);
    let next = places.iter().position(|tab| x < tab.left + tab.width / 2);
    let line = |index: usize| places.get(index).map(|tab| tab.left);
    let end = places.last().map_or(0, |tab| tab.left + tab.width);
    let index = next.unwrap_or(count);
    (index, line(index).unwrap_or(end))
}

/// What is at `x`, counted from the strip's own left edge.
#[must_use]
pub fn spot_at(x: i32, strip_width: i32, count: usize, active: usize, dpi: i32) -> Option<Spot> {
    let inside = |(left, width): (i32, i32), x: i32| (left..left + width).contains(&x);
    if inside(plus(strip_width, dpi), x) {
        return Some(Spot::Plus);
    }
    let places = tabs(strip_width, count, active, dpi);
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
        let width = strip(free(1600), 3, 96).unwrap().width;
        let at = |x| landing(x, width, 3, 0, 96);
        assert_eq!([at(-50), at(0), at(99)], [(0, 0); 3]);
        assert_eq!([at(100), at(299)], [(1, 200); 2]);
        assert_eq!([at(300), at(499)], [(2, 400); 2]);
        assert_eq!([at(500), at(620), at(5000)], [(3, 600); 3]);
    }

    #[test]
    fn few_tabs_stay_at_their_widest() {
        let area = strip(free(800), 2, 96).unwrap();
        assert_eq!(
            (area.left, area.top, area.width, area.height),
            (100, 5, 430, 30)
        );
    }

    #[test]
    fn many_tabs_shrink_and_leave_room_to_drag_the_window() {
        for count in [4, 10, 30] {
            let area = strip(free(800), count, 96).unwrap();
            assert!(area.width <= 740, "{count} tabs: {}", area.width);
        }
    }

    #[test]
    fn tabs_grow_with_the_display_scale() {
        assert_eq!(strip(free(2000), 1, 192).unwrap().width, 460);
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
    fn a_tucked_tab_stays_hidden_while_the_window_shrinks() {
        let front = Area {
            left: -1300,
            top: 40,
            width: 1201,
            height: 641,
        };
        let back = tucked(front);
        assert!(hides(front, back) && hides(front, front));
        // From the right and bottom, then from the left and top.
        let smaller = Area {
            width: 910,
            height: 490,
            ..front
        };
        assert!(hides(smaller, back));
        let moved = Area {
            left: front.left + 290,
            top: front.top + 150,
            width: front.width - 290,
            height: front.height - 150,
        };
        assert!(hides(moved, back));
        assert!(!hides(back, front));
        assert!(!hides(
            Area {
                width: 500,
                ..front
            },
            back
        ));
    }

    #[test]
    fn a_window_too_narrow_has_no_strip() {
        for width in [0, 60, 94] {
            assert_eq!(strip(free(width), 5, 96), None, "{width}");
        }
        assert_eq!(strip(free(800), 0, 96), None);
    }

    #[test]
    fn every_point_belongs_to_what_is_drawn_there() {
        for dpi in [96, 144, 192] {
            let width = strip(free(1600), 3, dpi).unwrap().width;
            for (index, tab) in tabs(width, 3, 1, dpi).into_iter().enumerate() {
                let (cross, size) = tab.cross.unwrap();
                let at = |x| spot_at(tab.left + x, width, 3, 1, dpi);
                assert_eq!(at(0), Some(Spot::Tab(index)));
                assert_eq!(at(cross - 1), Some(Spot::Tab(index)));
                assert_eq!(at(cross), Some(Spot::Cross(index)));
                assert_eq!(at(cross + size - 1), Some(Spot::Cross(index)));
            }
            let (left, size) = plus(width, dpi);
            assert_eq!(spot_at(left, width, 3, 1, dpi), Some(Spot::Plus));
            assert_eq!(spot_at(left + size - 1, width, 3, 1, dpi), Some(Spot::Plus));
            assert_eq!(spot_at(-1, width, 3, 1, dpi), None);
            assert_eq!(spot_at(width, width, 3, 1, dpi), None);
        }
    }

    #[test]
    fn the_active_tab_stays_readable_among_many() {
        for active in [0, 7, 19] {
            let width = strip(free(560), 20, 96).unwrap().width;
            let all = tabs(width, 20, active, 96);
            assert!(all[active].width >= 100, "{all:?}");
            assert!(all.iter().all(|t| t.width >= 15), "{all:?}");
            // Side by side, without a gap, up to the +.
            assert!(all.windows(2).all(|t| t[0].left + t[0].width == t[1].left));
            assert!(all[19].left + all[19].width <= plus(width, 96).0);
        }
    }

    #[test]
    fn tabs_stay_equal_when_nothing_would_be_left_for_the_others() {
        let all = tabs(200, 20, 3, 96);
        assert!(all.iter().all(|t| t.width == 8), "{all:?}");
    }

    #[test]
    fn a_click_on_a_tab_never_puts_a_cross_under_the_pointer() {
        for dpi in [96, 120, 144, 192] {
            for (count, room) in (2..30).flat_map(|c| (100..1900).step_by(50).map(move |r| (c, r)))
            {
                let Some(area) = strip(free(room), count, dpi) else {
                    continue;
                };
                for old in [0, count / 2, count - 1] {
                    // Both ends of what isn't the ×. All points between them lie in the same tab.
                    for (new, tab) in tabs(area.width, count, old, dpi).iter().enumerate() {
                        let end = tab.cross.map_or(tab.width, |(cross, _)| cross) - 1;
                        for x in [tab.left, tab.left + end] {
                            let first = spot_at(x, area.width, count, old, dpi);
                            let second = spot_at(x, area.width, count, new, dpi);
                            assert_eq!(
                                first,
                                Some(Spot::Tab(new)),
                                "{x} {count} {room} {old} {dpi}"
                            );
                            assert_eq!(second, first, "{x} {count} {room} {old} {dpi}");
                        }
                    }
                }
            }
        }
    }

    #[test]
    fn a_narrow_tab_cannot_be_closed_by_a_click() {
        let width = strip(free(800), 20, 96).unwrap().width;
        for x in 0..plus(width, 96).0 {
            let spot = spot_at(x, width, 20, 4, 96);
            assert!(!matches!(spot, Some(Spot::Cross(_))), "{x}");
        }
    }
}
