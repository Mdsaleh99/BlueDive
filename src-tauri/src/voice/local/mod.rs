//! Speech-to-text on this computer: Whisper (whisper.cpp) and Parakeet (ONNX Runtime).
//!
//! Both are driven through the `transcribe-rs` crate. Nothing leaves the machine. Loading a model
//! takes seconds, so [`EngineCache`] keeps the last one in memory and frees it after a few idle
//! minutes; [`EngineCache::warm_up`] lets the session start loading the moment the user presses
//! the key, so the model is ready by the time they finish talking.

mod cache;
mod lazy;

pub use cache::{DEFAULT_IDLE_TIMEOUT, EngineCache};
pub use lazy::LazyLocalEngine;

use super::models::{LanguageSupport, ModelFamily, VoiceModel};
use super::{SpeechError, SpeechToText, Transcript, Utterance};
use async_trait::async_trait;
use std::path::Path;
use std::sync::{Arc, Mutex};
use tokio_util::sync::CancellationToken;
use transcribe_rs::TranscribeError;
use transcribe_rs::onnx::Quantization;
use transcribe_rs::onnx::parakeet::{ParakeetModel, ParakeetParams};
use transcribe_rs::whisper_cpp::{WhisperEngine, WhisperInferenceParams};

/// The 25 languages Parakeet v3 understands, as two-letter codes. It has no language setting: it
/// detects the language itself, so a language outside this list can only be refused up front.
const PARAKEET_LANGUAGES: [&str; 25] = [
    "bg", "cs", "da", "de", "el", "en", "es", "et", "fi", "fr", "hr", "hu", "it", "lt", "lv", "mt",
    "nl", "pl", "pt", "ro", "ru", "sk", "sl", "sv", "uk",
];

/// Which library loads a model.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ModelLoader {
    WhisperCpp,
    ParakeetOnnx,
}

/// Picks the loader for a model family.
pub fn loader_for(family: ModelFamily) -> ModelLoader {
    match family {
        ModelFamily::Whisper => ModelLoader::WhisperCpp,
        ModelFamily::Parakeet => ModelLoader::ParakeetOnnx,
    }
}

/// Whether `model` can transcribe `spoken_language` (`None` means "detect it", which every model
/// accepts). Only the primary part of a tag counts: "pt-BR" is Portuguese.
fn supports_language(model: &VoiceModel, spoken_language: Option<&str>) -> bool {
    let Some(language) = spoken_language else {
        return true;
    };
    match model.languages {
        LanguageSupport::Multilingual => true,
        LanguageSupport::European25 => {
            let primary = language.split(['-', '_']).next().unwrap_or(language);
            PARAKEET_LANGUAGES.contains(&primary.to_ascii_lowercase().as_str())
        }
    }
}

/// How many CPU threads whisper.cpp may use: one core is left free so the computer stays usable,
/// and more than four rarely helps a model this small.
fn decoding_threads() -> i32 {
    let threads = num_cpus::get_physical().saturating_sub(1).clamp(1, 4);
    i32::try_from(threads).unwrap_or(1)
}

/// A loaded model that turns samples into text. A trait only so tests can use a stub and need no
/// model file.
trait Recognizer: Send {
    fn recognize(&mut self, samples: &[f32]) -> Result<String, TranscribeError>;
}

struct WhisperRecognizer {
    engine: WhisperEngine,
    language: Option<String>,
    threads: i32,
}

impl Recognizer for WhisperRecognizer {
    fn recognize(&mut self, samples: &[f32]) -> Result<String, TranscribeError> {
        let parameters = WhisperInferenceParams {
            language: self.language.clone(),
            n_threads: self.threads,
            ..WhisperInferenceParams::default()
        };
        Ok(self.engine.transcribe_with(samples, &parameters)?.text)
    }
}

struct ParakeetRecognizer {
    model: ParakeetModel,
}

impl Recognizer for ParakeetRecognizer {
    fn recognize(&mut self, samples: &[f32]) -> Result<String, TranscribeError> {
        Ok(self
            .model
            .transcribe_with(samples, &ParakeetParams::default())?
            .text)
    }
}

/// A speech model running on this computer.
pub struct LocalSpeechEngine {
    recognizer: Arc<Mutex<Box<dyn Recognizer>>>,
}

impl std::fmt::Debug for LocalSpeechEngine {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str("LocalSpeechEngine")
    }
}

impl LocalSpeechEngine {
    /// Loads `model` from `directory`. This reads hundreds of megabytes, so call it from a
    /// blocking thread (the [`EngineCache`] does).
    pub fn load(
        model: &VoiceModel,
        directory: &Path,
        spoken_language: Option<&str>,
    ) -> Result<Self, SpeechError> {
        // Checked first: it is instant, and loading a 667 MB model just to refuse it is a waste.
        if !supports_language(model, spoken_language) {
            return Err(SpeechError::LanguageNotSupported);
        }
        let recognizer: Box<dyn Recognizer> = match loader_for(model.family) {
            ModelLoader::WhisperCpp => {
                let model_file = model
                    .files
                    .first()
                    .ok_or(SpeechError::ModelLoadFailed)?
                    .local_name;
                let engine = WhisperEngine::load(&directory.join(model_file))
                    .map_err(|error| model_load_failed(model, &error))?;
                Box::new(WhisperRecognizer {
                    engine,
                    language: spoken_language.map(str::to_owned),
                    threads: decoding_threads(),
                })
            }
            ModelLoader::ParakeetOnnx => {
                let loaded = ParakeetModel::load(directory, &Quantization::Int8)
                    .map_err(|error| model_load_failed(model, &error))?;
                Box::new(ParakeetRecognizer { model: loaded })
            }
        };
        Ok(Self::from_recognizer(recognizer))
    }

    fn from_recognizer(recognizer: Box<dyn Recognizer>) -> Self {
        Self {
            recognizer: Arc::new(Mutex::new(recognizer)),
        }
    }
}

/// Logs why a model failed to load (for the developer) and returns the sentence for the user.
/// The log names the model, never any audio or words.
fn model_load_failed(model: &VoiceModel, error: &TranscribeError) -> SpeechError {
    tracing::warn!(model = model.id, %error, "could not load the speech model");
    SpeechError::ModelLoadFailed
}

#[async_trait]
impl SpeechToText for LocalSpeechEngine {
    async fn transcribe_utterance(
        &self,
        utterance: &Utterance,
        cancel: &CancellationToken,
    ) -> Result<Transcript, SpeechError> {
        if cancel.is_cancelled() {
            return Err(SpeechError::Cancelled);
        }
        let recognizer = Arc::clone(&self.recognizer);
        let samples = utterance.samples.clone();
        // Inference is heavy CPU work: it runs on a blocking thread so the app stays responsive.
        let recognized = tokio::task::spawn_blocking(move || {
            let mut recognizer = recognizer.lock().map_err(|_| SpeechError::EngineFailed)?;
            recognizer.recognize(&samples).map_err(|error| {
                tracing::warn!(%error, "local transcription failed");
                SpeechError::EngineFailed
            })
        })
        .await
        .map_err(|_| SpeechError::EngineFailed)??;

        // The user may have stopped while the model was thinking; the words are no longer wanted.
        if cancel.is_cancelled() {
            return Err(SpeechError::Cancelled);
        }
        let text = recognized.trim();
        if text.is_empty() {
            return Err(SpeechError::NoSpeechFound);
        }
        Ok(Transcript {
            text: text.to_string(),
        })
    }

    /// Local models are quick enough to transcribe each phrase while the user is still talking.
    fn prefers_whole_clip(&self) -> bool {
        false
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::voice::models::find_model;

    /// Answers with fixed text, without any model file.
    struct StubRecognizer {
        text: &'static str,
    }

    impl Recognizer for StubRecognizer {
        fn recognize(&mut self, _samples: &[f32]) -> Result<String, TranscribeError> {
            Ok(self.text.to_string())
        }
    }

    pub(super) fn stub_engine(text: &'static str) -> LocalSpeechEngine {
        LocalSpeechEngine::from_recognizer(Box::new(StubRecognizer { text }))
    }

    fn one_phrase() -> Utterance {
        Utterance {
            samples: vec![0.1; 16_000],
        }
    }

    #[test]
    fn each_model_family_maps_to_its_loader() {
        assert_eq!(loader_for(ModelFamily::Whisper), ModelLoader::WhisperCpp);
        assert_eq!(loader_for(ModelFamily::Parakeet), ModelLoader::ParakeetOnnx);
    }

    #[test]
    fn parakeet_rejects_a_language_it_does_not_support() {
        let parakeet = find_model("parakeet-v3").unwrap();
        // The folder does not exist: the language check must refuse before touching the disk.
        let result = LocalSpeechEngine::load(parakeet, Path::new("no-such-folder"), Some("ja"));
        assert!(matches!(result, Err(SpeechError::LanguageNotSupported)));
    }

    #[test]
    fn parakeet_accepts_its_languages_and_regional_tags() {
        let parakeet = find_model("parakeet-v3").unwrap();
        assert!(supports_language(parakeet, None));
        assert!(supports_language(parakeet, Some("de")));
        assert!(supports_language(parakeet, Some("pt-BR")));
        assert!(supports_language(parakeet, Some("UK")));
        assert!(!supports_language(parakeet, Some("hi")));
    }

    #[test]
    fn whisper_accepts_any_language_hint() {
        let whisper = find_model("whisper-base").unwrap();
        assert!(supports_language(whisper, Some("ja")));
        assert!(supports_language(whisper, Some("hi")));
    }

    #[test]
    fn a_missing_whisper_file_is_a_load_failure() {
        let whisper = find_model("whisper-base").unwrap();
        let result = LocalSpeechEngine::load(whisper, Path::new("no-such-folder"), None);
        assert!(matches!(result, Err(SpeechError::ModelLoadFailed)));
    }

    #[test]
    fn the_thread_count_leaves_a_core_free_and_never_exceeds_four() {
        let threads = decoding_threads();
        assert!((1..=4).contains(&threads));
    }

    #[tokio::test]
    async fn the_engine_returns_trimmed_text() {
        let engine = stub_engine("  open notepad \n");
        let transcript = engine
            .transcribe_utterance(&one_phrase(), &CancellationToken::new())
            .await
            .unwrap();
        assert_eq!(transcript.text, "open notepad");
        assert!(!engine.prefers_whole_clip());
    }

    #[tokio::test]
    async fn blank_output_is_no_speech_found() {
        let engine = stub_engine("   ");
        let result = engine
            .transcribe_utterance(&one_phrase(), &CancellationToken::new())
            .await;
        assert!(matches!(result, Err(SpeechError::NoSpeechFound)));
    }

    #[tokio::test]
    async fn a_cancelled_token_stops_before_any_work() {
        let engine = stub_engine("never used");
        let cancel = CancellationToken::new();
        cancel.cancel();
        let result = engine.transcribe_utterance(&one_phrase(), &cancel).await;
        assert!(matches!(result, Err(SpeechError::Cancelled)));
    }
}
