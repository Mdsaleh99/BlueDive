//! Speech-to-text in Google's cloud, through the user's own Gemini key.
//!
//! The recording is sent once, as a small WAV file inside the request, and the model answers
//! with the words. It shares [`GeminiConnection`] with the planner, so it uses the same key,
//! timeouts, retries and rate-limit handling, and the key never leaves that type.
//!
//! This engine sends the user's voice to Google, so it is only ever used after the user has
//! accepted that in Settings > Voice (the engine router enforces it).

use super::{SPEECH_SAMPLE_RATE, SpeechError, SpeechToText, Transcript, Utterance};
use crate::models::gemini::ask_for_text;
use crate::models::{GeminiConnection, ModelError};
use async_trait::async_trait;
use base64::Engine as _;
use base64::engine::general_purpose::STANDARD as BASE64;
use serde_json::{Value, json};
use std::io::Cursor;
use std::sync::Arc;
use tokio_util::sync::CancellationToken;

/// Speech is a simple task, so the model should answer without long deliberation.
const THINKING_LEVEL: &str = "minimal";

/// What the model is asked to do with the audio.
const TRANSCRIPTION_PROMPT: &str = "Transcribe this audio exactly. Reply with only the words \
spoken, in the language spoken, with no commentary. If there is no speech, reply with nothing.";

/// Gemini as a speech-to-text engine.
#[derive(Debug)]
pub struct GeminiSpeechEngine {
    connection: Arc<GeminiConnection>,
    model: String,
}

impl GeminiSpeechEngine {
    /// Creates an engine that asks `model` over `connection`.
    pub fn new(connection: Arc<GeminiConnection>, model: impl Into<String>) -> Self {
        Self {
            connection,
            model: model.into(),
        }
    }
}

#[async_trait]
impl SpeechToText for GeminiSpeechEngine {
    async fn transcribe_utterance(
        &self,
        utterance: &Utterance,
        cancel: &CancellationToken,
    ) -> Result<Transcript, SpeechError> {
        let wav = encode_wav(utterance)?;
        let body = build_transcription_request(&self.model, &wav);
        let answer = ask_for_text(&self.connection, &body, cancel)
            .await
            .map_err(speech_error_from_model)?;
        transcript_from_answer(&answer)
    }

    /// One request for the whole recording is faster and cheaper than one per phrase.
    fn prefers_whole_clip(&self) -> bool {
        true
    }
}

/// Writes the phrase as a 16-bit mono WAV file in memory. Nothing touches the disk.
fn encode_wav(utterance: &Utterance) -> Result<Vec<u8>, SpeechError> {
    let spec = hound::WavSpec {
        channels: 1,
        sample_rate: SPEECH_SAMPLE_RATE,
        bits_per_sample: 16,
        sample_format: hound::SampleFormat::Int,
    };
    let mut buffer = Cursor::new(Vec::new());
    {
        let mut writer =
            hound::WavWriter::new(&mut buffer, spec).map_err(|_| SpeechError::EngineFailed)?;
        for sample in &utterance.samples {
            let quantized = (sample.clamp(-1.0, 1.0) * f32::from(i16::MAX)) as i16;
            writer
                .write_sample(quantized)
                .map_err(|_| SpeechError::EngineFailed)?;
        }
        writer.finalize().map_err(|_| SpeechError::EngineFailed)?;
    }
    Ok(buffer.into_inner())
}

/// Builds the JSON body of one transcription request. It offers no tools.
fn build_transcription_request(model: &str, wav_bytes: &[u8]) -> Value {
    json!({
        "model": model,
        "input": [
            { "type": "text", "text": TRANSCRIPTION_PROMPT },
            { "type": "audio", "data": BASE64.encode(wav_bytes), "mime_type": "audio/wav" },
        ],
        "stream": true,
        "generation_config": { "thinking_level": THINKING_LEVEL },
    })
}

fn transcript_from_answer(answer: &str) -> Result<Transcript, SpeechError> {
    let text = answer.trim();
    if text.is_empty() {
        return Err(SpeechError::NoSpeechFound);
    }
    Ok(Transcript {
        text: text.to_string(),
    })
}

fn speech_error_from_model(error: ModelError) -> SpeechError {
    match error {
        ModelError::Cancelled => SpeechError::Cancelled,
        other => SpeechError::Cloud(other),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use secrecy::SecretString;
    use std::time::Duration;
    use url::Url;

    fn one_second_of_speech() -> Utterance {
        Utterance {
            samples: vec![0.5; SPEECH_SAMPLE_RATE as usize],
        }
    }

    #[test]
    fn the_wav_file_has_a_header_and_two_bytes_per_sample() {
        let wav = encode_wav(&one_second_of_speech()).unwrap();
        assert_eq!(&wav[..4], b"RIFF");
        assert_eq!(&wav[8..12], b"WAVE");
        assert_eq!(wav.len(), 44 + 2 * SPEECH_SAMPLE_RATE as usize);
    }

    #[test]
    fn loud_samples_are_clamped_instead_of_wrapping() {
        let utterance = Utterance {
            samples: vec![3.0, -3.0],
        };
        let wav = encode_wav(&utterance).unwrap();
        let first = i16::from_le_bytes([wav[44], wav[45]]);
        let second = i16::from_le_bytes([wav[46], wav[47]]);
        assert_eq!(first, i16::MAX);
        assert_eq!(second, -i16::MAX);
    }

    #[test]
    fn the_request_carries_wav_audio_and_the_transcribe_prompt() {
        let body = build_transcription_request("gemini-test", b"RIFF....");
        assert_eq!(body["model"], "gemini-test");
        assert_eq!(body["stream"], true);
        assert_eq!(body["input"][0]["type"], "text");
        assert!(
            body["input"][0]["text"]
                .as_str()
                .unwrap()
                .contains("Transcribe this audio exactly")
        );
        assert_eq!(body["input"][1]["type"], "audio");
        assert_eq!(body["input"][1]["mime_type"], "audio/wav");
        assert_eq!(body["input"][1]["data"], BASE64.encode(b"RIFF...."));
        assert!(body.get("tools").is_none(), "no tools are offered");
    }

    #[test]
    fn a_response_with_text_becomes_a_transcript() {
        let transcript = transcript_from_answer("  open notepad \n").unwrap();
        assert_eq!(transcript.text, "open notepad");
    }

    #[test]
    fn an_empty_response_is_no_speech_found() {
        assert!(matches!(
            transcript_from_answer("  \n"),
            Err(SpeechError::NoSpeechFound)
        ));
    }

    #[test]
    fn model_errors_keep_their_kind() {
        assert!(matches!(
            speech_error_from_model(ModelError::Cancelled),
            SpeechError::Cancelled
        ));
        assert!(matches!(
            speech_error_from_model(ModelError::RateLimited {
                retry_after: Some(Duration::from_secs(5))
            }),
            SpeechError::Cloud(ModelError::RateLimited { .. })
        ));
    }

    #[test]
    fn the_engine_debug_output_hides_the_key() {
        let connection = GeminiConnection::new(
            SecretString::from("super-secret-key".to_string()),
            Url::parse(GeminiConnection::DEFAULT_BASE_URL).unwrap(),
        )
        .unwrap();
        let engine = GeminiSpeechEngine::new(Arc::new(connection), "gemini-test");
        assert!(!format!("{engine:?}").contains("super-secret-key"));
    }
}
