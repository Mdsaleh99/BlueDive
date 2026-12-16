//! Stopping the agent from repeating itself.
//!
//! A model that sees an unchanged screen often tries the very same thing again. Doing it again
//! cannot help, so [`RepeatGuard`] does two things:
//!
//! 1. It names the commands that would repeat the previous turn on a screen that still looks
//!    the same, so the agent can skip them and tell the model why.
//! 2. It counts identical turns in a row, and reports "stuck" when it is clearly going nowhere.

use super::limits::{STUCK_REPEATS, UNCHANGED_MAX_CELLS};
use crate::capture::Thumbnail;

/// What the previous turn looked like: the screen the model saw and the commands it chose.
#[derive(Debug)]
struct PastTurn {
    screen: Thumbnail,
    lines: Vec<String>,
}

/// Remembers the last turn and counts identical ones.
#[derive(Debug, Default)]
pub struct RepeatGuard {
    last_turn: Option<PastTurn>,
    identical_turns: u32,
}

/// True if two screens look the same for practical purposes.
fn looks_unchanged(before: &Thumbnail, after: &Thumbnail) -> bool {
    before.changed_cells(after) <= UNCHANGED_MAX_CELLS
}

impl RepeatGuard {
    /// The commands of the previous turn, if the screen `now` still looks like it did when
    /// they ran. Running the same command at the same position again would change nothing,
    /// so the agent skips it. Empty when the screen changed.
    pub fn lines_to_block(&self, now: &Thumbnail) -> &[String] {
        match &self.last_turn {
            Some(past) if looks_unchanged(&past.screen, now) => &past.lines,
            _ => &[],
        }
    }

    /// Records a finished turn. Returns true once the same commands have been chosen
    /// [`STUCK_REPEATS`] turns in a row on a screen that never changed.
    pub fn finish_turn(&mut self, screen: Thumbnail, lines: Vec<String>) -> bool {
        let repeated = self.last_turn.as_ref().is_some_and(|past| {
            !lines.is_empty() && past.lines == lines && looks_unchanged(&past.screen, &screen)
        });
        self.identical_turns = if repeated {
            self.identical_turns + 1
        } else {
            1
        };
        self.last_turn = Some(PastTurn { screen, lines });
        self.identical_turns >= STUCK_REPEATS
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn lines(list: &[&str]) -> Vec<String> {
        list.iter().map(|line| (*line).to_string()).collect()
    }

    fn screen(level: u8) -> Thumbnail {
        Thumbnail::uniform(level)
    }

    #[test]
    fn nothing_is_blocked_before_the_first_turn() {
        let guard = RepeatGuard::default();
        assert!(guard.lines_to_block(&screen(0)).is_empty());
    }

    #[test]
    fn the_previous_commands_are_blocked_while_the_screen_looks_the_same() {
        let mut guard = RepeatGuard::default();
        guard.finish_turn(screen(0), lines(&["click 1 1"]));
        assert_eq!(guard.lines_to_block(&screen(0)), &lines(&["click 1 1"])[..]);
    }

    #[test]
    fn a_changed_screen_blocks_nothing() {
        let mut guard = RepeatGuard::default();
        guard.finish_turn(screen(0), lines(&["click 1 1"]));
        assert!(guard.lines_to_block(&screen(200)).is_empty());
    }

    #[test]
    fn the_third_identical_turn_on_an_unchanged_screen_is_stuck() {
        let mut guard = RepeatGuard::default();
        assert!(!guard.finish_turn(screen(0), lines(&["click 1 1"])));
        assert!(!guard.finish_turn(screen(0), lines(&["click 1 1"])));
        assert!(guard.finish_turn(screen(0), lines(&["click 1 1"])));
    }

    #[test]
    fn a_changed_screen_resets_the_count() {
        let mut guard = RepeatGuard::default();
        guard.finish_turn(screen(0), lines(&["click 1 1"]));
        guard.finish_turn(screen(0), lines(&["click 1 1"]));
        assert!(!guard.finish_turn(screen(200), lines(&["click 1 1"])));
    }

    #[test]
    fn different_commands_reset_the_count() {
        let mut guard = RepeatGuard::default();
        guard.finish_turn(screen(0), lines(&["click 1 1"]));
        guard.finish_turn(screen(0), lines(&["click 1 1"]));
        assert!(!guard.finish_turn(screen(0), lines(&["click 2 2"])));
    }

    #[test]
    fn empty_turns_are_never_counted_as_repeats() {
        let mut guard = RepeatGuard::default();
        for _ in 0..5 {
            assert!(!guard.finish_turn(screen(0), Vec::new()));
        }
    }
}
