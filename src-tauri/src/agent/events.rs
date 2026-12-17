//! What the agent tells the outside world: why a run ended, progress events for the interface,
//! and the question it asks the user before risky actions.

use super::run_summary::RunSummary;
use async_trait::async_trait;
use serde::Serialize;
use std::time::Duration;
use tokio::sync::mpsc;
use tokio_util::sync::CancellationToken;

/// Why a run ended. Sent to the interface as the final event.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "kind", content = "detail", rename_all = "camelCase")]
pub enum StopReason {
    /// The goal was reached: the model said so, or the progress check saw it on screen.
    Done(String),
    /// Preview only or Show me how: one planning turn was shown and nothing was performed.
    DryRunComplete,
    /// The user stopped the run (stop button or Esc twice).
    Stopped,
    /// The user touched the mouse or keyboard, which hands control back to them.
    UserTookOver,
    /// The model stopped to ask the user something. The text is the question.
    NeedsInput(String),
    /// The model's own safety system blocked an action, for example because it found hidden
    /// instructions on the screen. The text is its explanation.
    Blocked(String),
    /// The user said no to a confirmation, or did not answer in time.
    Declined,
    /// The step limit was reached.
    MaxSteps,
    /// The same action kept failing to change the screen.
    Stuck,
    /// The API key hit its request limit. The number is how many seconds Google says to wait,
    /// when it says.
    RateLimited(Option<u64>),
    ModelError(String),
    CaptureError(String),
    InputError(String),
}

/// Progress messages for the user interface. Commands are sent as their text form.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(
    tag = "type",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
pub enum Event {
    Step {
        n: u32,
    },
    Planned {
        commands: Vec<String>,
    },
    /// Performed for real.
    Executed {
        command: String,
    },
    /// Preview only or Show me how: this is what would have happened.
    Simulated {
        command: String,
    },
    /// Preview only or Show me how: this is what would have needed approval.
    WouldAsk {
        command: String,
        reason: String,
    },
    /// Waiting for the user's yes or no.
    NeedsConfirm {
        command: String,
        reason: String,
    },
    /// One step at a time: this step was shown, and the run waits for the user to press Next.
    NeedsStep {
        command: String,
    },
    /// Refused by the safety gate.
    Denied {
        command: String,
        reason: String,
    },
    Say {
        text: String,
    },
    /// Where the time of one turn went, in milliseconds.
    Timing {
        step: u32,
        /// Capturing and encoding the screenshot.
        see_ms: u64,
        /// From sending the request until the first action arrived (upload plus thinking).
        first_action_ms: Option<u64>,
        /// Until the model had finished its whole answer.
        plan_ms: u64,
        /// Time spent performing actions.
        act_ms: u64,
        /// Time spent waiting for the screen to react and calm down after acting.
        settle_ms: u64,
    },
    /// How long the run took, in numbers only. Sent just before `Finished`.
    Summary(RunSummary),
    Finished {
        reason: StopReason,
    },
}

/// Asks the user for a yes or no. The real implementation shows a dialog.
#[async_trait]
pub trait Confirmer: Send + Sync {
    /// Returns true only if the user explicitly approves. Must return promptly (with `false`)
    /// when `cancel` fires.
    async fn confirm(&self, command: &str, reason: &str, cancel: &CancellationToken) -> bool;
}

/// Waits for the user to move a one-step-at-a-time run on. The real implementation listens for
/// the Next button.
#[async_trait]
pub trait Stepper: Send + Sync {
    /// Returns true only if the user pressed Next. Must return promptly (with `false`) when
    /// `cancel` fires.
    async fn wait_for_next(&self, command: &str, cancel: &CancellationToken) -> bool;
}

/// Delivers an event. Returns false if the run was cancelled or the receiver is gone, in which
/// case the caller must stop. Waiting on a full channel is cancel-safe, so a slow interface
/// can never deadlock the loop.
pub(super) async fn emit(
    events: &mpsc::Sender<Event>,
    cancel: &CancellationToken,
    event: Event,
) -> bool {
    tokio::select! {
        biased;
        () = cancel.cancelled() => false,
        sent = events.send(event) => sent.is_ok(),
    }
}

/// Whole milliseconds, saturating instead of wrapping.
pub(super) fn millis(duration: Duration) -> u64 {
    u64::try_from(duration.as_millis()).unwrap_or(u64::MAX)
}
