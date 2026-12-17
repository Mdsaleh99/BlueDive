//! The voice commands the interface can call, and the shared voice state behind them.
//!
//! The Dock and the dashboard never touch the microphone or a model directly. They call these
//! commands, and the results come back as plain data: settings, the model list, download
//! progress and a microphone report. Spoken words reach the Dock only as an event, so they are
//! treated exactly like typed words.

use super::models::{
    DownloadProgress, HuggingFaceFetcher, LanguageSupport, ModelStore, VoiceModel, catalog,
    download_model, find_model,
};
use super::{
    EngineCache, EngineRouter, GeminiSpeechEngine, InputDeviceInfo, LazyLocalEngine, Microphone,
    MicrophoneReport, Route, SessionDependencies, SessionResources, SpeechToText, SpeechUse,
    VoiceController, VoiceError, VoiceOutcome, VoiceSettings, load_voice_settings,
    local_model_to_use, new_earshot_detector, open_real_microphone, plan_routes,
    run_microphone_check,
};
use crate::error::AppError;
use crate::models::GeminiConnection;
use crate::overlay::{OverlayStatus, OverlayWindow};
use crate::secrets::SecretStore;
use crate::session::{AppState, PROGRESS_MODEL, PROVIDER_GEMINI};
use serde::Serialize;
use std::collections::HashMap;
use std::sync::{Arc, Mutex, PoisonError};
use tauri::ipc::Channel;
use tauri::{AppHandle, Manager, State};
use tokio_util::sync::CancellationToken;
use url::Url;

/// The key combination that is held to talk. Pressing starts listening, releasing finishes.
pub const VOICE_HOLD_SHORTCUT: &str = "Ctrl+Alt+V";

/// The folder inside the app's local data folder that holds downloaded speech models.
const MODEL_FOLDER_NAME: &str = "speech-models";

/// Everything voice shares between commands, shortcuts and the Dock.
pub struct VoiceState {
    store: ModelStore,
    controller: Arc<VoiceController>,
    /// Downloads in progress, so one can be cancelled by model id.
    downloads: Mutex<HashMap<String, CancellationToken>>,
}

impl VoiceState {
    /// The controller, as the single stop path needs it.
    pub fn controller(&self) -> Arc<VoiceController> {
        Arc::clone(&self.controller)
    }

    /// The hold-to-talk key went down: show that BlueDive is listening, then listen.
    ///
    /// Ignored while a run is going, so a stray key press cannot talk over the Dock's status.
    pub fn hold_to_talk_pressed(&self, app: &AppHandle) {
        if app.state::<AppState>().is_run_active() || self.controller.is_active() {
            return;
        }
        let dock = OverlayWindow::new(app.clone());
        if let Err(error) = dock
            .reveal()
            .and_then(|()| dock.publish(&OverlayStatus::listening()))
        {
            tracing::warn!(%error, "could not show that BlueDive is listening");
        }
        self.controller.begin_hold_to_talk();
        warm_up_planner_connection(app);
    }

    /// The key came up: the last phrase is now being turned into words.
    pub fn hold_to_talk_released(&self, app: &AppHandle) {
        if !self.controller.is_active() {
            return;
        }
        self.controller.finish_hold_to_talk();
        if let Err(error) = OverlayWindow::new(app.clone()).publish(&OverlayStatus::transcribing())
        {
            tracing::warn!(%error, "could not show that BlueDive is transcribing");
        }
    }
}

/// While the user speaks, opens the connection the run that follows will use, so it starts
/// without a handshake. It runs on its own task and never blocks listening.
fn warm_up_planner_connection(app: &AppHandle) {
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        app.state::<AppState>().warm_up_connection().await;
    });
}

impl crate::session::VoiceStop for VoiceController {
    fn stop_everything(&self) -> bool {
        VoiceController::stop_everything(self)
    }
}

/// Builds the voice state. Called once at startup, after the app handle exists.
pub fn build_voice_state(
    app: &AppHandle,
    secrets: Arc<dyn SecretStore>,
) -> Result<VoiceState, VoiceError> {
    let models_folder = app
        .path()
        .app_local_data_dir()
        .map_err(|error| VoiceError::Storage(error.to_string()))?
        .join(MODEL_FOLDER_NAME);
    let store = ModelStore::new(models_folder);
    let cache = EngineCache::new(super::DEFAULT_IDLE_TIMEOUT);

    let dependencies = SessionDependencies {
        resources: resource_provider(app.clone(), store.clone(), cache, secrets),
        open_source: Arc::new(open_real_microphone),
        new_detector: Arc::new(new_earshot_detector),
        outcomes: outcome_sink(app.clone()),
        levels: level_sink(app.clone()),
    };
    let controller =
        VoiceController::new(dependencies, tauri::async_runtime::handle().inner().clone());
    Ok(VoiceState {
        store,
        controller: Arc::new(controller),
        downloads: Mutex::new(HashMap::new()),
    })
}

/// Chooses the engines for one session from the settings as they are right now.
fn resource_provider(
    app: AppHandle,
    store: ModelStore,
    cache: EngineCache,
    secrets: Arc<dyn SecretStore>,
) -> super::ResourceProvider {
    Arc::new(move |speech_use: SpeechUse| {
        let settings = load_voice_settings(&app)?;
        let installed = store.installed_model_ids();
        let plan = plan_routes(&settings, &installed, speech_use)?;

        let local = local_engine(&settings, &installed, &store, &cache);
        let cloud = plan
            .steps
            .contains(&Route::Cloud)
            .then(|| cloud_engine(secrets.as_ref()))
            .flatten();
        let engine = EngineRouter::new(&plan, local, cloud)?;
        Ok(SessionResources {
            engine: Arc::new(engine),
            wake_word: settings.wake_word,
            input_device_name: settings.input_device_name,
        })
    })
}

/// The local engine for the chosen (or any installed) model, if there is one.
fn local_engine(
    settings: &VoiceSettings,
    installed: &[String],
    store: &ModelStore,
    cache: &EngineCache,
) -> Option<Arc<dyn SpeechToText>> {
    let model_id = local_model_to_use(settings, installed)?;
    let model = find_model(model_id)?;
    let directory = store.model_directory(model_id)?;
    Some(Arc::new(LazyLocalEngine::new(
        cache.clone(),
        model,
        directory,
        settings.spoken_language.clone(),
    )))
}

/// The Gemini engine, if a key is saved. Without a key the cloud step is simply left out and the
/// router falls back to the local engine or explains what is missing.
fn cloud_engine(secrets: &dyn SecretStore) -> Option<Arc<dyn SpeechToText>> {
    let key = match secrets.get(PROVIDER_GEMINI) {
        Ok(Some(key)) => key,
        Ok(None) => return None,
        Err(error) => {
            tracing::warn!(%error, "could not read the Gemini key for speech");
            return None;
        }
    };
    let base_url = Url::parse(GeminiConnection::DEFAULT_BASE_URL).ok()?;
    match GeminiConnection::new(key, base_url) {
        Ok(connection) => Some(Arc::new(GeminiSpeechEngine::new(
            Arc::new(connection),
            PROGRESS_MODEL,
        ))),
        Err(error) => {
            tracing::warn!(%error, "could not set up cloud speech");
            None
        }
    }
}

/// What the Dock is told when a session ends or hears something.
fn outcome_sink(app: AppHandle) -> super::OutcomeSink {
    Arc::new(move |outcome: VoiceOutcome| {
        let dock = OverlayWindow::new(app.clone());
        let result = match outcome {
            // A goal heard while a run is going is dropped: it would reset the Dock mid-run and
            // replace the run. To change course, say "stop" first.
            VoiceOutcome::Goal(_) if app.state::<AppState>().is_run_active() => Ok(()),
            VoiceOutcome::Goal(text) => dock
                .publish(&OverlayStatus::ready())
                .and_then(|()| dock.publish_transcript(text)),
            VoiceOutcome::StopRequested => {
                // The same stop path as the Stop button, Esc twice and the Dock hotkey.
                app.state::<AppState>().stop_current_run();
                Ok(())
            }
            VoiceOutcome::NothingUseful => dock.publish(&OverlayStatus::heard_nothing()),
            VoiceOutcome::HandsFreeEnded => dock
                .publish_hands_free(false)
                .and_then(|()| dock.publish(&OverlayStatus::ready())),
            VoiceOutcome::Problem(message) => dock
                .publish_hands_free(false)
                .and_then(|()| dock.publish(&OverlayStatus::voice_problem(&message))),
        };
        if let Err(error) = result {
            tracing::warn!(%error, "could not tell the Dock what voice heard");
        }
    })
}

fn level_sink(app: AppHandle) -> super::LevelSink {
    Arc::new(move |level: f32| {
        // The level is cosmetic: a missed one is not worth a log line sixty times a second.
        let _ = OverlayWindow::new(app.clone()).publish_level(level);
    })
}

/// One row of the model list in Settings > Voice.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct VoiceModelView {
    pub id: &'static str,
    pub name: &'static str,
    pub languages: &'static str,
    pub note: &'static str,
    pub licence: &'static str,
    pub size_bytes: u64,
    pub is_installed: bool,
}

fn describe_languages(languages: LanguageSupport) -> &'static str {
    match languages {
        LanguageSupport::Multilingual => "About 99 languages",
        LanguageSupport::European25 => "25 European languages",
    }
}

fn view_of(model: &VoiceModel, is_installed: bool) -> VoiceModelView {
    VoiceModelView {
        id: model.id,
        name: model.display_name,
        languages: describe_languages(model.languages),
        note: model.plain_note,
        licence: model.licence_note,
        size_bytes: model.total_download_bytes(),
        is_installed,
    }
}

#[tauri::command]
pub fn get_voice_settings(app: AppHandle) -> Result<VoiceSettings, AppError> {
    Ok(load_voice_settings(&app)?)
}

#[tauri::command]
pub fn save_voice_settings(app: AppHandle, settings: VoiceSettings) -> Result<(), AppError> {
    Ok(super::settings::save_voice_settings(&app, &settings)?)
}

#[tauri::command]
pub fn list_voice_models(state: State<'_, VoiceState>) -> Vec<VoiceModelView> {
    catalog()
        .iter()
        .map(|model| view_of(model, state.store.is_installed(model.id)))
        .collect()
}

/// Downloads a model, reporting progress, until it finishes, fails or is cancelled.
#[tauri::command]
pub async fn download_voice_model(
    state: State<'_, VoiceState>,
    model_id: String,
    on_progress: Channel<DownloadProgress>,
) -> Result<(), AppError> {
    let model = find_model(&model_id).ok_or_else(|| VoiceError::UnknownModel(model_id.clone()))?;
    let cancel = CancellationToken::new();
    {
        let mut downloads = state
            .downloads
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        if downloads.contains_key(&model_id) {
            return Err(AppError::Message(
                "That model is already downloading.".into(),
            ));
        }
        downloads.insert(model_id.clone(), cancel.clone());
    }

    let result = download_model(
        model,
        &state.store,
        &HuggingFaceFetcher,
        move |progress| {
            // If the dashboard was closed, nobody is watching: the download carries on quietly.
            let _ = on_progress.send(progress);
        },
        &cancel,
    )
    .await;

    state
        .downloads
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .remove(&model_id);
    Ok(result?)
}

#[tauri::command]
pub fn cancel_voice_model_download(state: State<'_, VoiceState>, model_id: String) {
    if let Some(cancel) = state
        .downloads
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .get(&model_id)
    {
        cancel.cancel();
    }
}

#[tauri::command]
pub fn remove_voice_model(state: State<'_, VoiceState>, model_id: String) -> Result<(), AppError> {
    Ok(state.store.remove_model(&model_id)?)
}

#[tauri::command]
pub fn list_input_devices() -> Result<Vec<InputDeviceInfo>, AppError> {
    Microphone::list_input_devices()
        .map_err(|error| AppError::Voice(VoiceError::Audio(error.to_string())))
}

/// Turns hands-free listening on. The Dock hears about it through the hands-free event.
#[tauri::command]
pub fn start_hands_free(app: AppHandle, state: State<'_, VoiceState>) {
    if app.state::<AppState>().is_run_active() || state.controller.is_active() {
        return;
    }
    state.controller.start_hands_free();
    if state.controller.is_active() {
        warm_up_planner_connection(&app);
        let dock = OverlayWindow::new(app);
        if let Err(error) = dock
            .publish_hands_free(true)
            .and_then(|()| dock.publish(&OverlayStatus::listening()))
        {
            tracing::warn!(%error, "could not show that hands-free is on");
        }
    }
}

#[tauri::command]
pub fn stop_hands_free(app: AppHandle, state: State<'_, VoiceState>) {
    state.controller.stop_hands_free();
    let dock = OverlayWindow::new(app);
    if let Err(error) = dock
        .publish_hands_free(false)
        .and_then(|()| dock.publish(&OverlayStatus::ready()))
    {
        tracing::warn!(%error, "could not show that hands-free is off");
    }
}

/// Listens for two seconds and reports whether the microphone works. The live level goes to
/// `on_level`; nothing is kept or sent anywhere.
#[tauri::command]
pub async fn test_microphone(
    app: AppHandle,
    on_level: Channel<f32>,
) -> Result<MicrophoneReport, AppError> {
    let preferred_device = load_voice_settings(&app)?.input_device_name;
    Ok(run_microphone_check(preferred_device.as_deref(), |level| {
        let _ = on_level.send(level);
    })
    .await)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::voice::models::find_model;

    #[test]
    fn the_model_list_shows_size_languages_and_licence() {
        let view = view_of(find_model("parakeet-v3").unwrap(), false);
        assert_eq!(view.languages, "25 European languages");
        assert!(view.licence.contains("CC-BY-4.0"));
        assert!((660_000_000..670_000_000).contains(&view.size_bytes));
        assert!(!view.is_installed);
    }

    #[test]
    fn the_model_view_uses_the_interface_spelling() {
        let json =
            serde_json::to_value(view_of(find_model("whisper-base").unwrap(), true)).unwrap();
        let object = json.as_object().unwrap();
        for field in [
            "id",
            "name",
            "languages",
            "note",
            "licence",
            "sizeBytes",
            "isInstalled",
        ] {
            assert!(object.contains_key(field), "missing {field}");
        }
        assert_eq!(object.len(), 7, "no extra fields");
    }

    #[test]
    fn the_hold_shortcut_is_ctrl_alt_v() {
        assert_eq!(VOICE_HOLD_SHORTCUT, "Ctrl+Alt+V");
    }
}
