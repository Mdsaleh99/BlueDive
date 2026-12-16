//! A tiny grey picture of the screen, used to tell *whether* and *how much* the screen changed.
//!
//! Comparing two full screenshots is slow, and comparing their JPEG bytes says nothing useful
//! (any change in one corner changes every byte after it). A 96x60 grid of average grey levels
//! is small enough to compare in microseconds and still notices a single typed word.

/// Number of grid columns.
const GRID_WIDTH: u32 = 96;
/// Number of grid rows.
const GRID_HEIGHT: u32 = 60;
/// Total number of cells in the grid.
const CELL_COUNT: usize = (GRID_WIDTH * GRID_HEIGHT) as usize;
/// How many pixels are sampled per cell along each axis. Averaging a handful of pixels (instead
/// of reading just one) lets thin things like a text caret or one typed letter move the cell's
/// average enough to be noticed.
const SAMPLES_PER_AXIS: u32 = 4;
/// Two cells differ only when their average grey levels (0-255) are further apart than this.
/// It is above the shimmer of anti-aliased text and below any real visual change.
const CHANGED_LEVEL_DIFFERENCE: u8 = 12;

/// The average grey level of each cell of a 96x60 grid laid over the screen.
///
/// Cloning is cheap: the levels are shared, never copied.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Thumbnail {
    levels: std::sync::Arc<[u8]>,
}

impl Thumbnail {
    /// Builds a thumbnail from raw RGBA pixels (4 bytes per pixel, rows top to bottom).
    ///
    /// Returns `None` if the buffer does not match `width` x `height`, or either is zero.
    pub fn from_rgba(rgba: &[u8], width: u32, height: u32) -> Option<Self> {
        let expected = u64::from(width) * u64::from(height) * 4;
        if width == 0 || height == 0 || rgba.len() as u64 != expected {
            return None;
        }
        let mut levels = Vec::with_capacity(CELL_COUNT);
        for row in 0..GRID_HEIGHT {
            for column in 0..GRID_WIDTH {
                levels.push(cell_level(rgba, width, height, column, row));
            }
        }
        Some(Self {
            levels: levels.into(),
        })
    }

    /// How many cells look different from the same cell of `other`.
    pub fn changed_cells(&self, other: &Self) -> usize {
        self.levels
            .iter()
            .zip(other.levels.iter())
            .filter(|(mine, theirs)| mine.abs_diff(**theirs) > CHANGED_LEVEL_DIFFERENCE)
            .count()
    }

    /// The share of the screen (0.0 to 1.0) that looks different from `other`.
    pub fn changed_share(&self, other: &Self) -> f32 {
        self.changed_cells(other) as f32 / CELL_COUNT as f32
    }
}

/// The average grey level of one grid cell, from a few evenly spread samples.
fn cell_level(rgba: &[u8], width: u32, height: u32, column: u32, row: u32) -> u8 {
    // The cell covers [start, end) on each axis; it is never empty, even on tiny images.
    let span = |index: u32, cells: u32, size: u32| {
        let start = u64::from(index) * u64::from(size) / u64::from(cells);
        let end = (u64::from(index + 1) * u64::from(size) / u64::from(cells)).max(start + 1);
        (start, end - start)
    };
    let (x_start, x_len) = span(column, GRID_WIDTH, width);
    let (y_start, y_len) = span(row, GRID_HEIGHT, height);

    let mut total: u32 = 0;
    for sample_y in 0..SAMPLES_PER_AXIS {
        for sample_x in 0..SAMPLES_PER_AXIS {
            // Sample the middle of each of the cell's equal sub-cells.
            let x =
                x_start + (u64::from(sample_x) * 2 + 1) * x_len / (u64::from(SAMPLES_PER_AXIS) * 2);
            let y =
                y_start + (u64::from(sample_y) * 2 + 1) * y_len / (u64::from(SAMPLES_PER_AXIS) * 2);
            let index = ((y * u64::from(width) + x) * 4) as usize;
            total +=
                (u32::from(rgba[index]) + u32::from(rgba[index + 1]) + u32::from(rgba[index + 2]))
                    / 3;
        }
    }
    (total / (SAMPLES_PER_AXIS * SAMPLES_PER_AXIS)) as u8
}

#[cfg(test)]
impl Thumbnail {
    /// A thumbnail where every cell has the same grey `level`.
    pub fn uniform(level: u8) -> Self {
        Self {
            levels: vec![level; CELL_COUNT].into(),
        }
    }

    /// A copy of this thumbnail with the first `count` cells made clearly different.
    pub fn with_changed_cells(&self, count: usize) -> Self {
        let mut levels = self.levels.to_vec();
        for level in levels.iter_mut().take(count) {
            *level = level.wrapping_add(CHANGED_LEVEL_DIFFERENCE * 4);
        }
        Self {
            levels: levels.into(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn solid(width: u32, height: u32, value: u8) -> Vec<u8> {
        vec![value; (width * height * 4) as usize]
    }

    #[test]
    fn identical_screens_have_no_changed_cells() {
        let a = Thumbnail::from_rgba(&solid(200, 120, 10), 200, 120).unwrap();
        let b = Thumbnail::from_rgba(&solid(200, 120, 10), 200, 120).unwrap();
        assert_eq!(a.changed_cells(&b), 0);
        assert_eq!(a, b);
    }

    #[test]
    fn a_different_screen_changes_every_cell() {
        let dark = Thumbnail::from_rgba(&solid(200, 120, 10), 200, 120).unwrap();
        let light = Thumbnail::from_rgba(&solid(200, 120, 200), 200, 120).unwrap();
        assert_eq!(dark.changed_cells(&light), CELL_COUNT);
        assert!((dark.changed_share(&light) - 1.0).abs() < f32::EPSILON);
    }

    #[test]
    fn small_shimmer_below_the_threshold_is_not_a_change() {
        let base = Thumbnail::uniform(100);
        let shimmer = Thumbnail::uniform(100 + CHANGED_LEVEL_DIFFERENCE);
        assert_eq!(base.changed_cells(&shimmer), 0);
    }

    #[test]
    fn a_small_patch_is_noticed() {
        // A 40x40 white square on black is far smaller than the whole screen but still shows.
        let mut pixels = solid(800, 600, 0);
        for y in 100..140 {
            for x in 100..140 {
                let index = (y * 800 + x) * 4;
                pixels[index..index + 3].fill(255);
            }
        }
        let blank = Thumbnail::from_rgba(&solid(800, 600, 0), 800, 600).unwrap();
        let patched = Thumbnail::from_rgba(&pixels, 800, 600).unwrap();
        assert!(blank.changed_cells(&patched) >= 1);
        assert!(blank.changed_share(&patched) < 0.05);
    }

    #[test]
    fn a_buffer_of_the_wrong_size_is_rejected() {
        assert!(Thumbnail::from_rgba(&[0; 10], 200, 120).is_none());
        assert!(Thumbnail::from_rgba(&[], 0, 0).is_none());
    }

    #[test]
    fn tiny_images_do_not_panic() {
        assert!(Thumbnail::from_rgba(&solid(1, 1, 50), 1, 1).is_some());
        assert!(Thumbnail::from_rgba(&solid(7, 3, 50), 7, 3).is_some());
    }
}
