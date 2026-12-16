//! Talking to AI models.
//!
//! A [`Planner`] looks at a screenshot and the user's goal and answers with [`PlanStep`]s. The
//! answer is **streamed**: each step is sent the moment the model finishes writing it, so the
//! agent can act on step one while the model is still finishing the reply.
//!
//! Each provider gets its own adapter (Gemini first); the rest of the app never sees
//! provider-specific formats.

pub mod gemini;

use crate::capture::Frame;
use crate::commands::Command;
use async_trait::async_trait;
use tokio::sync::mpsc;
use tokio_util::sync::CancellationToken;

/// Everything a planner needs for one turn.
#[derive(Debug)]
pub struct TurnRequest<'a> {
    /// What the user asked for.
    pub goal: &'a str,
    /// The current screen.
    pub frame: &'a Frame,
}

/// One finished step of the model's answer: the commands for a single action it asked for.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct PlanStep {
    /// Commands in the order they should run. May be empty (e.g. the model "took a screenshot").
    pub commands: Vec<Command>,
    /// Set when the model itself flagged this step as needing the user's approval.
    pub confirm_reason: Option<String>,
}

/// Why a model call failed. Messages never include the API key or screenshot data.
#[derive(Debug, thiserror::Error)]
pub enum ModelError {
    #[error("could not reach the model: {0}")]
    Network(String),
    #[error("the model service returned HTTP {status}: {body}")]
    Status { status: u16, body: String },
    /// The service accepted the request but reported a problem part-way (e.g. overloaded).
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
            Self::Status { status, .. } => *status == 429 || *status >= 500,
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
    /// Forgets any conversation state. Called once at the start of every run.
    fn reset(&self) {}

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
