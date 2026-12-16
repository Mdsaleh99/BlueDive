//! Keeps the Dock out of the way of the agent's own mouse actions.
//!
//! The Dock is always clickable, so the Stop button works in every state. The one risk is that
//! the agent clicks, drags or scrolls at a spot that lies under the Dock: the AI cannot see the
//! Dock (it is hidden from screen capture), so it aims at the program underneath, but the
//! mouse would hit the Dock. For exactly those moments the Dock is hidden, and it comes back
//! as soon as the action is over.

use super::window::OverlayWindow;
use crate::commands::Command;
use crate::geometry::ScreenMetrics;
use crate::input::{Input, InputError};
use async_trait::async_trait;
use std::time::Duration;

/// How long to wait after hiding the Dock before the mouse acts. The window system hides the
/// window a moment after being asked, and the click must not beat it.
const DOCK_HIDE_SETTLE: Duration = Duration::from_millis(40);

/// A rectangle in screen pixels. `right` and `bottom` are inclusive.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PixelRect {
    pub left: i32,
    pub top: i32,
    pub right: i32,
    pub bottom: i32,
}

impl PixelRect {
    /// The smallest rectangle that holds every point, or `None` when there are none.
    fn around(points: &[(i32, i32)]) -> Option<Self> {
        let (first_x_pixel, first_y_pixel) = *points.first()?;
        Some(points.iter().fold(
            Self {
                left: first_x_pixel,
                top: first_y_pixel,
                right: first_x_pixel,
                bottom: first_y_pixel,
            },
            |bounds, &(x_pixel, y_pixel)| Self {
                left: bounds.left.min(x_pixel),
                top: bounds.top.min(y_pixel),
                right: bounds.right.max(x_pixel),
                bottom: bounds.bottom.max(y_pixel),
            },
        ))
    }

    fn overlaps(&self, other: &Self) -> bool {
        self.left <= other.right
            && other.left <= self.right
            && self.top <= other.bottom
            && other.top <= self.bottom
    }
}

/// The screen pixels a mouse command touches: the click or scroll point, or the area a drag
/// sweeps. Keyboard and other commands touch none.
fn pointer_area(command: &Command, metrics: &ScreenMetrics) -> Option<PixelRect> {
    let points: Vec<(i32, i32)> = match command {
        Command::Click { at, .. } | Command::Scroll { at, .. } => vec![metrics.to_pixels(*at)],
        Command::Drag { from, to } => vec![metrics.to_pixels(*from), metrics.to_pixels(*to)],
        _ => return None,
    };
    PixelRect::around(&points)
}

/// Wraps the real input driver, hiding the Dock around any mouse action that would land on it.
pub struct DockClearingInput<I> {
    inner: I,
    dock: OverlayWindow,
}

impl<I> DockClearingInput<I> {
    pub fn new(inner: I, dock: OverlayWindow) -> Self {
        Self { inner, dock }
    }
}

#[async_trait]
impl<I: Input> Input for DockClearingInput<I> {
    async fn perform(&self, command: &Command, metrics: &ScreenMetrics) -> Result<(), InputError> {
        // Held until the action is over, or until this future is dropped by a cancelled run.
        // Either way the Dock comes back.
        let _dock_hidden = match (pointer_area(command, metrics), self.dock.screen_area()) {
            (Some(action), Some(dock)) if action.overlaps(&dock) => {
                let hidden = self.dock.hide_until_dropped();
                tokio::time::sleep(DOCK_HIDE_SETTLE).await;
                hidden
            }
            _ => None,
        };
        self.inner.perform(command, metrics).await
    }

    fn release_all(&self) {
        self.inner.release_all();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pixel_rect(left: i32, top: i32, right: i32, bottom: i32) -> PixelRect {
        PixelRect {
            left,
            top,
            right,
            bottom,
        }
    }

    #[test]
    fn a_point_inside_the_dock_overlaps_it() {
        let dock = pixel_rect(760, 12, 1200, 200);
        let click = PixelRect::around(&[(900, 100)]).unwrap();
        assert!(click.overlaps(&dock));
    }

    #[test]
    fn a_point_outside_the_dock_does_not() {
        let dock = pixel_rect(760, 12, 1200, 200);
        assert!(!PixelRect::around(&[(100, 100)]).unwrap().overlaps(&dock));
        assert!(!PixelRect::around(&[(900, 400)]).unwrap().overlaps(&dock));
    }

    #[test]
    fn the_edge_pixels_count_as_inside() {
        let dock = pixel_rect(760, 12, 1200, 200);
        assert!(PixelRect::around(&[(760, 12)]).unwrap().overlaps(&dock));
        assert!(PixelRect::around(&[(1200, 200)]).unwrap().overlaps(&dock));
    }

    #[test]
    fn a_drag_that_sweeps_across_the_dock_overlaps_it() {
        let dock = pixel_rect(760, 12, 1200, 200);
        // Both ends are outside, but the straight path between them crosses the Dock.
        let drag = PixelRect::around(&[(100, 100), (1800, 150)]).unwrap();
        assert!(drag.overlaps(&dock));
    }

    #[test]
    fn no_points_means_no_area() {
        assert_eq!(PixelRect::around(&[]), None);
    }
}
