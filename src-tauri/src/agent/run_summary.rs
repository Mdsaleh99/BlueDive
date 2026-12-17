//! A one-line account of how long a run took, so speed can be measured instead of guessed.
//!
//! The summary holds numbers and one yes/no flag, never the goal, the screen or anything the
//! user said, so it is safe to show and to share.

use serde::Serialize;
use std::time::Duration;

/// What one run cost, sent to the interface just before the run's final event.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RunSummary {
    /// From the start of the run until it ended, not counting the moment the last action stays
    /// on screen afterwards.
    pub total_ms: u64,
    /// From the start of the run until the first action was performed or shown. `None` if the
    /// run never acted.
    pub first_action_ms: Option<u64>,
    /// How many times the planning loop saw the screen.
    pub turns: u32,
    /// Calls to the model: one per turn, plus one per progress check. Zero for a quick action.
    pub model_calls: u32,
    /// True if the model had to plan before the first action; false for a quick action.
    pub used_model_for_first_action: bool,
}

/// Collects the numbers behind a [`RunSummary`] while a run is going.
#[derive(Debug, Default)]
pub(super) struct RunTally {
    first_action: Option<Duration>,
    turns: u32,
    model_calls: u32,
    first_action_used_model: bool,
}

impl RunTally {
    /// A quick action (an app opened, a key pressed) acted without asking the model.
    pub fn note_quick_action(&mut self, since_start: Duration) {
        self.first_action.get_or_insert(since_start);
    }

    /// One planning turn happened. `checked_progress` is true if a second model call judged
    /// whether the goal was already reached. `first_action_since_start` is when this turn's first
    /// action arrived, if one did.
    pub fn note_turn(
        &mut self,
        checked_progress: bool,
        first_action_since_start: Option<Duration>,
    ) {
        self.turns += 1;
        self.model_calls += 1 + u32::from(checked_progress);
        if self.first_action.is_none()
            && let Some(arrived) = first_action_since_start
        {
            self.first_action = Some(arrived);
            self.first_action_used_model = true;
        }
    }

    pub fn into_summary(self, total: Duration) -> RunSummary {
        RunSummary {
            total_ms: super::events::millis(total),
            first_action_ms: self.first_action.map(super::events::millis),
            turns: self.turns,
            model_calls: self.model_calls,
            used_model_for_first_action: self.first_action_used_model,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_summary_counts_turns_and_model_calls() {
        let mut tally = RunTally::default();
        tally.note_turn(false, Some(Duration::from_millis(4_200)));
        tally.note_turn(true, Some(Duration::from_millis(9_000)));
        let summary = tally.into_summary(Duration::from_millis(12_000));
        assert_eq!(summary.turns, 2);
        assert_eq!(summary.model_calls, 3);
        assert_eq!(summary.total_ms, 12_000);
        // The first action is the earliest one, not the latest.
        assert_eq!(summary.first_action_ms, Some(4_200));
        assert!(summary.used_model_for_first_action);
    }

    #[test]
    fn a_quick_action_reports_zero_model_calls() {
        let mut tally = RunTally::default();
        tally.note_quick_action(Duration::from_millis(300));
        let summary = tally.into_summary(Duration::from_millis(320));
        assert_eq!(summary.model_calls, 0);
        assert_eq!(summary.turns, 0);
        assert_eq!(summary.first_action_ms, Some(300));
        assert!(!summary.used_model_for_first_action);
    }

    #[test]
    fn a_run_that_never_acted_has_no_first_action() {
        let mut tally = RunTally::default();
        tally.note_turn(false, None);
        assert_eq!(
            tally.into_summary(Duration::from_millis(5)).first_action_ms,
            None
        );
    }

    #[test]
    fn the_summary_contains_only_numbers_and_a_flag() {
        let summary = RunTally::default().into_summary(Duration::from_millis(7));
        let json = serde_json::to_value(summary).unwrap();
        let fields = json.as_object().unwrap();
        assert_eq!(fields.len(), 5);
        for (name, value) in fields {
            assert!(
                value.is_number() || value.is_boolean() || value.is_null(),
                "{name} must be a number, a flag or empty"
            );
        }
        assert_eq!(json["totalMs"], 7);
    }
}
