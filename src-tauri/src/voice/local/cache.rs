//! Keeps the loaded speech model in memory between phrases, and frees it when it goes unused.
//!
//! Loading Parakeet takes seconds and about 700 MB of memory. Loading once per phrase would make
//! every request slow; keeping it forever would hold memory the user may want back. So the cache
//! keeps one model, and a small background task drops it after `idle_timeout` without use.

use super::LocalSpeechEngine;
use crate::voice::SpeechError;
use std::sync::Arc;
use std::time::Duration;
use tokio::sync::Mutex;
use tokio::time::Instant;

/// How long an unused model stays loaded.
pub const DEFAULT_IDLE_TIMEOUT: Duration = Duration::from_secs(5 * 60);

#[derive(Debug)]
struct CachedEngine {
    model_id: String,
    engine: Arc<LocalSpeechEngine>,
    last_used: Instant,
}

/// Holds at most one loaded local model.
#[derive(Clone, Debug)]
pub struct EngineCache {
    idle_timeout: Duration,
    slot: Arc<Mutex<Option<CachedEngine>>>,
}

impl EngineCache {
    pub fn new(idle_timeout: Duration) -> Self {
        Self {
            idle_timeout,
            slot: Arc::new(Mutex::new(None)),
        }
    }

    /// Returns the loaded engine for `model_id`, loading it with `build` if it is not loaded.
    ///
    /// The cache lock is held while loading, so two callers asking for the same model at once
    /// (for example a warm-up and the first phrase) load it only once.
    pub async fn engine_for(
        &self,
        model_id: &str,
        build: impl FnOnce() -> Result<LocalSpeechEngine, SpeechError> + Send + 'static,
    ) -> Result<Arc<LocalSpeechEngine>, SpeechError> {
        let mut slot = self.slot.lock().await;
        if let Some(cached) = slot.as_mut().filter(|cached| cached.model_id == model_id) {
            cached.last_used = Instant::now();
            return Ok(Arc::clone(&cached.engine));
        }

        // Loading reads hundreds of megabytes from disk: keep it off the async threads.
        let engine = tokio::task::spawn_blocking(build)
            .await
            .map_err(|_| SpeechError::ModelLoadFailed)??;
        let engine = Arc::new(engine);
        *slot = Some(CachedEngine {
            model_id: model_id.to_string(),
            engine: Arc::clone(&engine),
            last_used: Instant::now(),
        });
        tokio::spawn(unload_when_idle(
            Arc::clone(&self.slot),
            model_id.to_string(),
            self.idle_timeout,
        ));
        Ok(engine)
    }

    /// Loads the model without transcribing anything, so it is ready when the first phrase
    /// arrives. Safe to call repeatedly.
    pub async fn warm_up(
        &self,
        model_id: &str,
        build: impl FnOnce() -> Result<LocalSpeechEngine, SpeechError> + Send + 'static,
    ) -> Result<(), SpeechError> {
        self.engine_for(model_id, build).await.map(|_| ())
    }

    /// True while `model_id` is loaded.
    #[cfg(test)]
    pub async fn is_loaded(&self, model_id: &str) -> bool {
        self.slot
            .lock()
            .await
            .as_ref()
            .is_some_and(|cached| cached.model_id == model_id)
    }
}

/// Waits until the model has been idle for `idle_timeout`, then drops it. Use pushes the deadline
/// back, so the task sleeps again instead of dropping a model that was just used.
async fn unload_when_idle(
    slot: Arc<Mutex<Option<CachedEngine>>>,
    model_id: String,
    idle_timeout: Duration,
) {
    loop {
        let mut guard = slot.lock().await;
        let Some(cached) = guard.as_ref().filter(|cached| cached.model_id == model_id) else {
            return;
        };
        let expires_at = cached.last_used + idle_timeout;
        if Instant::now() >= expires_at {
            *guard = None;
            return;
        }
        drop(guard);
        tokio::time::sleep_until(expires_at).await;
    }
}

#[cfg(test)]
mod tests {
    use super::super::tests::stub_engine;
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering};

    const IDLE: Duration = Duration::from_secs(300);

    /// A builder that counts how many times it ran.
    fn counting_builder(
        loads: &Arc<AtomicUsize>,
    ) -> impl FnOnce() -> Result<LocalSpeechEngine, SpeechError> + Send + 'static {
        let loads = Arc::clone(loads);
        move || {
            loads.fetch_add(1, Ordering::SeqCst);
            Ok(stub_engine("hello"))
        }
    }

    #[tokio::test(start_paused = true)]
    async fn the_cache_reuses_a_loaded_engine_for_the_same_model() {
        let cache = EngineCache::new(IDLE);
        let loads = Arc::new(AtomicUsize::new(0));
        let first = cache
            .engine_for("whisper-base", counting_builder(&loads))
            .await
            .unwrap();
        let second = cache
            .engine_for("whisper-base", counting_builder(&loads))
            .await
            .unwrap();
        assert!(Arc::ptr_eq(&first, &second));
        assert_eq!(loads.load(Ordering::SeqCst), 1);
    }

    #[tokio::test(start_paused = true)]
    async fn warming_up_twice_loads_the_model_once() {
        let cache = EngineCache::new(IDLE);
        let loads = Arc::new(AtomicUsize::new(0));
        cache
            .warm_up("whisper-base", counting_builder(&loads))
            .await
            .unwrap();
        cache
            .warm_up("whisper-base", counting_builder(&loads))
            .await
            .unwrap();
        assert_eq!(loads.load(Ordering::SeqCst), 1);
        assert!(cache.is_loaded("whisper-base").await);
    }

    #[tokio::test(start_paused = true)]
    async fn the_cache_unloads_after_the_idle_timeout() {
        let cache = EngineCache::new(IDLE);
        let loads = Arc::new(AtomicUsize::new(0));
        cache
            .engine_for("whisper-base", counting_builder(&loads))
            .await
            .unwrap();

        tokio::time::sleep(IDLE + Duration::from_secs(1)).await;
        assert!(!cache.is_loaded("whisper-base").await);
    }

    #[tokio::test(start_paused = true)]
    async fn using_the_engine_postpones_the_unload() {
        let cache = EngineCache::new(IDLE);
        let loads = Arc::new(AtomicUsize::new(0));
        cache
            .engine_for("whisper-base", counting_builder(&loads))
            .await
            .unwrap();

        tokio::time::sleep(Duration::from_secs(200)).await;
        cache
            .engine_for("whisper-base", counting_builder(&loads))
            .await
            .unwrap();
        tokio::time::sleep(Duration::from_secs(200)).await;
        assert!(
            cache.is_loaded("whisper-base").await,
            "used 200 s ago, limit is 300 s"
        );
        assert_eq!(loads.load(Ordering::SeqCst), 1);
    }

    #[tokio::test(start_paused = true)]
    async fn asking_for_another_model_replaces_the_loaded_one() {
        let cache = EngineCache::new(IDLE);
        let loads = Arc::new(AtomicUsize::new(0));
        cache
            .engine_for("whisper-base", counting_builder(&loads))
            .await
            .unwrap();
        cache
            .engine_for("whisper-small", counting_builder(&loads))
            .await
            .unwrap();
        assert!(!cache.is_loaded("whisper-base").await);
        assert!(cache.is_loaded("whisper-small").await);
        assert_eq!(loads.load(Ordering::SeqCst), 2);
    }

    #[tokio::test(start_paused = true)]
    async fn a_failed_load_is_reported_and_leaves_nothing_cached() {
        let cache = EngineCache::new(IDLE);
        let result = cache
            .engine_for("whisper-base", || Err(SpeechError::ModelLoadFailed))
            .await;
        assert!(matches!(result, Err(SpeechError::ModelLoadFailed)));
        assert!(!cache.is_loaded("whisper-base").await);
    }
}
