//! Everything voice can fail at, in words a person can act on.
//!
//! Messages never contain audio, transcripts or API keys.

/// Why a voice operation failed.
#[derive(Debug, thiserror::Error)]
pub enum VoiceError {
    /// The saved voice settings could not be read or written.
    #[error("could not use the saved voice settings: {0}")]
    Settings(String),
    /// Sound could not be converted to the format speech engines need.
    #[error("could not prepare the sound: {0}")]
    Audio(String),
}
