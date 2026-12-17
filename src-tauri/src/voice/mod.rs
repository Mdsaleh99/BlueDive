//! Voice input: speaking a goal instead of typing it.
//!
//! The user either holds a hotkey (push-to-talk) or turns on hands-free mode. The microphone is
//! read only while one of those is active, the audio is cleaned and cut into phrases, and a
//! speech-to-text engine turns each phrase into words. The words then go to the Dock exactly as
//! if they had been typed, so voice can never skip the safety gate, the dry-run default or the
//! Drive consent.
//!
//! Audio and transcripts live in memory only. They are never written to a file or a log, and the
//! `Debug` output of every type that holds them shows sizes, not content.
//!
//! Module map:
//!
//! | Module     | Responsibility                                                    |
//! |------------|-------------------------------------------------------------------|
//! | `audio`    | The audio and text types that move through the pipeline           |
//! | `cloud`    | Speech-to-text in Google's cloud with the user's Gemini key       |
//! | `engine`   | The interface every speech-to-text engine implements              |
//! | `error`    | One error type for everything voice can fail at                   |
//! | `local`    | Whisper and Parakeet running on this computer, kept warm in memory |
//! | `microphone` | Opening the microphone and noticing when sound stops           |
//! | `models`   | The downloadable speech models and where they are stored          |
//! | `prepare`  | Sound conversion, phrase cutting and the input level              |
//! | `router`   | Which engines run, in which order, with a privacy-first fallback  |
//! | `session`  | One voice session: phrases, early transcription, hands-free        |
//! | `settings` | What the user chose in Settings > Voice                           |

mod audio;
mod cloud;
mod engine;
mod error;
mod local;
mod microphone;
mod models;
mod prepare;
mod router;
mod session;
mod settings;
mod wake_word;

pub use audio::{SPEECH_SAMPLE_RATE, Transcript, Utterance};
pub use cloud::GeminiSpeechEngine;
pub use engine::{SpeechError, SpeechToText};
pub use error::VoiceError;
pub use local::{EngineCache, LazyLocalEngine, LocalSpeechEngine, ModelLoader, loader_for};
pub use microphone::{
    DeviceChoice, InputDeviceInfo, Microphone, MicrophoneError, MicrophoneStream, STALL_TIMEOUT,
    StallWatch, choose_device, describe_capture_error,
};
pub use models::{
    DownloadProgress, FileFetcher, HuggingFaceFetcher, LanguageSupport, ModelFamily, ModelFile,
    ModelStore, VoiceModel, catalog, download_model, find_model,
};
pub use prepare::{
    AudioResampler, EarshotDetector, SegmentationMode, SpeechSegmenter, VoiceDetector, input_level,
};
pub use router::{EngineRouter, Route, RoutePlan, SpeechUse, local_model_to_use, plan_routes};
pub use session::{
    AudioSource, DetectorFactory, LevelSink, OutcomeSink, ResourceProvider, SessionDependencies,
    SessionResources, SourceOpener, VoiceController, VoiceOutcome, new_earshot_detector,
    open_real_microphone,
};
pub use settings::{SpeechEngineChoice, VoiceSettings, load_voice_settings, save_voice_settings};
pub use wake_word::{is_stop_phrase, strip_wake_word};
