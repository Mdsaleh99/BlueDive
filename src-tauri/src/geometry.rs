//! Converting the model's 1000x1000 grid into real screen pixels.
//!
//! Computer-use models do not know your screen size. They answer with grid coordinates
//! (`0..=999` on both axes) and the app scales them: `pixel = grid / 1000 * screen_size`.
//! The monitor's own origin is added, so a second monitor to the left (negative origin) works.

use crate::commands::Point;

/// Where the captured monitor sits on the virtual desktop, and how big it is in real pixels.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ScreenMetrics {
    /// Left edge of the monitor on the virtual desktop (negative if left of the primary).
    pub origin_x: i32,
    /// Top edge of the monitor on the virtual desktop.
    pub origin_y: i32,
    /// Monitor width in physical pixels.
    pub width: u32,
    /// Monitor height in physical pixels.
    pub height: u32,
}

impl ScreenMetrics {
    /// Maps a grid point to absolute virtual-desktop pixels. The result never leaves the
    /// monitor: the last valid pixel is `width - 1` / `height - 1`.
    pub fn to_pixels(self, p: Point) -> (i32, i32) {
        (
            self.origin_x + scale(p.x, self.width),
            self.origin_y + scale(p.y, self.height),
        )
    }
}

/// `grid / 1000 * extent` in integer maths, clamped to the last pixel.
fn scale(grid: u16, extent: u32) -> i32 {
    if extent == 0 {
        return 0;
    }
    let pixel = u64::from(grid) * u64::from(extent) / 1000;
    let last = u64::from(extent) - 1;
    // `min(last)` keeps it inside the screen, and `last` fits in i32 for any real monitor.
    i32::try_from(pixel.min(last)).unwrap_or(i32::MAX)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn metrics(origin_x: i32, width: u32, height: u32) -> ScreenMetrics {
        ScreenMetrics {
            origin_x,
            origin_y: 0,
            width,
            height,
        }
    }

    #[test]
    fn grid_zero_maps_to_the_origin() {
        let m = metrics(0, 1920, 1080);
        assert_eq!(m.to_pixels(Point::new(0, 0).unwrap()), (0, 0));
    }

    #[test]
    fn midpoint_of_1920x1080() {
        let m = metrics(0, 1920, 1080);
        assert_eq!(m.to_pixels(Point::new(500, 500).unwrap()), (960, 540));
    }

    #[test]
    fn grid_999_stays_inside_the_screen() {
        let m = metrics(0, 1920, 1080);
        let (x, y) = m.to_pixels(Point::new(999, 999).unwrap());
        assert!(x < 1920 && y < 1080);
    }

    #[test]
    fn second_monitor_with_negative_origin() {
        let m = metrics(-1920, 1920, 1080);
        assert_eq!(m.to_pixels(Point::new(500, 0).unwrap()), (-960, 0));
    }

    #[test]
    fn zero_sized_screen_does_not_panic() {
        let m = metrics(10, 0, 0);
        assert_eq!(m.to_pixels(Point::new(999, 999).unwrap()), (10, 0));
    }
}
