//! One error type for everything the UI can see.
//!
//! Each subsystem has its own precise error enum (so code can react to specific failures).
//! They all convert into [`AppError`], which serialises to a plain string for the web view.
//! Secrets are never part of an error message.

use serde::{Serialize, Serializer};

/// Any failure that can reach the user interface.
#[derive(Debug, thiserror::Error)]
pub enum AppError {
    #[error("model: {0}")]
    Model(#[from] crate::models::ModelError),
    #[error("screen capture: {0}")]
    Capture(#[from] crate::capture::CaptureError),
    #[error("input: {0}")]
    Input(#[from] crate::input::InputError),
    #[error("secret store: {0}")]
    Secret(#[from] crate::secrets::SecretError),
    #[error("voice: {0}")]
    Voice(#[from] crate::voice::VoiceError),
    #[error("{0}")]
    Message(String),
}

impl Serialize for AppError {
    /// Tauri sends command errors to JavaScript; a readable string is all the UI needs.
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(&self.to_string())
    }
}
