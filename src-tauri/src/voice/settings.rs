//! What the user chose in Settings > Voice, saved with the Tauri store plugin.
//!
//! The file holds choices only (which engine, which model, the wake word). It never holds audio,
//! transcripts or API keys; the Gemini key stays in the Windows Credential Manager.

use super::VoiceError;
use serde::{Deserialize, Serialize};
use tauri::AppHandle;
use tauri_plugin_store::StoreExt;

/// The file the settings are saved in, inside the app's data folder.
const SETTINGS_FILE: &str = "voice-settings.json";
/// The key inside that file.
const SETTINGS_KEY: &str = "settings";
/// How long a spoken goal is shown before a Drive run starts, unless the user changes it.
const DEFAULT_REVIEW_SECONDS: f32 = 1.5;
/// The word that wakes hands-free mode, unless the user changes it.
const DEFAULT_WAKE_WORD: &str = "BlueDive";

/// Where speech is turned into words.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum SpeechEngineChoice {
    /// On this computer: nothing leaves the machine.
    Local,
    /// In Google's cloud, with the user's own Gemini key.
    Cloud,
}

/// Every voice choice the user can make.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct VoiceSettings {
    pub engine: SpeechEngineChoice,
    /// The downloaded model to use for the local engine. `None` until the user picks one.
    pub local_model_id: Option<String>,
    /// The language being spoken. `None` lets the engine detect it.
    pub spoken_language: Option<String>,
    /// The word a hands-free request must start with.
    pub wake_word: String,
    /// The microphone to use. `None` is the Windows default.
    pub input_device_name: Option<String>,
    /// Seconds a spoken goal is shown before a Drive run starts. 0 starts it at once.
    pub review_seconds: f32,
    /// The user has read and accepted that cloud speech sends audio to Google.
    pub has_accepted_cloud_consent: bool,
    /// If the local engine fails, try the cloud engine. Needs the consent above.
    pub cloud_backup_enabled: bool,
    /// Allow the cloud engine in hands-free mode, where it would hear everything said nearby.
    pub allow_cloud_in_hands_free: bool,
}

impl Default for VoiceSettings {
    fn default() -> Self {
        Self {
            engine: SpeechEngineChoice::Local,
            local_model_id: None,
            spoken_language: None,
            wake_word: DEFAULT_WAKE_WORD.to_string(),
            input_device_name: None,
            review_seconds: DEFAULT_REVIEW_SECONDS,
            has_accepted_cloud_consent: false,
            cloud_backup_enabled: false,
            allow_cloud_in_hands_free: false,
        }
    }
}

impl VoiceSettings {
    /// Fixes values that a hand-edited or old file could hold: a negative or non-numeric review
    /// time becomes 0 (start at once), and a blank wake word becomes the default.
    pub fn normalized(mut self) -> Self {
        if !self.review_seconds.is_finite() || self.review_seconds < 0.0 {
            self.review_seconds = 0.0;
        }
        if self.wake_word.trim().is_empty() {
            self.wake_word = DEFAULT_WAKE_WORD.to_string();
        }
        self
    }
}

fn settings_error(error: impl std::fmt::Display) -> VoiceError {
    VoiceError::Settings(error.to_string())
}

/// Reads the saved settings, or the defaults when none are saved yet.
pub fn load_voice_settings(app: &AppHandle) -> Result<VoiceSettings, VoiceError> {
    let store = app.store(SETTINGS_FILE).map_err(settings_error)?;
    match store.get(SETTINGS_KEY) {
        Some(saved) => serde_json::from_value::<VoiceSettings>(saved)
            .map(VoiceSettings::normalized)
            .map_err(settings_error),
        None => Ok(VoiceSettings::default()),
    }
}

/// Saves the settings to disk.
pub fn save_voice_settings(app: &AppHandle, settings: &VoiceSettings) -> Result<(), VoiceError> {
    let store = app.store(SETTINGS_FILE).map_err(settings_error)?;
    let value = serde_json::to_value(settings.clone().normalized()).map_err(settings_error)?;
    store.set(SETTINGS_KEY, value);
    store.save().map_err(settings_error)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_settings_choose_the_local_engine_and_no_cloud_permissions() {
        let settings = VoiceSettings::default();
        assert_eq!(settings.engine, SpeechEngineChoice::Local);
        assert_eq!(settings.wake_word, "BlueDive");
        assert!(settings.local_model_id.is_none());
        assert!(!settings.has_accepted_cloud_consent);
        assert!(!settings.cloud_backup_enabled);
        assert!(!settings.allow_cloud_in_hands_free);
    }

    #[test]
    fn settings_round_trip_through_json_in_camel_case() {
        let settings = VoiceSettings {
            local_model_id: Some("whisper-base".into()),
            input_device_name: Some("Headset".into()),
            ..VoiceSettings::default()
        };
        let json = serde_json::to_value(&settings).unwrap();
        assert_eq!(json["localModelId"], "whisper-base");
        assert_eq!(json["hasAcceptedCloudConsent"], false);
        assert_eq!(json["engine"], "local");
        let back: VoiceSettings = serde_json::from_value(json).unwrap();
        assert_eq!(back, settings);
    }

    #[test]
    fn a_file_missing_newer_fields_still_loads_with_defaults() {
        let old: VoiceSettings = serde_json::from_str(r#"{"engine":"cloud"}"#).unwrap();
        assert_eq!(old.engine, SpeechEngineChoice::Cloud);
        assert_eq!(old.wake_word, "BlueDive");
    }

    #[test]
    fn a_negative_review_time_is_clamped_to_zero() {
        let settings = VoiceSettings {
            review_seconds: -3.0,
            ..VoiceSettings::default()
        };
        assert_eq!(settings.normalized().review_seconds, 0.0);
    }

    #[test]
    fn a_blank_wake_word_returns_to_the_default() {
        let settings = VoiceSettings {
            wake_word: "   ".into(),
            ..VoiceSettings::default()
        };
        assert_eq!(settings.normalized().wake_word, "BlueDive");
    }
}
