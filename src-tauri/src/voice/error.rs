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
    /// A model id that is not in the catalog.
    #[error("there is no speech model called \"{0}\"")]
    UnknownModel(String),
    /// A model file or folder could not be read, written or removed.
    #[error("could not use the speech model files: {0}")]
    Storage(String),
    /// A model could not be downloaded.
    #[error("could not download the speech model: {0}")]
    Download(String),
    /// The user cancelled a model download.
    #[error("the download was cancelled")]
    DownloadCancelled,
    /// Nothing is available to turn speech into words.
    #[error("No speech model is installed. Open Settings > Voice and download one.")]
    NoSpeechModel,
    /// Cloud speech was chosen but is not allowed, and no local model is installed.
    #[error(
        "Cloud speech is off. Open Settings > Voice to download a model or to allow cloud speech."
    )]
    CloudSpeechNotAllowed,
}
