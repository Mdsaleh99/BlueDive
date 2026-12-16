//! Talking to AI models.
//!
//! A [`Planner`] looks at a screenshot and the user's goal and answers with [`Command`]s.
//! Each provider gets its own adapter (Gemini first); the rest of the app never sees
//! provider-specific formats.

pub mod gemini;

use crate::capture::Frame;
use crate::commands::Command;
use async_trait::async_trait;
use tokio_util::sync::CancellationToken;

/// Everything a planner needs for one turn.
#[derive(Debug)]
pub struct TurnRequest<'a> {
    /// What the user asked for.
    pub goal: &'a str,
    /// The current screen.
    pub frame: &'a Frame,
}

/// What the planner wants done next.
#[derive(Debug, Clone, Default)]
pub struct TurnResponse {
    /// Commands in the order they should run. May be empty.
    pub commands: Vec<Command>,
    /// Set when the model itself flagged the step as needing the user's approval.
    pub confirm_reason: Option<String>,
}

/// Why a model call failed. Messages never include the API key or screenshot data.
#[derive(Debug, thiserror::Error)]
pub enum ModelError {
    #[error("could not reach the model: {0}")]
    Network(String),
    #[error("the model service returned HTTP {status}: {body}")]
    Status { status: u16, body: String },
    #[error("unexpected response from the model: {0}")]
    BadResponse(String),
    #[error("no API key is saved for this provider")]
    MissingKey,
    #[error("the request was cancelled")]
    Cancelled,
}

/// A model that can plan the next steps of a task.
#[async_trait]
pub trait Planner: Send + Sync {
    /// Forgets any conversation state. Called once at the start of every run.
    fn reset(&self) {}

    /// Plans the next turn. Must return promptly with [`ModelError::Cancelled`] when `cancel`
    /// fires.
    async fn next_turn(
        &self,
        request: &TurnRequest<'_>,
        cancel: &CancellationToken,
    ) -> Result<TurnResponse, ModelError>;
}
