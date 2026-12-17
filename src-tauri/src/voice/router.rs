//! Chooses which speech engines run, in which order, and what happens when one fails.
//!
//! Privacy comes first. Audio goes to Google only when the user chose the cloud engine and saved
//! consent, and in hands-free mode (which hears everything said nearby) only with a second, separate permission.
//! [`plan_routes`] is a pure function so these rules can be tested by trying every combination of
//! settings; [`EngineRouter`] then follows the plan.

use super::settings::SpeechEngineChoice;
use super::{SpeechError, SpeechToText, Transcript, Utterance, VoiceError, VoiceSettings};
use async_trait::async_trait;
use std::sync::Arc;
use tokio_util::sync::CancellationToken;

/// How the user is speaking, which changes what the cloud may hear.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SpeechUse {
    /// The user holds a key while talking.
    HoldToTalk,
    /// The microphone stays open and waits for the wake word.
    HandsFree,
}

/// One engine to try.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Route {
    Local,
    Cloud,
}

/// The engines to try, first to last.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RoutePlan {
    pub steps: Vec<Route>,
}

/// The model the local engine should run: the one the user chose if it is downloaded, otherwise
/// the first downloaded one, otherwise none.
pub fn local_model_to_use<'a>(
    settings: &'a VoiceSettings,
    installed_model_ids: &'a [String],
) -> Option<&'a str> {
    settings
        .local_model_id
        .as_deref()
        .filter(|chosen| installed_model_ids.iter().any(|id| id == chosen))
        .or_else(|| installed_model_ids.first().map(String::as_str))
}

/// May audio be sent to Google right now? Needs saved consent, and for hands-free also the
/// separate hands-free permission.
fn cloud_is_allowed(settings: &VoiceSettings, speech_use: SpeechUse) -> bool {
    settings.has_accepted_cloud_consent
        && (speech_use == SpeechUse::HoldToTalk || settings.allow_cloud_in_hands_free)
}

/// Decides the order of engines. Each engine falls back to the other, so one failure does not stop
/// the user from talking. No plan ever contains [`Route::Cloud`] unless the user chose it, saved
/// consent (and, in hands-free, the hands-free permission).
pub fn plan_routes(
    settings: &VoiceSettings,
    installed_model_ids: &[String],
    speech_use: SpeechUse,
) -> Result<RoutePlan, VoiceError> {
    let local_is_ready = local_model_to_use(settings, installed_model_ids).is_some();
    let cloud_is_allowed = cloud_is_allowed(settings, speech_use);
    let mut steps = Vec::new();

    match settings.engine {
        SpeechEngineChoice::Local => {
            if local_is_ready {
                steps.push(Route::Local);
            }
            // If this computer cannot do it, the cloud takes over, but only with saved consent.
            // The router leaves the step out when no Gemini key is saved.
            if cloud_is_allowed {
                steps.push(Route::Cloud);
            }
            if steps.is_empty() {
                return Err(VoiceError::NoSpeechModel);
            }
        }
        SpeechEngineChoice::Cloud => {
            if cloud_is_allowed {
                steps.push(Route::Cloud);
            }
            // Going from the cloud to this computer sends nothing more, so it is always allowed.
            if local_is_ready {
                steps.push(Route::Local);
            }
            if steps.is_empty() {
                return Err(VoiceError::CloudSpeechNotAllowed);
            }
        }
    }
    Ok(RoutePlan { steps })
}

/// Whether trying the next engine could help after this failure. Silence and a stop request
/// would fail the same way everywhere, and retrying them in the cloud would send audio for nothing.
fn is_worth_trying_next(error: &SpeechError) -> bool {
    !matches!(error, SpeechError::Cancelled | SpeechError::NoSpeechFound)
}

/// Runs the planned engines in order and returns the first transcript.
pub struct EngineRouter {
    engines: Vec<Arc<dyn SpeechToText>>,
    /// True when the cloud runs alone: if it fails there is nothing to fall back to, and the
    /// user should be told how to fix that instead of seeing a bare network error.
    cloud_has_no_local_backup: bool,
}

impl EngineRouter {
    /// Pairs each step of `plan` with its engine. A step whose engine is missing (for example the
    /// cloud step when no Gemini key is saved) is left out; if nothing is left the router cannot
    /// listen and says so.
    pub fn new(
        plan: &RoutePlan,
        local: Option<Arc<dyn SpeechToText>>,
        cloud: Option<Arc<dyn SpeechToText>>,
    ) -> Result<Self, VoiceError> {
        let engines: Vec<Arc<dyn SpeechToText>> = plan
            .steps
            .iter()
            .filter_map(|route| match route {
                Route::Local => local.clone(),
                Route::Cloud => cloud.clone(),
            })
            .collect();
        if engines.is_empty() {
            return Err(VoiceError::NoSpeechModel);
        }
        let cloud_has_no_local_backup = engines.len() == 1 && plan.steps == [Route::Cloud];
        Ok(Self {
            engines,
            cloud_has_no_local_backup,
        })
    }
}

#[async_trait]
impl SpeechToText for EngineRouter {
    async fn transcribe_utterance(
        &self,
        utterance: &Utterance,
        cancel: &CancellationToken,
    ) -> Result<Transcript, SpeechError> {
        let mut last_error = SpeechError::EngineFailed;
        for (position, engine) in self.engines.iter().enumerate() {
            match engine.transcribe_utterance(utterance, cancel).await {
                Ok(transcript) => return Ok(transcript),
                Err(error) => {
                    let has_another_engine = position + 1 < self.engines.len();
                    if !is_worth_trying_next(&error) {
                        return Err(error);
                    }
                    if !has_another_engine {
                        return Err(if self.cloud_has_no_local_backup {
                            SpeechError::CloudFailedWithoutLocalModel
                        } else {
                            error
                        });
                    }
                    tracing::debug!(%error, "this speech engine failed; trying the next one");
                    last_error = error;
                }
            }
        }
        Err(last_error)
    }

    /// Prepares every engine, because the first one may fail and the next must be ready.
    async fn warm_up(&self) {
        for engine in &self.engines {
            engine.warm_up().await;
        }
    }

    /// Follows the engine that runs first, because that is the one the recording is meant for.
    fn prefers_whole_clip(&self) -> bool {
        self.engines
            .first()
            .is_some_and(|engine| engine.prefers_whole_clip())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::models::ModelError;
    use crate::testing::FakeSpeechEngine;

    fn installed(ids: &[&str]) -> Vec<String> {
        ids.iter().map(|id| (*id).to_string()).collect()
    }

    fn settings(engine: SpeechEngineChoice) -> VoiceSettings {
        VoiceSettings {
            engine,
            local_model_id: Some("whisper-base".into()),
            ..VoiceSettings::default()
        }
    }

    fn one_phrase() -> Utterance {
        Utterance {
            samples: vec![0.1; 16_000],
        }
    }

    #[test]
    fn local_engine_with_an_installed_model_plans_local_only_by_default() {
        let plan = plan_routes(
            &settings(SpeechEngineChoice::Local),
            &installed(&["whisper-base"]),
            SpeechUse::HoldToTalk,
        )
        .unwrap();
        assert_eq!(plan.steps, vec![Route::Local]);
    }

    #[test]
    fn local_engine_without_a_model_gives_the_download_message() {
        let error = plan_routes(
            &settings(SpeechEngineChoice::Local),
            &[],
            SpeechUse::HoldToTalk,
        )
        .unwrap_err();
        assert_eq!(
            error.to_string(),
            "No speech model is installed. Open Settings > Voice and download one."
        );
    }

    #[test]
    fn local_engine_falls_back_to_the_cloud_only_with_consent() {
        let installed = installed(&["whisper-base"]);
        let mut wanted = settings(SpeechEngineChoice::Local);
        let without_consent = plan_routes(&wanted, &installed, SpeechUse::HoldToTalk).unwrap();
        assert_eq!(without_consent.steps, vec![Route::Local]);

        wanted.has_accepted_cloud_consent = true;
        let with_consent = plan_routes(&wanted, &installed, SpeechUse::HoldToTalk).unwrap();
        assert_eq!(with_consent.steps, vec![Route::Local, Route::Cloud]);
    }

    #[test]
    fn local_engine_in_hands_free_needs_the_hands_free_permission_for_the_cloud() {
        let installed = installed(&["whisper-base"]);
        let mut wanted = settings(SpeechEngineChoice::Local);
        wanted.has_accepted_cloud_consent = true;
        let plan = plan_routes(&wanted, &installed, SpeechUse::HandsFree).unwrap();
        assert_eq!(plan.steps, vec![Route::Local]);
    }

    #[test]
    fn a_missing_local_model_uses_the_cloud_when_it_is_allowed() {
        let mut wanted = settings(SpeechEngineChoice::Local);
        wanted.has_accepted_cloud_consent = true;
        let plan = plan_routes(&wanted, &[], SpeechUse::HoldToTalk).unwrap();
        assert_eq!(plan.steps, vec![Route::Cloud]);
    }

    #[test]
    fn hands_free_cloud_also_needs_the_hands_free_permission() {
        let installed = installed(&["whisper-base"]);
        let mut wanted = settings(SpeechEngineChoice::Cloud);
        wanted.has_accepted_cloud_consent = true;
        let without_permission = plan_routes(&wanted, &installed, SpeechUse::HandsFree).unwrap();
        assert_eq!(without_permission.steps, vec![Route::Local]);

        wanted.allow_cloud_in_hands_free = true;
        let with_permission = plan_routes(&wanted, &installed, SpeechUse::HandsFree).unwrap();
        assert_eq!(with_permission.steps, vec![Route::Cloud, Route::Local]);
    }

    #[test]
    fn cloud_engine_falls_back_to_local_after_a_cloud_failure() {
        let mut wanted = settings(SpeechEngineChoice::Cloud);
        wanted.has_accepted_cloud_consent = true;
        let plan = plan_routes(
            &wanted,
            &installed(&["whisper-base"]),
            SpeechUse::HoldToTalk,
        )
        .unwrap();
        assert_eq!(plan.steps, vec![Route::Cloud, Route::Local]);
    }

    #[test]
    fn cloud_engine_without_consent_and_without_a_model_explains_what_to_do() {
        let error = plan_routes(
            &settings(SpeechEngineChoice::Cloud),
            &[],
            SpeechUse::HoldToTalk,
        )
        .unwrap_err();
        assert!(matches!(error, VoiceError::CloudSpeechNotAllowed));
    }

    #[test]
    fn the_chosen_model_wins_and_any_installed_model_is_the_fallback() {
        let mut wanted = settings(SpeechEngineChoice::Local);
        let both = installed(&["parakeet-v3", "whisper-base"]);
        assert_eq!(local_model_to_use(&wanted, &both), Some("whisper-base"));
        wanted.local_model_id = Some("whisper-small".into());
        assert_eq!(local_model_to_use(&wanted, &both), Some("parakeet-v3"));
        assert_eq!(local_model_to_use(&wanted, &[]), None);
    }

    #[test]
    fn no_plan_ever_contains_cloud_without_consent() {
        let engines = [SpeechEngineChoice::Local, SpeechEngineChoice::Cloud];
        let uses = [SpeechUse::HoldToTalk, SpeechUse::HandsFree];
        let flags = [false, true];
        let model_lists = [installed(&[]), installed(&["whisper-base"])];
        for engine in engines {
            for speech_use in uses {
                for consent in flags {
                    for hands_free_permission in flags {
                        for models in &model_lists {
                            let mut combination = settings(engine);
                            combination.has_accepted_cloud_consent = consent;
                            combination.allow_cloud_in_hands_free = hands_free_permission;
                            let Ok(plan) = plan_routes(&combination, models, speech_use) else {
                                continue;
                            };
                            if plan.steps.contains(&Route::Cloud) {
                                assert!(consent, "cloud planned without consent: {combination:?}");
                                assert!(
                                    speech_use == SpeechUse::HoldToTalk || hands_free_permission,
                                    "cloud planned for hands-free without permission"
                                );
                            }
                        }
                    }
                }
            }
        }
    }

    #[tokio::test]
    async fn a_failed_local_engine_moves_to_cloud_only_with_permission() {
        let plan_with_cloud = RoutePlan {
            steps: vec![Route::Local, Route::Cloud],
        };
        let failing_local: Arc<dyn SpeechToText> =
            Arc::new(FakeSpeechEngine::failing(|| SpeechError::EngineFailed));
        let cloud = Arc::new(FakeSpeechEngine::replying("open notepad"));
        let router = EngineRouter::new(
            &plan_with_cloud,
            Some(Arc::clone(&failing_local)),
            Some(cloud.clone()),
        )
        .unwrap();
        let heard = router
            .transcribe_utterance(&one_phrase(), &CancellationToken::new())
            .await
            .unwrap();
        assert_eq!(heard.text, "open notepad");
        assert_eq!(cloud.calls(), 1);

        let plan_without_cloud = RoutePlan {
            steps: vec![Route::Local],
        };
        let silent_cloud = Arc::new(FakeSpeechEngine::replying("never heard"));
        let local_only = EngineRouter::new(
            &plan_without_cloud,
            Some(failing_local),
            Some(silent_cloud.clone()),
        )
        .unwrap();
        let result = local_only
            .transcribe_utterance(&one_phrase(), &CancellationToken::new())
            .await;
        assert!(matches!(result, Err(SpeechError::EngineFailed)));
        assert_eq!(silent_cloud.calls(), 0, "the cloud must not hear anything");
    }

    #[tokio::test]
    async fn a_cloud_failure_falls_back_to_the_local_engine() {
        let plan = RoutePlan {
            steps: vec![Route::Cloud, Route::Local],
        };
        let failing_cloud: Arc<dyn SpeechToText> = Arc::new(FakeSpeechEngine::failing(|| {
            SpeechError::Cloud(ModelError::Cancelled)
        }));
        let local = Arc::new(FakeSpeechEngine::replying("open notepad"));
        let router = EngineRouter::new(&plan, Some(local.clone()), Some(failing_cloud)).unwrap();
        let heard = router
            .transcribe_utterance(&one_phrase(), &CancellationToken::new())
            .await
            .unwrap();
        assert_eq!(heard.text, "open notepad");
        assert_eq!(local.calls(), 1);
    }

    #[tokio::test]
    async fn a_cloud_failure_with_no_local_model_gives_a_clear_message() {
        let plan = RoutePlan {
            steps: vec![Route::Cloud],
        };
        let failing_cloud: Arc<dyn SpeechToText> = Arc::new(FakeSpeechEngine::failing(|| {
            SpeechError::Cloud(ModelError::Cancelled)
        }));
        let router = EngineRouter::new(&plan, None, Some(failing_cloud)).unwrap();
        let result = router
            .transcribe_utterance(&one_phrase(), &CancellationToken::new())
            .await;
        assert!(matches!(
            result,
            Err(SpeechError::CloudFailedWithoutLocalModel)
        ));
    }

    #[tokio::test]
    async fn silence_is_not_retried_in_the_cloud() {
        let plan = RoutePlan {
            steps: vec![Route::Local, Route::Cloud],
        };
        let quiet_local: Arc<dyn SpeechToText> =
            Arc::new(FakeSpeechEngine::failing(|| SpeechError::NoSpeechFound));
        let cloud = Arc::new(FakeSpeechEngine::replying("should not run"));
        let router = EngineRouter::new(&plan, Some(quiet_local), Some(cloud.clone())).unwrap();
        let result = router
            .transcribe_utterance(&one_phrase(), &CancellationToken::new())
            .await;
        assert!(matches!(result, Err(SpeechError::NoSpeechFound)));
        assert_eq!(cloud.calls(), 0);
    }

    #[test]
    fn the_router_follows_the_first_engine_for_whole_clips() {
        let plan = RoutePlan {
            steps: vec![Route::Cloud, Route::Local],
        };
        let cloud: Arc<dyn SpeechToText> =
            Arc::new(FakeSpeechEngine::replying("x").wanting_the_whole_clip());
        let local: Arc<dyn SpeechToText> = Arc::new(FakeSpeechEngine::replying("y"));
        let router = EngineRouter::new(&plan, Some(local), Some(cloud)).unwrap();
        assert!(router.prefers_whole_clip());
    }

    #[test]
    fn a_plan_whose_engines_are_all_missing_cannot_be_built() {
        let plan = RoutePlan {
            steps: vec![Route::Cloud],
        };
        assert!(matches!(
            EngineRouter::new(&plan, None, None),
            Err(VoiceError::NoSpeechModel)
        ));
    }
}
