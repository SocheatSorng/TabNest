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

const WIDEST_TAB: i32 = 200;
/// The **+** button.
const PLUS: i32 = 30;
/// The × at a tab's right end.
const CROSS: i32 = 24;
/// Narrower tabs have no ×, so that a click on one can't close it by accident.
const WITH_CROSS: i32 = 72;
/// Title bar kept free so the window can still be dragged.
const DRAG_SPACE: i32 = 60;

/// What is at a point of the strip.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Spot {
    Tab(usize),
    /// The × of a tab.
    Cross(usize),
    Plus,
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

/// The left edge and width of each tab, from the strip's own left edge.
#[must_use]
pub fn tabs(strip_width: i32, count: usize, dpi: i32) -> Vec<(i32, i32)> {
    let room = (strip_width - scaled(PLUS, dpi)).max(0);
    let tab = i32::try_from(count).map_or(0, |c| room / c.max(1));
    (0..).take(count).map(|n| (n * tab, tab)).collect()
}

/// The left edge and width of the ×, from its tab's left edge. `None` if the tab is too narrow.
#[must_use]
pub fn cross(tab_width: i32, dpi: i32) -> Option<(i32, i32)> {
    let cross = scaled(CROSS, dpi);
    (tab_width >= scaled(WITH_CROSS, dpi)).then_some((tab_width - cross, cross))
}

/// The left edge and width of the **+**.
#[must_use]
pub fn plus(strip_width: i32, dpi: i32) -> (i32, i32) {
    let plus = scaled(PLUS, dpi);
    (strip_width - plus, plus)
}

/// What is at `x`, counted from the strip's own left edge.
#[must_use]
pub fn spot_at(x: i32, strip_width: i32, count: usize, dpi: i32) -> Option<Spot> {
    let inside = |(left, width): (i32, i32), x: i32| (left..left + width).contains(&x);
    if inside(plus(strip_width, dpi), x) {
        return Some(Spot::Plus);
    }
    let places = tabs(strip_width, count, dpi);
    let index = places.iter().position(|tab| inside(*tab, x))?;
    let (left, width) = *places.get(index)?;
    let on_cross = cross(width, dpi).is_some_and(|cross| inside(cross, x - left));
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
            for (index, (left, tab)) in tabs(width, 3, dpi).into_iter().enumerate() {
                let (cross, size) = cross(tab, dpi).unwrap();
                let at = |x| spot_at(left + x, width, 3, dpi);
                assert_eq!(at(0), Some(Spot::Tab(index)));
                assert_eq!(at(cross - 1), Some(Spot::Tab(index)));
                assert_eq!(at(cross), Some(Spot::Cross(index)));
                assert_eq!(at(cross + size - 1), Some(Spot::Cross(index)));
            }
            let (left, size) = plus(width, dpi);
            assert_eq!(spot_at(left, width, 3, dpi), Some(Spot::Plus));
            assert_eq!(spot_at(left + size - 1, width, 3, dpi), Some(Spot::Plus));
            assert_eq!(spot_at(-1, width, 3, dpi), None);
            assert_eq!(spot_at(width, width, 3, dpi), None);
        }
    }

    #[test]
    fn a_narrow_tab_cannot_be_closed_by_a_click() {
        let width = strip(free(800), 20, 96).unwrap().width;
        for x in 0..plus(width, 96).0 {
            let spot = spot_at(x, width, 20, 96);
            assert!(!matches!(spot, Some(Spot::Cross(_))), "{x}");
        }
    }
}
