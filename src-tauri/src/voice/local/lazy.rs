//! A local engine that loads its model the first time it is needed.
//!
//! The router and the session only know [`SpeechToText`]. This adapter hides the slow part:
//! the model is loaded through the shared [`EngineCache`] on first use (or earlier, through
//! [`LazyLocalEngine::warm_up`]), and reused afterwards.

use super::{EngineCache, LocalSpeechEngine};
use crate::voice::models::VoiceModel;
use crate::voice::{SpeechError, SpeechToText, Transcript, Utterance};
use async_trait::async_trait;
use std::path::PathBuf;
use tokio_util::sync::CancellationToken;

/// One chosen local model, loaded on demand.
#[derive(Debug)]
pub struct LazyLocalEngine {
    cache: EngineCache,
    model: &'static VoiceModel,
    directory: PathBuf,
    spoken_language: Option<String>,
}

impl LazyLocalEngine {
    pub fn new(
        cache: EngineCache,
        model: &'static VoiceModel,
        directory: PathBuf,
        spoken_language: Option<String>,
    ) -> Self {
        Self {
            cache,
            model,
            directory,
            spoken_language,
        }
    }

    /// The language is fixed when a model loads, so a model loaded for one language must not be
    /// reused after the user picks another. The cache key therefore includes it.
    fn cache_key(&self) -> String {
        let language = self.spoken_language.as_deref().unwrap_or("auto");
        format!("{}:{language}", self.model.id)
    }

    fn loader(&self) -> impl FnOnce() -> Result<LocalSpeechEngine, SpeechError> + Send + 'static {
        let model = self.model;
        let directory = self.directory.clone();
        let spoken_language = self.spoken_language.clone();
        move || LocalSpeechEngine::load(model, &directory, spoken_language.as_deref())
    }

    /// Loads the model now (or does nothing if it is already loaded).
    async fn load_model(&self) -> Result<(), SpeechError> {
        self.cache.warm_up(&self.cache_key(), self.loader()).await
    }
}

#[async_trait]
impl SpeechToText for LazyLocalEngine {
    async fn transcribe_utterance(
        &self,
        utterance: &Utterance,
        cancel: &CancellationToken,
    ) -> Result<Transcript, SpeechError> {
        let engine = self
            .cache
            .engine_for(&self.cache_key(), self.loader())
            .await?;
        engine.transcribe_utterance(utterance, cancel).await
    }

    fn prefers_whole_clip(&self) -> bool {
        false
    }

    /// Loads the model while the user is still talking, so it is ready for the first phrase.
    async fn warm_up(&self) {
        if let Err(error) = self.load_model().await {
            // Not fatal here: the first phrase tries again and reports the problem to the user.
            tracing::debug!(%error, "could not warm up the speech model");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::voice::models::find_model;
    use std::time::Duration;

    fn engine_for_language(language: Option<&str>) -> LazyLocalEngine {
        LazyLocalEngine::new(
            EngineCache::new(Duration::from_secs(300)),
            find_model("whisper-base").unwrap(),
            PathBuf::from("no-such-folder"),
            language.map(str::to_owned),
        )
    }

    #[test]
    fn the_cache_key_includes_the_language() {
        let german = engine_for_language(Some("de")).cache_key();
        let detected = engine_for_language(None).cache_key();
        assert_eq!(german, "whisper-base:de");
        assert_eq!(detected, "whisper-base:auto");
        assert_ne!(german, detected);
    }

    #[tokio::test]
    async fn a_missing_model_file_fails_with_a_load_error_not_a_panic() {
        let engine = engine_for_language(None);
        let utterance = Utterance {
            samples: vec![0.0; 16_000],
        };
        let result = engine
            .transcribe_utterance(&utterance, &CancellationToken::new())
            .await;
        assert!(matches!(result, Err(SpeechError::ModelLoadFailed)));
    }

    #[tokio::test]
    async fn warming_up_a_missing_model_reports_the_load_error() {
        let result = engine_for_language(None).load_model().await;
        assert!(matches!(result, Err(SpeechError::ModelLoadFailed)));
    }
}
