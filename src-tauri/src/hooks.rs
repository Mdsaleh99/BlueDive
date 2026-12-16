//! Esc-twice detection.
//!
//! [`EscDetector`] is pure logic (easy to test). The Windows hook that feeds it key presses
//! lives in [`crate::win::hook`].

use std::time::{Duration, Instant};

/// Two Escape presses closer together than this count as "Esc twice".
pub const ESC_DOUBLE_PRESS_WINDOW: Duration = Duration::from_millis(600);

/// Remembers the previous Escape press and reports when a second one follows quickly.
#[derive(Debug)]
pub struct EscDetector {
    window: Duration,
    last_press: Option<Instant>,
}

impl Default for EscDetector {
    fn default() -> Self {
        Self {
            window: ESC_DOUBLE_PRESS_WINDOW,
            last_press: None,
        }
    }
}

impl EscDetector {
    /// Records an Escape key-down at `now`. Returns true when this is the second press inside
    /// the window. After a trigger the detector resets, so a third press starts a new pair.
    pub fn on_escape_down(&mut self, now: Instant) -> bool {
        match self.last_press {
            Some(previous) if now.saturating_duration_since(previous) <= self.window => {
                self.last_press = None;
                true
            }
            _ => {
                self.last_press = Some(now);
                false
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn two_quick_presses_trigger() {
        let mut detector = EscDetector::default();
        let start = Instant::now();
        assert!(!detector.on_escape_down(start));
        assert!(detector.on_escape_down(start + Duration::from_millis(300)));
    }

    #[test]
    fn slow_presses_do_not_trigger() {
        let mut detector = EscDetector::default();
        let start = Instant::now();
        assert!(!detector.on_escape_down(start));
        assert!(!detector.on_escape_down(start + Duration::from_millis(900)));
    }

    #[test]
    fn a_third_press_starts_a_new_pair() {
        let mut detector = EscDetector::default();
        let start = Instant::now();
        assert!(!detector.on_escape_down(start));
        assert!(detector.on_escape_down(start + Duration::from_millis(100)));
        assert!(!detector.on_escape_down(start + Duration::from_millis(200)));
        assert!(detector.on_escape_down(start + Duration::from_millis(300)));
    }

    #[test]
    fn a_clock_that_goes_backwards_does_not_panic() {
        let mut detector = EscDetector::default();
        let start = Instant::now();
        let _ = detector.on_escape_down(start + Duration::from_secs(1));
        let _ = detector.on_escape_down(start);
    }
}
