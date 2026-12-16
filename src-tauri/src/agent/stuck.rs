//! Detecting a run that is going nowhere.
//!
//! If the model keeps asking for the same thing while the screen does not change, something is
//! wrong (a click that does nothing, a dialog that never opens). Stopping early saves money and
//! prevents a runaway loop.

use super::limits::STUCK_REPEATS;

/// Counts consecutive identical turns.
#[derive(Debug, Default)]
pub struct StuckDetector {
    last: Option<(u64, Vec<String>)>,
    repeats: u32,
}

impl StuckDetector {
    pub fn new() -> Self {
        Self::default()
    }

    /// Records a turn: the fingerprint of the screen the model saw and the commands it chose.
    /// Returns true once the same pair has been seen [`STUCK_REPEATS`] times in a row.
    pub fn observe(&mut self, screen_hash: u64, commands: &[String]) -> bool {
        let same = self.last.as_ref().is_some_and(|(hash, previous)| {
            *hash == screen_hash && previous.as_slice() == commands
        });
        if same {
            self.repeats += 1;
        } else {
            self.repeats = 1;
            self.last = Some((screen_hash, commands.to_vec()));
        }
        self.repeats >= STUCK_REPEATS
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cmds(list: &[&str]) -> Vec<String> {
        list.iter().map(|c| (*c).to_string()).collect()
    }

    #[test]
    fn third_identical_turn_is_stuck() {
        let mut detector = StuckDetector::new();
        assert!(!detector.observe(1, &cmds(&["click 1 1"])));
        assert!(!detector.observe(1, &cmds(&["click 1 1"])));
        assert!(detector.observe(1, &cmds(&["click 1 1"])));
    }

    #[test]
    fn a_changed_screen_resets_the_count() {
        let mut detector = StuckDetector::new();
        detector.observe(1, &cmds(&["click 1 1"]));
        detector.observe(1, &cmds(&["click 1 1"]));
        assert!(!detector.observe(2, &cmds(&["click 1 1"])));
    }

    #[test]
    fn different_commands_reset_the_count() {
        let mut detector = StuckDetector::new();
        detector.observe(1, &cmds(&["click 1 1"]));
        detector.observe(1, &cmds(&["click 1 1"]));
        assert!(!detector.observe(1, &cmds(&["click 2 2"])));
    }
}
