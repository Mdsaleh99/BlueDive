//! Hard limits that keep a run from looping, hanging or running up a bill.
//!
//! They are named constants in one place so they are easy to find, review and tune.

use std::time::Duration;

/// Most turns (screenshot -> plan -> act) a single goal may take.
pub const MAX_STEPS: u32 = 40;
/// Most commands carried out from one model answer; extras are dropped with a visible note.
pub const MAX_COMMANDS_PER_TURN: usize = 6;
/// Longest wait for the model to answer one turn.
pub const MODEL_TIMEOUT: Duration = Duration::from_secs(60);
/// Steps the planner may have finished but the agent has not yet picked up. Small on purpose:
/// if the agent is busy acting, the planner waits instead of piling up work.
pub const PLAN_CHANNEL_CAPACITY: usize = 16;
/// Pause after an acting turn so the screen can react before the next screenshot.
pub const SETTLE_WAIT: Duration = Duration::from_millis(350);
/// Longest wait for the user to answer a confirmation. No answer counts as "no".
pub const CONFIRM_TIMEOUT: Duration = Duration::from_secs(30);
/// How many identical turns on an unchanged screen count as "stuck".
pub const STUCK_REPEATS: u32 = 3;
/// Longest wait when delivering the final "finished" event to the user interface.
pub const FINAL_EVENT_TIMEOUT: Duration = Duration::from_secs(1);
