//! Hard limits and tuning values that keep a run from looping, hanging or running up a bill.
//!
//! They are named constants in one place so they are easy to find, review and tune.

use std::time::Duration;

// --- Bounds on a run ---

/// Most turns (screenshot -> plan -> act) a single goal may take.
pub const MAX_STEPS: u32 = 40;
/// Most commands carried out from one model answer; extras are dropped with a visible note.
pub const MAX_COMMANDS_PER_TURN: usize = 6;
/// Longest wait for the model to answer one turn.
pub const MODEL_TIMEOUT: Duration = Duration::from_secs(60);
/// Longest wait for the user to answer a confirmation. No answer counts as "no".
pub const CONFIRM_TIMEOUT: Duration = Duration::from_secs(30);
/// How long the last action stays on screen after a run ends by itself, so a preview that is
/// over in a blink can still be seen. Stopping or taking over clears it at once.
pub const PREVIEW_LINGER: Duration = Duration::from_millis(1_500);
/// Longest wait when delivering the final "finished" event to the user interface.
pub const FINAL_EVENT_TIMEOUT: Duration = Duration::from_secs(1);
/// Steps the planner may have finished but the agent has not yet picked up. Small on purpose:
/// if the agent is busy acting, the planner waits instead of piling up work.
pub const PLAN_CHANNEL_CAPACITY: usize = 16;
/// How many of the latest performed actions are repeated to the model each turn.
pub const MAX_ACTION_HISTORY: usize = 12;

// --- Waiting for the screen to react (see `settle.rs`) ---

/// How often the screen is checked while waiting for it to react or calm down.
pub const SETTLE_POLL_INTERVAL: Duration = Duration::from_millis(60);
/// Longest wait for the screen to show *any* reaction. A screen that has not reacted by now
/// most likely will not.
pub const SETTLE_RESPONSE_TIMEOUT: Duration = Duration::from_millis(1_500);
/// Longest total wait for the screen to calm down. Videos and animations never do.
pub const SETTLE_TIMEOUT: Duration = Duration::from_secs(4);
/// How many checks in a row must show no change before the screen counts as calm.
pub const SETTLE_QUIET_POLLS: u32 = 2;

// --- Noticing that a plan went stale or a run is going nowhere ---

/// If this share of the screen (0.0 to 1.0) changed while the model was planning, the plan was
/// made for a screen that no longer exists, so the turn is planned again. Smaller changes (a
/// clock, a blinking caret, a notification badge) are ignored.
pub const REPLAN_MIN_SHARE: f32 = 0.02;
/// How many turns in a row may be thrown away as stale before the next plan is carried out
/// anyway. Without this, a screen that is always moving (a video) would never be acted on.
pub const MAX_CONSECUTIVE_REPLANS: u32 = 2;
/// A screen has "not changed" between two turns if at most this many of its grid cells differ.
pub const UNCHANGED_MAX_CELLS: usize = 2;
/// How many identical turns on an unchanged screen count as "stuck".
pub const STUCK_REPEATS: u32 = 3;

// --- The progress check (see `turn.rs`) ---

/// Longest time the first action of a turn is held back while the progress check is still
/// thinking. A check that is slower than this is ignored for the turn.
pub const PROGRESS_HOLD: Duration = Duration::from_millis(500);
/// How sure the progress check must be before it ends the run on its own.
pub const EARLY_DONE_CONFIDENCE: f32 = 0.8;
