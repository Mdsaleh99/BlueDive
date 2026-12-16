//! Deciding when the user wants control back.
//!
//! Two pieces of pure logic (easy to test), fed by the Windows hooks in [`crate::win::hook`]:
//!
//! - [`EscDetector`]: pressing Escape twice quickly is the emergency stop.
//! - [`TakeoverDetector`]: any real keypress, mouse click or scroll, or a decisive sweep of the
//!   mouse, means the user has taken over, so the agent must get out of the way. Input that
//!   BlueDive itself sends is never reported here.

use std::time::{Duration, Instant};

/// A mouse sweep counts as taking over once the pointer has travelled this many pixels...
pub const TAKEOVER_MOVE_DISTANCE: u32 = 120;
/// ...within this long. Slow drift or a nudge of the desk does not count.
pub const TAKEOVER_MOVE_WINDOW: Duration = Duration::from_millis(300);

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

/// One real (not injected) piece of input from the user.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UserInput {
    /// A key other than Escape went down.
    Key,
    /// A mouse button went down.
    MouseButton,
    /// The wheel turned.
    Wheel,
    /// The pointer is now at this screen position.
    MouseMoved { x: i32, y: i32 },
}

/// Decides, input by input, whether the user has taken over.
#[derive(Debug, Default)]
pub struct TakeoverDetector {
    last_position: Option<(i32, i32)>,
    /// Pixels travelled since `sweep_started`.
    travelled: u32,
    sweep_started: Option<Instant>,
}

impl TakeoverDetector {
    /// Records `input` at `now`. Returns true when the user has taken over. After a takeover
    /// the detector starts counting afresh.
    pub fn on_input(&mut self, input: UserInput, now: Instant) -> bool {
        let UserInput::MouseMoved { x, y } = input else {
            return true;
        };

        let previous = self.last_position.replace((x, y));
        // The first position only says where the pointer is; there is no movement yet.
        let Some((previous_x, previous_y)) = previous else {
            return false;
        };
        let started_recently = self
            .sweep_started
            .is_some_and(|start| now.saturating_duration_since(start) <= TAKEOVER_MOVE_WINDOW);
        if !started_recently {
            self.sweep_started = Some(now);
            self.travelled = 0;
        }
        self.travelled = self
            .travelled
            .saturating_add(x.abs_diff(previous_x) + y.abs_diff(previous_y));

        if self.travelled >= TAKEOVER_MOVE_DISTANCE {
            self.travelled = 0;
            self.sweep_started = None;
            return true;
        }
        false
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn moved(x: i32, y: i32) -> UserInput {
        UserInput::MouseMoved { x, y }
    }

    #[test]
    fn any_key_click_or_scroll_is_a_takeover() {
        let mut detector = TakeoverDetector::default();
        let now = Instant::now();
        assert!(detector.on_input(UserInput::Key, now));
        assert!(detector.on_input(UserInput::MouseButton, now));
        assert!(detector.on_input(UserInput::Wheel, now));
    }

    #[test]
    fn the_first_pointer_position_is_not_movement() {
        let mut detector = TakeoverDetector::default();
        assert!(!detector.on_input(moved(500, 500), Instant::now()));
    }

    #[test]
    fn a_small_nudge_is_not_a_takeover() {
        let mut detector = TakeoverDetector::default();
        let start = Instant::now();
        detector.on_input(moved(500, 500), start);
        assert!(!detector.on_input(moved(505, 503), start + Duration::from_millis(10)));
    }

    #[test]
    fn a_quick_sweep_is_a_takeover() {
        let mut detector = TakeoverDetector::default();
        let start = Instant::now();
        detector.on_input(moved(500, 500), start);
        assert!(!detector.on_input(moved(540, 500), start + Duration::from_millis(20)));
        assert!(!detector.on_input(moved(580, 500), start + Duration::from_millis(40)));
        assert!(detector.on_input(moved(640, 500), start + Duration::from_millis(60)));
    }

    #[test]
    fn slow_drift_adds_up_to_nothing() {
        let mut detector = TakeoverDetector::default();
        let start = Instant::now();
        detector.on_input(moved(0, 0), start);
        // 30 pixels every half second never reaches 120 pixels inside one window.
        for step in 1..20 {
            let at = start + Duration::from_millis(500 * step);
            assert!(!detector.on_input(moved(30 * step as i32, 0), at));
        }
    }

    #[test]
    fn counting_starts_afresh_after_a_takeover() {
        let mut detector = TakeoverDetector::default();
        let start = Instant::now();
        detector.on_input(moved(0, 0), start);
        assert!(detector.on_input(moved(200, 0), start + Duration::from_millis(10)));
        assert!(!detector.on_input(moved(210, 0), start + Duration::from_millis(20)));
    }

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
