//! Bookkeeping for keys and mouse buttons that are currently held down.
//!
//! If a run is cancelled between "press" and "release", something would stay stuck down (a
//! very bad experience: imagine Ctrl stuck on). The driver records every press here and
//! releases whatever is left in [`HeldTracker::drain_reversed`].

use crate::commands::Button;
use std::sync::{Mutex, PoisonError};

/// One thing that can be held down.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Held {
    /// A keyboard key, by virtual-key code.
    Key(u16),
    /// A mouse button.
    Mouse(Button),
}

/// Thread-safe list of currently held inputs, in the order they were pressed.
#[derive(Debug, Default)]
pub struct HeldTracker {
    held: Mutex<Vec<Held>>,
}

impl HeldTracker {
    /// Records a press. Pressing something already held is a no-op.
    pub fn press(&self, item: Held) {
        let mut held = self.held.lock().unwrap_or_else(PoisonError::into_inner);
        if !held.contains(&item) {
            held.push(item);
        }
    }

    /// Records a release.
    pub fn release(&self, item: Held) {
        let mut held = self.held.lock().unwrap_or_else(PoisonError::into_inner);
        held.retain(|h| *h != item);
    }

    /// Empties the list and returns what was held, most recently pressed first (so modifiers
    /// pressed first are released last).
    pub fn drain_reversed(&self) -> Vec<Held> {
        let mut held = self.held.lock().unwrap_or_else(PoisonError::into_inner);
        let mut items = std::mem::take(&mut *held);
        items.reverse();
        items
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn drain_returns_everything_most_recent_first() {
        let tracker = HeldTracker::default();
        tracker.press(Held::Key(0x11));
        tracker.press(Held::Key(0x53));
        tracker.press(Held::Mouse(Button::Left));
        assert_eq!(
            tracker.drain_reversed(),
            vec![Held::Mouse(Button::Left), Held::Key(0x53), Held::Key(0x11)]
        );
        assert!(tracker.drain_reversed().is_empty());
    }

    #[test]
    fn released_items_are_not_drained() {
        let tracker = HeldTracker::default();
        tracker.press(Held::Key(0x41));
        tracker.release(Held::Key(0x41));
        assert!(tracker.drain_reversed().is_empty());
    }

    #[test]
    fn pressing_twice_records_once() {
        let tracker = HeldTracker::default();
        tracker.press(Held::Key(0x41));
        tracker.press(Held::Key(0x41));
        assert_eq!(tracker.drain_reversed().len(), 1);
    }
}
