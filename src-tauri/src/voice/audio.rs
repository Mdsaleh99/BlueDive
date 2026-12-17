//! The audio and text that move through the voice pipeline.
//!
//! Both types hold something private: what the user said. Their `Debug` output is written by
//! hand and shows only a size, so a stray `{:?}` in a log line or an error can never leak words
//! or sound.

use std::fmt;
use std::time::Duration;

/// The sample rate every speech engine receives: 16 kHz, mono. Whisper, Parakeet and Gemini all
/// accept it, and it is the rate the voice detector works at.
pub const SPEECH_SAMPLE_RATE: u32 = 16_000;

/// One stretch of speech: 16 kHz mono samples between -1.0 and 1.0.
#[derive(Clone, PartialEq)]
pub struct Utterance {
    pub samples: Vec<f32>,
}

impl Utterance {
    /// How long the speech lasts.
    pub fn duration(&self) -> Duration {
        Duration::from_secs_f64(self.samples.len() as f64 / f64::from(SPEECH_SAMPLE_RATE))
    }
}

impl fmt::Debug for Utterance {
    /// Shows the length only, never the sound.
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("Utterance")
            .field("samples", &self.samples.len())
            .finish()
    }
}

/// The words a speech engine heard.
#[derive(Clone, PartialEq, Eq)]
pub struct Transcript {
    pub text: String,
}

impl fmt::Debug for Transcript {
    /// Shows the length only, never the words.
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("Transcript")
            .field("characters", &self.text.chars().count())
            .finish()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_utterance_debug_output_shows_only_its_length() {
        let utterance = Utterance {
            samples: vec![0.25; 3],
        };
        assert_eq!(format!("{utterance:?}"), "Utterance { samples: 3 }");
    }

    #[test]
    fn a_transcript_debug_output_never_contains_the_words() {
        let transcript = Transcript {
            text: "open notepad".into(),
        };
        let shown = format!("{transcript:?}");
        assert!(!shown.contains("open notepad"));
        assert!(shown.contains("12"));
    }

    #[test]
    fn one_second_of_samples_lasts_one_second() {
        let utterance = Utterance {
            samples: vec![0.0; SPEECH_SAMPLE_RATE as usize],
        };
        assert_eq!(utterance.duration(), Duration::from_secs(1));
    }
}
