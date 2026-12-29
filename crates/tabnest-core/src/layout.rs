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
const WIDEST_TAB: i32 = 200;
/// Title bar kept free so the window can still be dragged.
const DRAG_SPACE: i32 = 60;

/// Fits `count` tabs into the free part of a title bar. `None` if there is no useful room.
#[must_use]
pub fn strip(free: Area, count: usize, dpi: i32) -> Option<Area> {
    let count = i32::try_from(count).ok().filter(|c| *c > 0)?;
    let room = free.width - scaled(DRAG_SPACE, dpi);
    let tab = scaled(WIDEST_TAB, dpi).min(room / count);
    (tab > 0 && free.height > 0).then_some(Area {
        width: tab * count,
        ..free
    })
}

/// The left edge and width of each tab, from the strip's own left edge.
#[must_use]
pub fn tabs(strip_width: i32, count: usize) -> Vec<(i32, i32)> {
    let tab = i32::try_from(count).map_or(0, |c| strip_width / c.max(1));
    (0..).take(count).map(|n| (n * tab, tab)).collect()
}

/// Which tab is at `x`, counted from the strip's own left edge.
#[must_use]
pub fn tab_at(x: i32, strip_width: i32, count: usize) -> Option<usize> {
    tabs(strip_width, count)
        .iter()
        .position(|(left, width)| (*left..left + width).contains(&x))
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
    fn few_tabs_stay_at_their_widest() {
        let area = strip(free(800), 2, 96).unwrap();
        assert_eq!(
            (area.left, area.top, area.width, area.height),
            (100, 5, 400, 30)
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
        assert_eq!(strip(free(2000), 1, 192).unwrap().width, 400);
    }

    #[test]
    fn a_window_too_narrow_has_no_strip() {
        for width in [0, 60, 62] {
            assert_eq!(strip(free(width), 5, 96), None, "{width}");
        }
        assert_eq!(strip(free(800), 0, 96), None);
    }

    #[test]
    fn every_point_of_the_strip_belongs_to_the_tab_drawn_there() {
        let width = strip(free(800), 3, 96).unwrap().width;
        for (index, (left, tab)) in tabs(width, 3).into_iter().enumerate() {
            assert_eq!(tab_at(left, width, 3), Some(index));
            assert_eq!(tab_at(left + tab - 1, width, 3), Some(index));
        }
        assert_eq!(tab_at(-1, width, 3), None);
        assert_eq!(tab_at(width, width, 3), None);
        assert_eq!(tab_at(0, 0, 0), None);
    }
}
