//! The microphone check: "is my microphone working?"
//!
//! Settings > Voice has a Test button. It opens the chosen microphone for two seconds, shows the
//! level live, and says in plain words what it found. It keeps nothing: no sound is saved, sent
//! or transcribed, and the report holds only four fields.

use super::microphone::{Microphone, MicrophoneError, StallWatch, choose_device};
use super::prepare::{AudioResampler, input_level};
use super::session::AudioSource;
use serde::Serialize;
use std::time::Duration;
use tokio::time::{Instant, MissedTickBehavior};

/// How long the microphone is listened to.
const CHECK_DURATION: Duration = Duration::from_secs(2);
/// How often new sound is looked at, which is also how often the live level moves.
const CHECK_TICK: Duration = Duration::from_millis(50);
/// If no sound at all arrives for this long, the microphone is treated as silent.
const NO_SOUND_TIMEOUT: Duration = Duration::from_secs(1);
/// Below this level (see [`input_level`]) the loudest moment counts as "very quiet": real speech
/// near a microphone is well above it, and a muted microphone sits at zero.
const QUIET_PEAK_LEVEL: f32 = 0.1;

const WORKING_VERDICT: &str = "Your microphone is working.";
const QUIET_VERDICT: &str =
    "Sound arrives but is very quiet. Move closer or raise the microphone volume.";

/// What the check found. Nothing in it can be turned back into sound.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MicrophoneReport {
    pub device_name: String,
    pub sound_arrives: bool,
    /// The loudest moment, from 0 (silence) to 1 (loud).
    pub peak_level: f32,
    /// One or two plain sentences for the user.
    pub verdict: String,
}

/// Turns what was measured into the sentence the user reads.
fn verdict_for(sound_arrives: bool, peak_level: f32) -> String {
    if !sound_arrives {
        MicrophoneError::NoSoundArriving.to_string()
    } else if peak_level < QUIET_PEAK_LEVEL {
        QUIET_VERDICT.to_string()
    } else {
        WORKING_VERDICT.to_string()
    }
}

/// The report for a microphone that could not be opened at all.
fn report_for_open_failure(device_name: String, error: &MicrophoneError) -> MicrophoneReport {
    MicrophoneReport {
        device_name,
        sound_arrives: false,
        peak_level: 0.0,
        verdict: error.to_string(),
    }
}

/// The name of the microphone that would be used: the preferred one if it is still plugged in,
/// otherwise the Windows default.
fn device_name_to_check(preferred_device: Option<&str>) -> String {
    let devices = Microphone::list_input_devices().unwrap_or_default();
    let chosen = match choose_device(preferred_device, &devices) {
        super::microphone::DeviceChoice::Preferred(position) => devices.get(position),
        super::microphone::DeviceChoice::SystemDefault => {
            devices.iter().find(|device| device.is_default)
        }
    };
    chosen.map_or_else(
        || "No microphone found".to_string(),
        |device| device.name.clone(),
    )
}

/// Listens to the chosen microphone for two seconds and reports what it heard, calling
/// `report_level` with the live level on the way.
pub async fn run_microphone_check(
    preferred_device: Option<&str>,
    report_level: impl FnMut(f32),
) -> MicrophoneReport {
    let device_name = device_name_to_check(preferred_device);
    match Microphone::open_input(preferred_device) {
        Ok(stream) => check_source(Box::new(stream), device_name, report_level).await,
        Err(error) => report_for_open_failure(device_name, &error),
    }
}

/// The part of the check that does not depend on real hardware, so tests can feed it sound.
async fn check_source(
    mut source: Box<dyn AudioSource>,
    device_name: String,
    mut report_level: impl FnMut(f32),
) -> MicrophoneReport {
    let mut resampler =
        match AudioResampler::new(source.input_sample_rate(), source.input_channels()) {
            Ok(resampler) => resampler,
            Err(error) => {
                return report_for_open_failure(
                    device_name,
                    &MicrophoneError::Other(error.to_string()),
                );
            }
        };

    let started_at = Instant::now();
    let mut stall_watch = StallWatch::new(NO_SOUND_TIMEOUT, started_at.into_std());
    let mut ticker = tokio::time::interval(CHECK_TICK);
    ticker.set_missed_tick_behavior(MissedTickBehavior::Skip);
    let mut peak_level = 0.0_f32;
    let mut sound_arrives = true;

    while started_at.elapsed() < CHECK_DURATION {
        ticker.tick().await;
        let now = Instant::now();
        let raw = source.take_available_samples();
        if !raw.is_empty() {
            stall_watch.record_samples(now.into_std());
            let level = input_level(&resampler.resample_to_speech_rate(&raw));
            peak_level = peak_level.max(level);
            report_level(level);
        }
        if let Some(failure) = source.failure() {
            return report_for_open_failure(device_name, &failure);
        }
        if stall_watch.check(now.into_std()).is_some() {
            sound_arrives = false;
            break;
        }
    }

    MicrophoneReport {
        device_name,
        sound_arrives,
        peak_level,
        verdict: verdict_for(sound_arrives, peak_level),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Delivers the same chunk every tick, or nothing at all.
    struct SteadySource {
        amplitude: Option<f32>,
    }

    impl AudioSource for SteadySource {
        fn input_sample_rate(&self) -> u32 {
            16_000
        }
        fn input_channels(&self) -> u16 {
            1
        }
        fn take_available_samples(&mut self) -> Vec<f32> {
            self.amplitude
                .map(|amplitude| vec![amplitude; 800])
                .unwrap_or_default()
        }
        fn failure(&self) -> Option<MicrophoneError> {
            None
        }
    }

    async fn check(amplitude: Option<f32>) -> (MicrophoneReport, usize) {
        let mut levels_reported = 0;
        let report = check_source(
            Box::new(SteadySource { amplitude }),
            "Test microphone".to_string(),
            |_| levels_reported += 1,
        )
        .await;
        (report, levels_reported)
    }

    #[tokio::test(start_paused = true)]
    async fn the_microphone_check_reports_working_for_a_steady_signal() {
        let (report, levels_reported) = check(Some(0.3)).await;
        assert!(report.sound_arrives);
        assert!(report.peak_level > 0.5, "peak was {}", report.peak_level);
        assert_eq!(report.verdict, WORKING_VERDICT);
        assert!(
            levels_reported > 10,
            "the live level was reported {levels_reported} times"
        );
    }

    #[tokio::test(start_paused = true)]
    async fn the_microphone_check_reports_no_sound_when_nothing_arrives() {
        let (report, levels_reported) = check(None).await;
        assert!(!report.sound_arrives);
        assert_eq!(report.verdict, MicrophoneError::NoSoundArriving.to_string());
        assert_eq!(levels_reported, 0);
    }

    #[tokio::test(start_paused = true)]
    async fn the_microphone_check_reports_quiet_for_a_very_low_signal() {
        let (report, _) = check(Some(0.0001)).await;
        assert!(
            report.sound_arrives,
            "a very quiet microphone still delivers sound"
        );
        assert_eq!(report.verdict, QUIET_VERDICT);
    }

    #[tokio::test(start_paused = true)]
    async fn a_muted_microphone_that_delivers_silence_is_called_quiet_not_broken() {
        let (report, _) = check(Some(0.0)).await;
        assert!(report.sound_arrives);
        assert_eq!(report.verdict, QUIET_VERDICT);
    }

    #[test]
    fn a_blocked_microphone_explains_where_to_allow_it() {
        let report = report_for_open_failure("Headset".into(), &MicrophoneError::AccessDenied);
        assert!(!report.sound_arrives);
        assert!(
            report
                .verdict
                .starts_with("Windows is blocking the microphone")
        );
    }

    #[test]
    fn the_report_never_contains_audio() {
        let report = MicrophoneReport {
            device_name: "Headset".into(),
            sound_arrives: true,
            peak_level: 0.7,
            verdict: WORKING_VERDICT.into(),
        };
        let json = serde_json::to_value(&report).unwrap();
        let mut fields: Vec<&str> = json
            .as_object()
            .unwrap()
            .keys()
            .map(String::as_str)
            .collect();
        fields.sort_unstable();
        assert_eq!(
            fields,
            ["deviceName", "peakLevel", "soundArrives", "verdict"]
        );
    }
}
