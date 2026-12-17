//! Turning raw microphone sound into clean phrases of speech.
//!
//! Microphones deliver sound in whatever format the device likes (44.1 or 48 kHz, one or more
//! channels). Speech engines want 16 kHz mono. This module converts, then cuts the continuous
//! stream into phrases with the `earshot` voice detector, so an engine only ever receives words
//! and never minutes of silence.
//!
//! Three pieces, used in this order:
//!
//! 1. [`AudioResampler`]: any device format to 16 kHz mono.
//! 2. [`SpeechSegmenter`]: finds where each phrase starts and ends.
//! 3. [`input_level`]: how loud the sound is, for the Dock's listening animation.

use super::{SPEECH_SAMPLE_RATE, Utterance, VoiceError};
use audioadapter_buffers::direct::InterleavedSlice;
use rubato::{Fft, FixedSync, Resampler};
use std::collections::VecDeque;
use std::time::Duration;

/// Input frames handed to the resampler at a time. About 21 ms at 48 kHz: small enough to keep
/// the delay low, large enough for the FFT to be efficient.
const RESAMPLER_CHUNK_FRAMES: usize = 1024;

/// A channel mix counts as "cancelled" when its energy is below this share of the loudest single
/// channel's. That happens with out-of-phase stereo or a dead channel; the loudest channel is
/// then used on its own instead of an average that has lost the voice.
const CANCELLED_MIX_ENERGY_SHARE: f32 = 0.25;

/// The quietest sound that [`input_level`] tells apart from silence, in decibels full scale.
const QUIETEST_LEVEL_DECIBELS: f32 = -50.0;

/// Converts sound from the microphone's own format to 16 kHz mono.
pub struct AudioResampler {
    input_channels: usize,
    /// `None` when the device already delivers 16 kHz.
    resampler: Option<Fft<f32>>,
    /// Mono samples at the device rate that are waiting for a full chunk.
    pending_mono: Vec<f32>,
}

impl AudioResampler {
    /// Prepares a conversion from `input_rate` Hz and `input_channels` channels.
    pub fn new(input_rate: u32, input_channels: u16) -> Result<Self, VoiceError> {
        let resampler = if input_rate == SPEECH_SAMPLE_RATE {
            None
        } else {
            let resampler = Fft::<f32>::new(
                input_rate as usize,
                SPEECH_SAMPLE_RATE as usize,
                RESAMPLER_CHUNK_FRAMES,
                1,
                FixedSync::Input,
            )
            .map_err(|error| VoiceError::Audio(error.to_string()))?;
            Some(resampler)
        };
        Ok(Self {
            input_channels: usize::from(input_channels.max(1)),
            resampler,
            pending_mono: Vec::new(),
        })
    }

    /// Converts a block of interleaved device samples. The result may be shorter than expected
    /// because a partial chunk waits for the next call.
    pub fn resample_to_speech_rate(&mut self, interleaved: &[f32]) -> Vec<f32> {
        let mono = downmix_to_mono(interleaved, self.input_channels);
        let Some(resampler) = self.resampler.as_mut() else {
            return mono;
        };
        self.pending_mono.extend_from_slice(&mono);

        let mut converted = Vec::new();
        loop {
            let frames_needed = resampler.input_frames_next();
            if self.pending_mono.len() < frames_needed {
                break;
            }
            let chunk: Vec<f32> = self.pending_mono.drain(..frames_needed).collect();
            let Ok(adapter) = InterleavedSlice::new(&chunk, 1, frames_needed) else {
                break;
            };
            match resampler.process(&adapter, None) {
                Ok(output) => converted.extend(output.take_data()),
                Err(error) => {
                    tracing::warn!(%error, "dropped a block of audio that could not be resampled");
                    break;
                }
            }
        }
        converted
    }
}

/// Mixes interleaved channels down to one. The channels are averaged, unless the average lost
/// most of the sound (out-of-phase channels cancel, a dead channel halves the volume), in which
/// case the loudest channel is used instead.
fn downmix_to_mono(interleaved: &[f32], channels: usize) -> Vec<f32> {
    if channels <= 1 {
        return interleaved.to_vec();
    }
    let mixed: Vec<f32> = interleaved
        .chunks_exact(channels)
        .map(|frame| frame.iter().sum::<f32>() / channels as f32)
        .collect();

    let loudest_channel = (0..channels)
        .map(|channel| {
            let energy: f32 = interleaved
                .iter()
                .skip(channel)
                .step_by(channels)
                .map(|sample| sample * sample)
                .sum();
            (channel, energy)
        })
        .max_by(|first, second| first.1.total_cmp(&second.1));
    let mixed_energy: f32 = mixed.iter().map(|sample| sample * sample).sum();

    match loudest_channel {
        Some((channel, loudest_energy))
            if mixed_energy < loudest_energy * CANCELLED_MIX_ENERGY_SHARE =>
        {
            interleaved
                .iter()
                .skip(channel)
                .step_by(channels)
                .copied()
                .collect()
        }
        _ => mixed,
    }
}

/// How loud a block of sound is, from 0.0 (silence) to 1.0 (full scale): the root-mean-square
/// level in decibels, mapped linearly from -50 dB to 0 dB.
pub fn input_level(samples: &[f32]) -> f32 {
    if samples.is_empty() {
        return 0.0;
    }
    let mean_square =
        samples.iter().map(|sample| sample * sample).sum::<f32>() / samples.len() as f32;
    if mean_square <= 0.0 {
        return 0.0;
    }
    let decibels = 10.0 * mean_square.log10();
    ((decibels - QUIETEST_LEVEL_DECIBELS) / -QUIETEST_LEVEL_DECIBELS).clamp(0.0, 1.0)
}

// --- Cutting speech into phrases -------------------------------------------------------------

/// Samples in one frame the voice detector looks at: 16 ms at 16 kHz. `earshot` requires
/// exactly this size.
const FRAME_SAMPLES: usize = 256;
/// Milliseconds one frame lasts.
const FRAME_MILLISECONDS: u64 = 16;

/// Sound kept from before speech is detected, so the first syllable is not clipped.
const PREROLL: Duration = Duration::from_millis(300);
/// Silence that ends a phrase while a key is held. Longer than hands-free because the user
/// controls the end by letting go, so a thinking pause should not split the sentence.
const PUSH_TO_TALK_PHRASE_BREAK: Duration = Duration::from_millis(600);
/// Silence that ends a request in hands-free mode, where nothing else marks the end.
const HANDS_FREE_HANGOVER: Duration = Duration::from_millis(500);
/// A burst of voice shorter than this is a cough or a click, not speech.
const MINIMUM_SPEECH: Duration = Duration::from_millis(250);
/// The longest single phrase. A longer one is cut here and the next starts straight away.
const MAXIMUM_UTTERANCE: Duration = Duration::from_secs(30);

/// How many detector frames last `duration`, rounded up.
const fn frames_in(duration: Duration) -> usize {
    (duration.as_millis() as u64).div_ceil(FRAME_MILLISECONDS) as usize
}

/// How the end of a phrase is decided.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SegmentationMode {
    /// A key is held: long pauses split phrases (so each can be transcribed early), and
    /// releasing the key ends the last one.
    PushToTalk,
    /// Hands-free: a shorter silence ends each request.
    HandsFree,
}

impl SegmentationMode {
    fn silent_frames_that_end_a_phrase(self) -> usize {
        match self {
            Self::PushToTalk => frames_in(PUSH_TO_TALK_PHRASE_BREAK),
            Self::HandsFree => frames_in(HANDS_FREE_HANGOVER),
        }
    }
}

/// Decides whether one frame of sound contains a voice.
pub trait VoiceDetector {
    /// `frame` holds exactly [`FRAME_SAMPLES`] samples.
    fn is_voice(&mut self, frame: &[f32]) -> bool;
}

/// The real detector: `earshot`, a small neural voice-activity detector that works in any
/// language and tolerates fans, hum and room noise.
pub struct EarshotDetector {
    detector: Box<earshot::Detector>,
}

impl Default for EarshotDetector {
    fn default() -> Self {
        Self {
            detector: earshot::Detector::default_boxed(),
        }
    }
}

impl VoiceDetector for EarshotDetector {
    fn is_voice(&mut self, frame: &[f32]) -> bool {
        self.detector.predict(frame).is_voice()
    }
}

/// A phrase being collected.
struct OpenPhrase {
    samples: Vec<f32>,
    voiced_frames: usize,
    silent_frames_in_a_row: usize,
}

/// Cuts a stream of 16 kHz mono sound into [`Utterance`]s, one per phrase.
pub struct SpeechSegmenter<Detector: VoiceDetector> {
    detector: Detector,
    mode: SegmentationMode,
    /// Samples that do not fill a whole frame yet.
    partial_frame: Vec<f32>,
    /// The latest quiet frames, kept so a phrase can start slightly before the voice does.
    preroll: VecDeque<Vec<f32>>,
    open_phrase: Option<OpenPhrase>,
}

impl<Detector: VoiceDetector> SpeechSegmenter<Detector> {
    pub fn new(mode: SegmentationMode, detector: Detector) -> Self {
        Self {
            detector,
            mode,
            partial_frame: Vec::new(),
            preroll: VecDeque::new(),
            open_phrase: None,
        }
    }

    /// Feeds more 16 kHz mono sound and returns every phrase that ended because of it.
    pub fn push_samples(&mut self, samples: &[f32]) -> Vec<Utterance> {
        self.partial_frame.extend_from_slice(samples);
        let whole_frames = self.partial_frame.len() / FRAME_SAMPLES;
        let frame_samples: Vec<f32> = self
            .partial_frame
            .drain(..whole_frames * FRAME_SAMPLES)
            .collect();

        let mut finished = Vec::new();
        for frame in frame_samples.as_chunks::<FRAME_SAMPLES>().0 {
            if let Some(utterance) = self.push_frame(frame) {
                finished.push(utterance);
            }
        }
        finished
    }

    /// Ends the stream: returns the phrase still being collected, if it holds enough speech.
    pub fn finish(&mut self) -> Option<Utterance> {
        self.partial_frame.clear();
        self.preroll.clear();
        self.open_phrase.take().and_then(into_utterance)
    }

    fn push_frame(&mut self, frame: &[f32]) -> Option<Utterance> {
        let is_voice = self.detector.is_voice(frame);

        let Some(phrase) = self.open_phrase.as_mut() else {
            if is_voice {
                let mut samples: Vec<f32> = self.preroll.drain(..).flatten().collect();
                samples.extend_from_slice(frame);
                self.open_phrase = Some(OpenPhrase {
                    samples,
                    voiced_frames: 1,
                    silent_frames_in_a_row: 0,
                });
            } else {
                if self.preroll.len() == frames_in(PREROLL) {
                    self.preroll.pop_front();
                }
                self.preroll.push_back(frame.to_vec());
            }
            return None;
        };

        phrase.samples.extend_from_slice(frame);
        if is_voice {
            phrase.voiced_frames += 1;
            phrase.silent_frames_in_a_row = 0;
        } else {
            phrase.silent_frames_in_a_row += 1;
        }

        let ended_by_silence =
            phrase.silent_frames_in_a_row >= self.mode.silent_frames_that_end_a_phrase();
        let reached_maximum = phrase.samples.len() >= frames_in(MAXIMUM_UTTERANCE) * FRAME_SAMPLES;
        if ended_by_silence || reached_maximum {
            return self.open_phrase.take().and_then(into_utterance);
        }
        None
    }
}

/// Keeps a phrase only if it holds enough voice to be speech.
fn into_utterance(phrase: OpenPhrase) -> Option<Utterance> {
    (phrase.voiced_frames >= frames_in(MINIMUM_SPEECH)).then_some(Utterance {
        samples: phrase.samples,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Answers "voice" or "not voice" frame by frame from a script, so the tests do not depend on
    /// what a neural network makes of generated tones.
    struct ScriptedDetector {
        script: VecDeque<bool>,
    }

    impl ScriptedDetector {
        fn new(script: Vec<bool>) -> Self {
            Self {
                script: script.into(),
            }
        }
    }

    impl VoiceDetector for ScriptedDetector {
        fn is_voice(&mut self, _frame: &[f32]) -> bool {
            self.script.pop_front().unwrap_or(false)
        }
    }

    /// A script with `voice_frames` of voice and `quiet_frames` of quiet, in that order.
    fn voice_then_quiet(voice_frames: usize, quiet_frames: usize) -> Vec<bool> {
        let mut script = vec![true; voice_frames];
        script.extend(vec![false; quiet_frames]);
        script
    }

    fn samples_for(frames: usize) -> Vec<f32> {
        vec![0.1; frames * FRAME_SAMPLES]
    }

    fn segmenter(mode: SegmentationMode, script: Vec<bool>) -> SpeechSegmenter<ScriptedDetector> {
        SpeechSegmenter::new(mode, ScriptedDetector::new(script))
    }

    #[test]
    fn silence_alone_produces_no_utterance() {
        let mut segmenter = segmenter(SegmentationMode::HandsFree, vec![false; 200]);
        assert!(segmenter.push_samples(&samples_for(200)).is_empty());
        assert!(segmenter.finish().is_none());
    }

    #[test]
    fn push_to_talk_emits_a_phrase_at_each_long_pause_and_the_last_one_on_finish() {
        let mut script = voice_then_quiet(20, 40);
        script.extend(voice_then_quiet(20, 0));
        let mut segmenter = segmenter(SegmentationMode::PushToTalk, script);

        let early = segmenter.push_samples(&samples_for(80));
        assert_eq!(early.len(), 1, "the first phrase ends at the long pause");
        assert!(
            segmenter.finish().is_some(),
            "the second phrase is still open"
        );
    }

    #[test]
    fn push_to_talk_with_no_voice_heard_returns_nothing_on_finish() {
        let mut segmenter = segmenter(SegmentationMode::PushToTalk, vec![false; 50]);
        segmenter.push_samples(&samples_for(50));
        assert!(segmenter.finish().is_none());
    }

    #[test]
    fn hands_free_ends_an_utterance_after_the_hangover_of_silence() {
        // 34 quiet frames last 544 ms: past hands-free's 500 ms, short of push-to-talk's 600 ms.
        let script = voice_then_quiet(20, 34);
        let mut hands_free = segmenter(SegmentationMode::HandsFree, script.clone());
        assert_eq!(hands_free.push_samples(&samples_for(54)).len(), 1);

        let mut push_to_talk = segmenter(SegmentationMode::PushToTalk, script);
        assert!(push_to_talk.push_samples(&samples_for(54)).is_empty());
    }

    #[test]
    fn an_utterance_includes_the_preroll_before_speech_starts() {
        let mut script = vec![false; 30];
        script.extend(vec![true; 20]);
        let mut segmenter = segmenter(SegmentationMode::PushToTalk, script);
        segmenter.push_samples(&samples_for(50));
        let utterance = segmenter.finish().expect("speech was heard");
        let expected_frames = frames_in(PREROLL) + 20;
        assert_eq!(utterance.samples.len(), expected_frames * FRAME_SAMPLES);
    }

    #[test]
    fn an_utterance_is_cut_at_the_maximum_length() {
        let frames = frames_in(MAXIMUM_UTTERANCE) + 10;
        let mut segmenter = segmenter(SegmentationMode::PushToTalk, vec![true; frames]);
        let utterances = segmenter.push_samples(&samples_for(frames));
        assert_eq!(utterances.len(), 1);
        assert_eq!(
            utterances[0].samples.len(),
            frames_in(MAXIMUM_UTTERANCE) * FRAME_SAMPLES
        );
    }

    #[test]
    fn a_burst_shorter_than_the_minimum_speech_is_dropped() {
        let mut segmenter = segmenter(SegmentationMode::HandsFree, voice_then_quiet(10, 40));
        assert!(segmenter.push_samples(&samples_for(50)).is_empty());
        assert!(segmenter.finish().is_none());
    }

    #[test]
    fn speech_followed_by_steady_noise_that_is_not_voice_still_ends_the_utterance() {
        // A fan after the words: the detector says "not voice", so the phrase must end instead
        // of running to the 30 second cap.
        let mut segmenter = segmenter(SegmentationMode::HandsFree, voice_then_quiet(20, 400));
        let utterances = segmenter.push_samples(&samples_for(420));
        assert_eq!(utterances.len(), 1);
        assert!(
            utterances[0].samples.len() < 2 * 16_000,
            "the phrase ended well before the cap"
        );
    }

    #[test]
    fn a_partial_frame_waits_for_the_next_call() {
        let mut segmenter = segmenter(SegmentationMode::HandsFree, vec![true; 2]);
        segmenter.push_samples(&vec![0.1; FRAME_SAMPLES / 2]);
        segmenter.push_samples(&vec![0.1; FRAME_SAMPLES / 2]);
        // One whole frame was assembled from the two halves.
        assert_eq!(segmenter.detector.script.len(), 1);
    }

    #[test]
    fn already_16_khz_mono_passes_through_unchanged() {
        let mut resampler = AudioResampler::new(SPEECH_SAMPLE_RATE, 1).unwrap();
        let input = vec![0.1, -0.2, 0.3];
        assert_eq!(resampler.resample_to_speech_rate(&input), input);
    }

    #[test]
    fn resampling_48000_hz_stereo_gives_one_third_as_many_mono_samples() {
        let mut resampler = AudioResampler::new(48_000, 2).unwrap();
        let one_second_of_stereo = vec![0.1_f32; 48_000 * 2];
        let converted = resampler.resample_to_speech_rate(&one_second_of_stereo);
        // A partial chunk and the filter delay stay behind, so the result is a little short.
        assert!(
            (15_000..=16_000).contains(&converted.len()),
            "got {} samples",
            converted.len()
        );
    }

    #[test]
    fn an_out_of_phase_stereo_pair_still_gives_sound() {
        let interleaved = [0.5, -0.5, 0.4, -0.4, 0.3, -0.3];
        let mono = downmix_to_mono(&interleaved, 2);
        assert!(mono.iter().any(|sample| sample.abs() > 0.2));
    }

    #[test]
    fn one_dead_channel_does_not_halve_the_volume() {
        let interleaved = [0.8, 0.0, -0.8, 0.0, 0.8, 0.0];
        let mono = downmix_to_mono(&interleaved, 2);
        assert!(mono.iter().all(|sample| sample.abs() > 0.7));
    }

    #[test]
    fn two_matching_channels_are_averaged() {
        let mono = downmix_to_mono(&[0.2, 0.4, 0.2, 0.4], 2);
        assert_eq!(mono.len(), 2);
        assert!((mono[0] - 0.3).abs() < 1e-6);
    }

    #[test]
    fn input_level_of_silence_is_zero_and_of_full_scale_is_one() {
        assert_eq!(input_level(&[0.0; 100]), 0.0);
        assert_eq!(input_level(&[]), 0.0);
        assert!((input_level(&[1.0; 100]) - 1.0).abs() < 1e-6);
    }

    #[test]
    fn input_level_rises_with_volume() {
        assert!(input_level(&[0.5; 100]) > input_level(&[0.05; 100]));
    }
}
