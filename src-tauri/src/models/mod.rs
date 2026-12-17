//! Talking to AI models.
//!
//! A [`Planner`] looks at a screenshot and the user's goal and answers with [`PlanStep`]s. The
//! answer is **streamed**: each step is sent the moment the model finishes writing it, so the
//! agent can act on step one while the model is still finishing the reply.
//!
//! A [`ProgressJudge`] answers a smaller question after the agent has acted: "is the goal
//! already reached?". It runs alongside the planner so a finished task ends sooner.
//!
//! Each provider gets its own adapter (Gemini first); the rest of the app never sees
//! provider-specific formats.

pub mod gemini;
mod gemini_connection;
mod gemini_judge;
mod progress;

use crate::capture::Frame;
use crate::commands::Command;
use async_trait::async_trait;
use std::time::Duration;
use tokio::sync::mpsc;
use tokio_util::sync::CancellationToken;

pub use gemini_connection::{GeminiConnection, SharedConnection};
pub use gemini_judge::GeminiJudge;
pub use progress::{ProgressJudge, ProgressRequest, ProgressVerdict};

/// Everything a planner needs for one turn. Planners keep no memory between turns: whatever the
/// model should know about earlier turns is in this request.
#[derive(Debug)]
pub struct TurnRequest<'a> {
    /// What the user asked for.
    pub goal: &'a str,
    /// The current screen.
    pub frame: &'a Frame,
    /// Actions BlueDive really performed so far in this run, oldest first (`click 500 500`).
    pub actions_taken: &'a [String],
    /// Observations about the last turn that the model could not see itself, for example
    /// "the screen did not change after your last action".
    pub notes: &'a [String],
}

/// One finished step of the model's answer: the commands for a single action it asked for.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct PlanStep {
    /// Commands in the order they should run. May be empty (e.g. the model "took a screenshot").
    pub commands: Vec<Command>,
    /// Set when the model itself flagged this step as needing the user's approval.
    pub confirm_reason: Option<String>,
    /// Set when the model's own safety system *blocked* the action. The action is not included
    /// in `commands`, and the run must stop.
    pub blocked_reason: Option<String>,
}

/// Why a model call failed. Messages never include the API key or screenshot data.
#[derive(Debug, thiserror::Error)]
pub enum ModelError {
    #[error("could not reach the model: {0}")]
    Network(String),
    #[error("the model service returned HTTP {status}: {body}")]
    Status { status: u16, body: String },
    /// The service accepted the request but reported a problem part-way (e.g. overloaded).
    /// The API key has used up its allowance (requests per minute or per day). `retry_after` is
    /// how long Google says to wait, when it says.
    #[error("the model service is limiting how often this API key can be used (HTTP 429)")]
    RateLimited { retry_after: Option<Duration> },
    #[error("the model service reported an error ({code}): {message}")]
    Service { code: String, message: String },
    #[error("unexpected response from the model: {0}")]
    BadResponse(String),
    #[error("no API key is saved for this provider")]
    MissingKey,
    #[error("the request was cancelled")]
    Cancelled,
}

impl ModelError {
    /// True for failures that are usually gone a moment later (overload, rate limits), so one
    /// retry is worthwhile.
    pub fn is_transient(&self) -> bool {
        match self {
            // Rate limits are not listed: the connection has already waited and retried once
            // when the wait was short, and a longer wait should be shown to the user instead.
            Self::Status { status, .. } => *status >= 500,
            Self::Service { code, .. } => {
                let code = code.to_ascii_lowercase();
                ["unavailable", "exhausted", "rate", "overloaded", "internal"]
                    .iter()
                    .any(|word| code.contains(word))
            }
            _ => false,
        }
    }
}

/// A model that can plan the next steps of a task.
#[async_trait]
pub trait Planner: Send + Sync {
    /// Plans the next turn, sending each [`PlanStep`] through `out` as soon as it is complete.
    ///
    /// Returns when the model has finished its answer. Must return promptly with
    /// [`ModelError::Cancelled`] when `cancel` fires or when `out` has no receiver any more
    /// (the agent has stopped listening).
    async fn next_turn(
        &self,
        request: &TurnRequest<'_>,
        out: mpsc::Sender<PlanStep>,
        cancel: &CancellationToken,
    ) -> Result<(), ModelError>;
}
