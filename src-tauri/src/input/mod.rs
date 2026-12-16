//! Performing commands on the real computer.
//!
//! The [`Input`] trait is the only thing the agent loop knows about. The real implementation
//! ([`sendinput::SendInputDriver`]) uses the Windows `SendInput` API; tests use a fake.

mod held;
pub mod keys;
pub mod sendinput;

use crate::commands::Command;
use crate::geometry::ScreenMetrics;
use async_trait::async_trait;

pub use sendinput::SendInputDriver;

/// Why an input command failed.
#[derive(Debug, thiserror::Error)]
pub enum InputError {
    #[error("unknown key name `{0}`")]
    UnknownKey(String),
    #[error("{0}")]
    Os(String),
}

/// Something that can carry out commands on the computer.
#[async_trait]
pub trait Input: Send + Sync {
    /// Performs one action command. Non-action commands (say, wait, done) are ignored.
    ///
    /// If the returned future is dropped part-way (the run was cancelled), keys or buttons
    /// may still be held down; callers must then call [`Input::release_all`].
    async fn perform(&self, command: &Command, metrics: &ScreenMetrics) -> Result<(), InputError>;

    /// Releases every key and mouse button this driver pressed and has not yet released.
    /// Safe to call at any time, any number of times.
    fn release_all(&self);
}
