//! The one interface every speech-to-text engine implements.
//!
//! Whisper, Parakeet and Gemini all turn an [`Utterance`] into a [`Transcript`]. The rest of the
//! voice code only knows [`SpeechToText`], so engines can be swapped, combined into a fallback
//! chain, or replaced by a fake in tests.

use super::{Transcript, Utterance};
use crate::models::ModelError;
use async_trait::async_trait;
use tokio_util::sync::CancellationToken;

/// Something that turns speech into words.
#[async_trait]
pub trait SpeechToText: Send + Sync {
    /// Transcribes one phrase. Stops early with [`SpeechError::Cancelled`] when `cancel` fires.
    async fn transcribe_utterance(
        &self,
        utterance: &Utterance,
        cancel: &CancellationToken,
    ) -> Result<Transcript, SpeechError>;

    /// True if the engine should get the whole recording as one clip at the end (a cloud call per
    /// phrase would be slow and costly). False if it is fast enough to transcribe each phrase
    /// while the user is still talking.
    fn prefers_whole_clip(&self) -> bool;

    /// Starts getting ready (for example loading a model) so the first phrase is not slowed by it.
    /// Called the moment listening starts. Engines with nothing to prepare do nothing.
    async fn warm_up(&self) {}
}

/// Why speech could not be turned into words. Messages are full sentences and never contain
/// audio or words.
#[derive(Debug, thiserror::Error)]
pub enum SpeechError {
    #[error("Listening was stopped.")]
    Cancelled,
    #[error("The speech model could not be loaded. Try downloading it again in Settings > Voice.")]
    ModelLoadFailed,
    #[error("The speech model failed while listening. Try again.")]
    EngineFailed,
    #[error("This model does not support that language. Pick Whisper or Gemini.")]
    LanguageNotSupported,
    #[error(
        "Cloud speech is not working and no speech model is installed. Check your Gemini key and connection, or download a model in Settings > Voice."
    )]
    CloudFailedWithoutLocalModel,
    #[error("No speech was found in the recording.")]
    NoSpeechFound,
    #[error("The cloud speech service failed: {0}.")]
    Cloud(#[from] ModelError),
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::FakeSpeechEngine;

    fn one_phrase() -> Utterance {
        Utterance {
            samples: vec![0.0; 16_000],
        }
    }

    #[tokio::test]
    async fn a_cancelled_token_ends_the_fake_engine_with_cancelled() {
        let engine = FakeSpeechEngine::replying("open notepad");
        let cancel = CancellationToken::new();
        cancel.cancel();
        let result = engine.transcribe_utterance(&one_phrase(), &cancel).await;
        assert!(matches!(result, Err(SpeechError::Cancelled)));
    }

    #[tokio::test]
    async fn the_fake_engine_replies_with_its_text() {
        let engine = FakeSpeechEngine::replying("open notepad");
        let transcript = engine
            .transcribe_utterance(&one_phrase(), &CancellationToken::new())
            .await
            .unwrap();
        assert_eq!(transcript.text, "open notepad");
        assert_eq!(engine.calls(), 1);
    }

    #[tokio::test]
    async fn a_failing_fake_engine_returns_its_error() {
        let engine = FakeSpeechEngine::failing(|| SpeechError::EngineFailed);
        let result = engine
            .transcribe_utterance(&one_phrase(), &CancellationToken::new())
            .await;
        assert!(matches!(result, Err(SpeechError::EngineFailed)));
    }

    #[test]
    fn a_fake_engine_can_ask_for_the_whole_clip() {
        assert!(!FakeSpeechEngine::replying("x").prefers_whole_clip());
        assert!(
            FakeSpeechEngine::replying("x")
                .wanting_the_whole_clip()
                .prefers_whole_clip()
        );
    }

    #[test]
    fn speech_error_messages_never_include_audio_or_words() {
        let errors = [
            SpeechError::Cancelled,
            SpeechError::ModelLoadFailed,
            SpeechError::EngineFailed,
            SpeechError::LanguageNotSupported,
            SpeechError::NoSpeechFound,
        ];
        for error in errors {
            let message = error.to_string();
            assert!(message.ends_with('.'), "no full stop: {message}");
            assert!(!message.contains("samples"), "mentions audio: {message}");
        }
    }
}
