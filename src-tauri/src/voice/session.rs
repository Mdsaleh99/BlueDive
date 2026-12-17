//! One voice session: from pressing the key (or turning hands-free on) to a finished goal.
//!
//! A session reads the microphone, cuts the sound into phrases, and hands each phrase to the
//! speech engine. While a key is held, every finished phrase is transcribed at once in the
//! background, so by the time the key is released only the last phrase is still to do. That is
//! why speaking a long request does not make the user wait longer.
//!
//! Hands-free mode keeps listening and keeps only what starts with the wake word (or a stop
//! phrase); everything else is dropped as soon as it is transcribed.
//!
//! The words are only ever reported as a [`VoiceOutcome`]. They go to the Dock exactly as if they
//! had been typed, so voice cannot skip the safety gate or the Drive consent. Audio and words
//! stay in memory: nothing here writes them to a file or a log.

use super::latency::{LatencyClock, SystemClock};
use super::microphone::{Microphone, MicrophoneError, MicrophoneStream, STALL_TIMEOUT, StallWatch};
use super::prepare::{
    AudioResampler, EarshotDetector, SegmentationMode, SpeechSegmenter, VoiceDetector, input_level,
};
use super::router::SpeechUse;
use super::wake_word::{is_stop_phrase, strip_wake_word};
use super::{SpeechError, SpeechToText, Transcript, Utterance, VoiceError};
use crate::quick;
use std::fmt;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;
use tokio::sync::{Notify, mpsc};
use tokio::task::JoinHandle;
use tokio::time::{Instant, MissedTickBehavior};
use tokio_util::sync::CancellationToken;

/// How often the session looks for new sound. Short enough that releasing the key feels instant.
const TICK: Duration = Duration::from_millis(20);
/// The longest a key may be held; the session then finishes by itself.
const HOLD_TO_TALK_LIMIT: Duration = Duration::from_secs(30);
/// Hands-free turns itself off after this long without anyone speaking.
const HANDS_FREE_IDLE_LIMIT: Duration = Duration::from_secs(60);
/// Hands-free turns itself off after this long in total, so a forgotten microphone does not stay
/// open all day.
const HANDS_FREE_TOTAL_LIMIT: Duration = Duration::from_secs(10 * 60);
/// The Dock redraws its level animation at most this often (about 15 times a second).
const LEVEL_INTERVAL: Duration = Duration::from_millis(66);

/// Where sound comes from. The real one is the microphone; tests use a scripted one.
pub trait AudioSource: Send {
    fn input_sample_rate(&self) -> u32;
    fn input_channels(&self) -> u16;
    /// Everything captured since the last call.
    fn take_available_samples(&mut self) -> Vec<f32>;
    /// Why capture stopped, if it did.
    fn failure(&self) -> Option<MicrophoneError>;
}

impl AudioSource for MicrophoneStream {
    fn input_sample_rate(&self) -> u32 {
        MicrophoneStream::input_sample_rate(self)
    }
    fn input_channels(&self) -> u16 {
        MicrophoneStream::input_channels(self)
    }
    fn take_available_samples(&mut self) -> Vec<f32> {
        MicrophoneStream::take_available_samples(self)
    }
    fn failure(&self) -> Option<MicrophoneError> {
        MicrophoneStream::failure(self)
    }
}

/// Lets a boxed detector be used wherever a detector is expected.
impl VoiceDetector for Box<dyn VoiceDetector + Send> {
    fn is_voice(&mut self, frame: &[f32]) -> bool {
        (**self).is_voice(frame)
    }
}

/// What a session reports back.
#[derive(Clone, PartialEq, Eq)]
pub enum VoiceOutcome {
    /// The words to run, exactly as if the user had typed them.
    Goal(String),
    /// The user said "stop" in hands-free mode.
    StopRequested,
    /// Nothing worth acting on was heard.
    NothingUseful,
    /// Hands-free turned itself off (silence for a minute, or ten minutes passed).
    HandsFreeEnded,
    /// Listening failed. The text is a full sentence for the user.
    Problem(String),
}

/// Shows what happened, never the words themselves.
impl fmt::Debug for VoiceOutcome {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Goal(words) => write!(formatter, "Goal(<{} characters>)", words.chars().count()),
            Self::StopRequested => formatter.write_str("StopRequested"),
            Self::NothingUseful => formatter.write_str("NothingUseful"),
            Self::HandsFreeEnded => formatter.write_str("HandsFreeEnded"),
            Self::Problem(message) => write!(formatter, "Problem({message})"),
        }
    }
}

/// Everything one session needs, chosen when it starts (so a settings change applies next time).
pub struct SessionResources {
    pub engine: Arc<dyn SpeechToText>,
    pub wake_word: String,
    pub input_device_name: Option<String>,
}

pub type OutcomeSink = Arc<dyn Fn(VoiceOutcome) + Send + Sync>;
pub type LevelSink = Arc<dyn Fn(f32) + Send + Sync>;
pub type ResourceProvider =
    Arc<dyn Fn(SpeechUse) -> Result<SessionResources, VoiceError> + Send + Sync>;
pub type SourceOpener =
    Arc<dyn Fn(Option<&str>) -> Result<Box<dyn AudioSource>, MicrophoneError> + Send + Sync>;
pub type DetectorFactory = Arc<dyn Fn() -> Box<dyn VoiceDetector + Send> + Send + Sync>;

/// Opens the real microphone.
pub fn open_real_microphone(
    preferred_device_name: Option<&str>,
) -> Result<Box<dyn AudioSource>, MicrophoneError> {
    Ok(Box::new(Microphone::open_input(preferred_device_name)?))
}

/// Creates the real voice detector.
pub fn new_earshot_detector() -> Box<dyn VoiceDetector + Send> {
    Box::new(EarshotDetector::default())
}

/// How a session reaches the rest of the app.
pub struct SessionDependencies {
    pub resources: ResourceProvider,
    pub open_source: SourceOpener,
    pub new_detector: DetectorFactory,
    pub outcomes: OutcomeSink,
    pub levels: LevelSink,
}

/// Sends the input level to the Dock no more than about fifteen times a second.
struct LevelThrottle {
    last_sent_at: Option<Instant>,
}

impl LevelThrottle {
    fn should_send(&mut self, now: Instant) -> bool {
        let due = self
            .last_sent_at
            .is_none_or(|last| now.duration_since(last) >= LEVEL_INTERVAL);
        if due {
            self.last_sent_at = Some(now);
        }
        due
    }
}

/// How a listening loop ended.
enum Ending {
    /// Stopped from outside (Stop button, Esc twice, the stop phrase). The Dock is told, so it
    /// stops showing "Listening" and the hands-free button turns off.
    Stopped,
    /// Finished with an outcome to report.
    Finished(VoiceOutcome),
    /// Hands-free turned itself off.
    HandsFreeOff,
}

type PhraseResult = Result<Transcript, SpeechError>;

/// The state of one running session.
struct Listener {
    source: Box<dyn AudioSource>,
    engine: Arc<dyn SpeechToText>,
    speech_use: SpeechUse,
    wake_word: String,
    segmenter: SpeechSegmenter<Box<dyn VoiceDetector + Send>>,
    resampler: AudioResampler,
    stall_watch: StallWatch,
    level_throttle: LevelThrottle,
    outcomes: OutcomeSink,
    levels: LevelSink,
    cancel: CancellationToken,
    started_at: Instant,
    last_speech_at: Instant,
    heard_a_phrase: bool,
    /// A cloud engine gets one clip at the end, so the whole recording is kept for it.
    wants_whole_clip: bool,
    whole_clip: Vec<f32>,
    /// Hold-to-talk: phrases already being transcribed, in the order they were spoken.
    early_phrases: Vec<JoinHandle<PhraseResult>>,
    /// Hands-free: finished transcripts come back through here.
    results_sender: mpsc::UnboundedSender<PhraseResult>,
    /// Hold-to-talk: runs from letting go of the key until the Dock shows what was heard.
    latency: Option<LatencyClock>,
}

impl Listener {
    fn is_hands_free(&self) -> bool {
        self.speech_use == SpeechUse::HandsFree
    }

    async fn listen(
        &mut self,
        release: &Notify,
        results: &mut mpsc::UnboundedReceiver<PhraseResult>,
    ) -> Ending {
        let cancel = self.cancel.clone();
        let is_hands_free = self.is_hands_free();
        let mut ticker = tokio::time::interval(TICK);
        ticker.set_missed_tick_behavior(MissedTickBehavior::Skip);
        let mut release_requested = false;

        loop {
            tokio::select! {
                biased;
                () = cancel.cancelled() => return Ending::Stopped,
                () = release.notified(), if !is_hands_free => release_requested = true,
                Some(result) = results.recv() => {
                    if let Some(ending) = self.handle_hands_free_result(result) {
                        return ending;
                    }
                    continue;
                }
                _ = ticker.tick() => {}
            }

            let now = Instant::now();
            if let Some(ending) = self.pull_audio(now) {
                return ending;
            }
            if is_hands_free {
                let idle = now.duration_since(self.last_speech_at) >= HANDS_FREE_IDLE_LIMIT;
                let too_long = now.duration_since(self.started_at) >= HANDS_FREE_TOTAL_LIMIT;
                if idle || too_long {
                    return Ending::HandsFreeOff;
                }
            } else if release_requested || now.duration_since(self.started_at) >= HOLD_TO_TALK_LIMIT
            {
                return self.finish_hold_to_talk().await;
            }
        }
    }

    /// Reads new sound, reports the level and starts transcribing any phrase that just ended.
    /// Returns an ending if the microphone failed.
    fn pull_audio(&mut self, now: Instant) -> Option<Ending> {
        let raw = self.source.take_available_samples();
        if !raw.is_empty() {
            self.stall_watch.record_samples(now.into_std());
            let speech_rate = self.resampler.resample_to_speech_rate(&raw);
            if self.level_throttle.should_send(now) {
                (self.levels)(input_level(&speech_rate));
            }
            // Only hold-to-talk sends the whole clip at the end. Hands-free sends phrase by
            // phrase, so keeping the clip there would only pile up memory for up to ten minutes.
            if self.wants_whole_clip && !self.is_hands_free() {
                self.whole_clip.extend_from_slice(&speech_rate);
            }
            for phrase in self.segmenter.push_samples(&speech_rate) {
                self.last_speech_at = now;
                self.start_transcribing(phrase);
            }
        }
        let failure = self
            .source
            .failure()
            .or_else(|| self.stall_watch.check(now.into_std()))?;
        Some(Ending::Finished(VoiceOutcome::Problem(failure.to_string())))
    }

    /// Sends one finished phrase to the engine without waiting for the answer.
    fn start_transcribing(&mut self, phrase: Utterance) {
        self.heard_a_phrase = true;
        if self.wants_whole_clip && !self.is_hands_free() {
            return;
        }
        let engine = Arc::clone(&self.engine);
        let cancel = self.cancel.child_token();
        if self.is_hands_free() {
            let sender = self.results_sender.clone();
            tokio::spawn(async move {
                let result = engine.transcribe_utterance(&phrase, &cancel).await;
                // The session may already be over; then nobody is waiting for the answer.
                let _ = sender.send(result);
            });
        } else {
            self.early_phrases.push(tokio::spawn(async move {
                engine.transcribe_utterance(&phrase, &cancel).await
            }));
        }
    }

    /// Hands-free keeps only requests that start with the wake word, and stop phrases.
    fn handle_hands_free_result(&mut self, result: PhraseResult) -> Option<Ending> {
        match result {
            Ok(transcript) => {
                if is_stop_phrase(&transcript.text, &self.wake_word) {
                    (self.outcomes)(VoiceOutcome::StopRequested);
                } else if let Some(goal) = strip_wake_word(&transcript.text, &self.wake_word) {
                    (self.outcomes)(VoiceOutcome::Goal(goal));
                }
                None
            }
            Err(SpeechError::NoSpeechFound | SpeechError::Cancelled) => None,
            Err(error) => Some(Ending::Finished(VoiceOutcome::Problem(error.to_string()))),
        }
    }

    /// The key was released: transcribe what is left and join everything into one goal.
    async fn finish_hold_to_talk(&mut self) -> Ending {
        self.latency = Some(LatencyClock::start(Arc::new(SystemClock)));
        if let Some(last_phrase) = self.segmenter.finish() {
            self.start_transcribing(last_phrase);
        }
        if !self.heard_a_phrase {
            return Ending::Finished(VoiceOutcome::NothingUseful);
        }

        let mut texts = Vec::new();
        if self.wants_whole_clip {
            let clip = Utterance {
                samples: std::mem::take(&mut self.whole_clip),
            };
            let engine = Arc::clone(&self.engine);
            let result = tokio::select! {
                () = self.cancel.cancelled() => return Ending::Stopped,
                result = engine.transcribe_utterance(&clip, &self.cancel) => result,
            };
            if let Some(ending) = collect_text(result, &mut texts) {
                return ending;
            }
        } else {
            for handle in std::mem::take(&mut self.early_phrases) {
                let joined = tokio::select! {
                    () = self.cancel.cancelled() => return Ending::Stopped,
                    joined = handle => joined,
                };
                let result = joined.unwrap_or(Err(SpeechError::EngineFailed));
                if let Some(ending) = collect_text(result, &mut texts) {
                    return ending;
                }
            }
        }

        let goal = texts.join(" ");
        let goal = goal.trim();
        if goal.is_empty() {
            Ending::Finished(VoiceOutcome::NothingUseful)
        } else {
            if let Some(stopwatch) = self.latency.as_mut() {
                stopwatch.mark_transcript();
            }
            Ending::Finished(VoiceOutcome::Goal(goal.to_string()))
        }
    }
}

/// Adds a phrase's words to `texts`. Silence is skipped. A real failure ends the session, because
/// a goal with a missing phrase would be wrong.
fn collect_text(result: PhraseResult, texts: &mut Vec<String>) -> Option<Ending> {
    match result {
        Ok(transcript) => {
            texts.push(transcript.text);
            None
        }
        Err(SpeechError::NoSpeechFound) => None,
        Err(SpeechError::Cancelled) => Some(Ending::Stopped),
        Err(error) => Some(Ending::Finished(VoiceOutcome::Problem(error.to_string()))),
    }
}

/// A session that is running.
struct ActiveSession {
    id: u64,
    speech_use: SpeechUse,
    release: Arc<Notify>,
    cancel: CancellationToken,
}

#[derive(Default)]
struct ControllerState {
    active: Option<ActiveSession>,
    next_session_id: u64,
}

/// Starts, finishes and stops voice sessions. At most one runs at a time.
pub struct VoiceController {
    dependencies: Arc<SessionDependencies>,
    runtime: tokio::runtime::Handle,
    state: Arc<Mutex<ControllerState>>,
}

/// Shows whether a session is running, never what it heard.
impl fmt::Debug for VoiceController {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("VoiceController")
            .field("is_active", &self.is_active())
            .finish()
    }
}

impl VoiceController {
    /// `runtime` runs the sessions; it is a handle because key presses arrive on other threads.
    pub fn new(dependencies: SessionDependencies, runtime: tokio::runtime::Handle) -> Self {
        Self {
            dependencies: Arc::new(dependencies),
            runtime,
            state: Arc::new(Mutex::new(ControllerState::default())),
        }
    }

    fn lock_state(&self) -> std::sync::MutexGuard<'_, ControllerState> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    pub fn is_active(&self) -> bool {
        self.lock_state().active.is_some()
    }

    /// The key went down. A second press while a session runs is ignored.
    pub fn begin_hold_to_talk(&self) {
        self.start(SpeechUse::HoldToTalk);
    }

    /// The key was released: transcribe what is left and report the goal.
    pub fn finish_hold_to_talk(&self) {
        let state = self.lock_state();
        if let Some(active) = state
            .active
            .as_ref()
            .filter(|active| active.speech_use == SpeechUse::HoldToTalk)
        {
            // `notify_one` remembers the release even if the session has not looked yet.
            active.release.notify_one();
        }
    }

    pub fn start_hands_free(&self) {
        self.start(SpeechUse::HandsFree);
    }

    pub fn stop_hands_free(&self) {
        let mut state = self.lock_state();
        let is_hands_free = state
            .active
            .as_ref()
            .is_some_and(|active| active.speech_use == SpeechUse::HandsFree);
        if is_hands_free && let Some(active) = state.active.take() {
            active.cancel.cancel();
        }
    }

    /// The single stop path: closes the microphone and drops any unfinished transcription.
    /// Returns whether anything was running.
    pub fn stop_everything(&self) -> bool {
        match self.lock_state().active.take() {
            Some(active) => {
                active.cancel.cancel();
                true
            }
            None => false,
        }
    }

    fn start(&self, speech_use: SpeechUse) {
        let mut state = self.lock_state();
        if state.active.is_some() {
            return;
        }
        let resources = match (self.dependencies.resources)(speech_use) {
            Ok(resources) => resources,
            Err(error) => {
                (self.dependencies.outcomes)(VoiceOutcome::Problem(error.to_string()));
                return;
            }
        };

        let id = state.next_session_id;
        state.next_session_id += 1;
        let release = Arc::new(Notify::new());
        let cancel = CancellationToken::new();
        state.active = Some(ActiveSession {
            id,
            speech_use,
            release: Arc::clone(&release),
            cancel: cancel.clone(),
        });
        drop(state);

        let dependencies = Arc::clone(&self.dependencies);
        let state_handle = Arc::clone(&self.state);
        self.runtime.spawn(async move {
            run_session(&dependencies, resources, speech_use, release, cancel).await;
            let mut state = state_handle.lock().unwrap_or_else(PoisonError::into_inner);
            if state.active.as_ref().is_some_and(|active| active.id == id) {
                state.active = None;
            }
        });
    }
}

/// Opens the microphone, listens until the session ends, and reports how it ended.
async fn run_session(
    dependencies: &SessionDependencies,
    resources: SessionResources,
    speech_use: SpeechUse,
    release: Arc<Notify>,
    cancel: CancellationToken,
) {
    // Models take seconds to load, so loading starts now, while the user is still talking,
    // instead of after they finish.
    let engine_to_warm_up = Arc::clone(&resources.engine);
    tokio::spawn(async move { engine_to_warm_up.warm_up().await });

    // Opening takes a few milliseconds; it runs here rather than on the key-press thread.
    let source = match (dependencies.open_source)(resources.input_device_name.as_deref()) {
        Ok(source) => source,
        Err(error) => {
            (dependencies.outcomes)(VoiceOutcome::Problem(error.to_string()));
            return;
        }
    };
    let resampler = match AudioResampler::new(source.input_sample_rate(), source.input_channels()) {
        Ok(resampler) => resampler,
        Err(error) => {
            (dependencies.outcomes)(VoiceOutcome::Problem(error.to_string()));
            return;
        }
    };

    let mode = match speech_use {
        SpeechUse::HoldToTalk => SegmentationMode::PushToTalk,
        SpeechUse::HandsFree => SegmentationMode::HandsFree,
    };
    let started_at = Instant::now();
    let (results_sender, mut results) = mpsc::unbounded_channel();
    let mut listener = Listener {
        wants_whole_clip: resources.engine.prefers_whole_clip(),
        source,
        engine: resources.engine,
        speech_use,
        wake_word: resources.wake_word,
        segmenter: SpeechSegmenter::new(mode, (dependencies.new_detector)()),
        resampler,
        stall_watch: StallWatch::new(STALL_TIMEOUT, started_at.into_std()),
        level_throttle: LevelThrottle { last_sent_at: None },
        outcomes: Arc::clone(&dependencies.outcomes),
        levels: Arc::clone(&dependencies.levels),
        cancel,
        started_at,
        last_speech_at: started_at,
        heard_a_phrase: false,
        whole_clip: Vec::new(),
        early_phrases: Vec::new(),
        results_sender,
        latency: None,
    };

    match listener.listen(&release, &mut results).await {
        Ending::Stopped => (dependencies.outcomes)(VoiceOutcome::HandsFreeEnded),
        Ending::Finished(outcome) => {
            // Whether the goal needs the model is decided before the words are handed over.
            let used_model = match &outcome {
                VoiceOutcome::Goal(goal) => Some(!quick::can_finish_without_model(goal)),
                _ => None,
            };
            (dependencies.outcomes)(outcome);
            if let (Some(used_model), Some(stopwatch)) = (used_model, listener.latency.take()) {
                stopwatch.finish(used_model).log();
            }
        }
        Ending::HandsFreeOff => (dependencies.outcomes)(VoiceOutcome::HandsFreeEnded),
    }
    // Dropping the listener here closes the microphone.
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::VecDeque;
    use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

    /// 20 ms at 16 kHz: one tick of sound.
    const CHUNK_SAMPLES: usize = 320;

    /// Counts as voice when the frame is loud, so tests do not depend on a neural network.
    struct LoudnessDetector;

    impl VoiceDetector for LoudnessDetector {
        fn is_voice(&mut self, frame: &[f32]) -> bool {
            frame.iter().any(|sample| sample.abs() > 0.1)
        }
    }

    fn tone(milliseconds: usize) -> Vec<Vec<f32>> {
        vec![vec![0.5; CHUNK_SAMPLES]; milliseconds / 20]
    }

    fn quiet(milliseconds: usize) -> Vec<Vec<f32>> {
        vec![vec![0.0; CHUNK_SAMPLES]; milliseconds / 20]
    }

    /// Plays a script of sound, one chunk per tick, then keeps delivering silence like a muted
    /// but working microphone (or nothing at all, to imitate a stalled one).
    struct ScriptedSource {
        chunks: VecDeque<Vec<f32>>,
        silence_after_script: bool,
        fail_after_ticks: Option<(usize, fn() -> MicrophoneError)>,
        ticks: usize,
        was_closed: Arc<AtomicBool>,
    }

    impl Drop for ScriptedSource {
        fn drop(&mut self) {
            self.was_closed.store(true, Ordering::SeqCst);
        }
    }

    impl AudioSource for ScriptedSource {
        fn input_sample_rate(&self) -> u32 {
            16_000
        }
        fn input_channels(&self) -> u16 {
            1
        }
        fn take_available_samples(&mut self) -> Vec<f32> {
            self.ticks += 1;
            match self.chunks.pop_front() {
                Some(chunk) => chunk,
                None if self.silence_after_script => vec![0.0; CHUNK_SAMPLES],
                None => Vec::new(),
            }
        }
        fn failure(&self) -> Option<MicrophoneError> {
            self.fail_after_ticks
                .filter(|(after, _)| self.ticks >= *after)
                .map(|(_, make_error)| make_error())
        }
    }

    /// Answers each phrase with the next text in its list, and remembers how it was asked.
    struct SequenceEngine {
        texts: Mutex<VecDeque<String>>,
        calls: AtomicUsize,
        sample_counts: Mutex<Vec<usize>>,
        warm_ups: AtomicUsize,
        whole_clip: bool,
    }

    impl SequenceEngine {
        fn new(texts: &[&str], whole_clip: bool) -> Arc<Self> {
            Arc::new(Self {
                texts: Mutex::new(texts.iter().map(|text| (*text).to_string()).collect()),
                calls: AtomicUsize::new(0),
                sample_counts: Mutex::new(Vec::new()),
                warm_ups: AtomicUsize::new(0),
                whole_clip,
            })
        }
        fn calls(&self) -> usize {
            self.calls.load(Ordering::SeqCst)
        }
    }

    #[async_trait::async_trait]
    impl SpeechToText for SequenceEngine {
        async fn transcribe_utterance(
            &self,
            utterance: &Utterance,
            _cancel: &CancellationToken,
        ) -> Result<Transcript, SpeechError> {
            self.calls.fetch_add(1, Ordering::SeqCst);
            self.sample_counts
                .lock()
                .unwrap()
                .push(utterance.samples.len());
            // Tests run on one thread, so phrases reach the engine in the order they were spoken.
            match self.texts.lock().unwrap().pop_front() {
                Some(text) => Ok(Transcript { text }),
                None => Err(SpeechError::NoSpeechFound),
            }
        }
        fn prefers_whole_clip(&self) -> bool {
            self.whole_clip
        }
        async fn warm_up(&self) {
            self.warm_ups.fetch_add(1, Ordering::SeqCst);
        }
    }

    struct Harness {
        controller: VoiceController,
        engine: Arc<SequenceEngine>,
        outcomes: mpsc::UnboundedReceiver<VoiceOutcome>,
        levels: Arc<Mutex<Vec<f32>>>,
        sources_opened: Arc<AtomicUsize>,
        microphone_closed: Arc<AtomicBool>,
    }

    struct ScriptOptions {
        chunks: Vec<Vec<f32>>,
        silence_after_script: bool,
        fail_after_ticks: Option<(usize, fn() -> MicrophoneError)>,
    }

    impl ScriptOptions {
        fn playing(chunks: Vec<Vec<f32>>) -> Self {
            Self {
                chunks,
                silence_after_script: true,
                fail_after_ticks: None,
            }
        }
    }

    fn harness(script: ScriptOptions, engine: Arc<SequenceEngine>) -> Harness {
        let (outcome_sender, outcomes) = mpsc::unbounded_channel();
        let levels = Arc::new(Mutex::new(Vec::new()));
        let sources_opened = Arc::new(AtomicUsize::new(0));
        let microphone_closed = Arc::new(AtomicBool::new(false));

        let engine_for_resources = Arc::clone(&engine);
        let opened = Arc::clone(&sources_opened);
        let closed = Arc::clone(&microphone_closed);
        let script = Mutex::new(Some(script));
        let levels_for_sink = Arc::clone(&levels);
        let dependencies = SessionDependencies {
            resources: Arc::new(move |_| {
                Ok(SessionResources {
                    engine: engine_for_resources.clone(),
                    wake_word: "BlueDive".to_string(),
                    input_device_name: None,
                })
            }),
            open_source: Arc::new(move |_| {
                opened.fetch_add(1, Ordering::SeqCst);
                let script = script.lock().unwrap().take().expect("opened only once");
                Ok(Box::new(ScriptedSource {
                    chunks: script.chunks.into(),
                    silence_after_script: script.silence_after_script,
                    fail_after_ticks: script.fail_after_ticks,
                    ticks: 0,
                    was_closed: Arc::clone(&closed),
                }))
            }),
            new_detector: Arc::new(|| Box::new(LoudnessDetector)),
            outcomes: Arc::new(move |outcome| {
                let _ = outcome_sender.send(outcome);
            }),
            levels: Arc::new(move |level| levels_for_sink.lock().unwrap().push(level)),
        };
        Harness {
            controller: VoiceController::new(dependencies, tokio::runtime::Handle::current()),
            engine,
            outcomes,
            levels,
            sources_opened,
            microphone_closed,
        }
    }

    impl Harness {
        async fn next_outcome(&mut self) -> VoiceOutcome {
            tokio::time::timeout(Duration::from_secs(120), self.outcomes.recv())
                .await
                .expect("an outcome should arrive")
                .expect("the sink is still open")
        }
    }

    fn two_phrases() -> Vec<Vec<f32>> {
        [tone(500), quiet(700), tone(500)].concat()
    }

    fn is_goal(outcome: &VoiceOutcome, expected: &str) -> bool {
        matches!(outcome, VoiceOutcome::Goal(goal) if goal == expected)
    }

    #[tokio::test(start_paused = true)]
    async fn a_second_press_while_recording_is_ignored() {
        let h = harness(
            ScriptOptions::playing(tone(500)),
            SequenceEngine::new(&["x"], false),
        );
        h.controller.begin_hold_to_talk();
        h.controller.begin_hold_to_talk();
        tokio::time::sleep(Duration::from_millis(100)).await;
        assert_eq!(h.sources_opened.load(Ordering::SeqCst), 1);
    }

    #[tokio::test(start_paused = true)]
    async fn the_engine_is_warmed_up_the_moment_listening_starts() {
        let h = harness(
            ScriptOptions::playing(tone(500)),
            SequenceEngine::new(&["x"], false),
        );
        h.controller.begin_hold_to_talk();
        tokio::time::sleep(Duration::from_millis(10)).await;
        assert_eq!(h.engine.warm_ups.load(Ordering::SeqCst), 1);
        assert_eq!(h.engine.calls(), 0, "warming up transcribes nothing");
        h.controller.stop_everything();
    }

    #[tokio::test(start_paused = true)]
    async fn earlier_phrases_are_transcribed_before_the_key_is_released() {
        let h = harness(
            ScriptOptions::playing(two_phrases()),
            SequenceEngine::new(&["open", "notepad"], false),
        );
        h.controller.begin_hold_to_talk();
        tokio::time::sleep(Duration::from_millis(1800)).await;
        assert_eq!(
            h.engine.calls(),
            1,
            "the first phrase is already being transcribed"
        );
        h.controller.finish_hold_to_talk();
        tokio::time::sleep(Duration::from_millis(100)).await;
        assert_eq!(h.engine.calls(), 2);
    }

    #[tokio::test(start_paused = true)]
    async fn the_final_goal_joins_the_phrases_in_order() {
        let mut h = harness(
            ScriptOptions::playing(two_phrases()),
            SequenceEngine::new(&["open", "notepad"], false),
        );
        h.controller.begin_hold_to_talk();
        tokio::time::sleep(Duration::from_millis(1800)).await;
        h.controller.finish_hold_to_talk();
        let outcome = h.next_outcome().await;
        assert!(is_goal(&outcome, "open notepad"));
        tokio::time::sleep(Duration::from_millis(50)).await;
        assert!(!h.controller.is_active());
    }

    #[tokio::test(start_paused = true)]
    async fn a_whole_clip_engine_gets_one_request_at_release() {
        let mut h = harness(
            ScriptOptions::playing(two_phrases()),
            SequenceEngine::new(&["open notepad"], true),
        );
        h.controller.begin_hold_to_talk();
        tokio::time::sleep(Duration::from_millis(1800)).await;
        assert_eq!(h.engine.calls(), 0, "nothing is sent while the key is held");
        h.controller.finish_hold_to_talk();
        let outcome = h.next_outcome().await;
        assert!(is_goal(&outcome, "open notepad"));
        assert_eq!(h.engine.calls(), 1);
        let sent = h.engine.sample_counts.lock().unwrap()[0];
        let both_phrases = (500 + 700 + 500) / 20 * CHUNK_SAMPLES;
        assert!(
            sent >= both_phrases - CHUNK_SAMPLES,
            "the whole recording is sent"
        );
    }

    #[tokio::test(start_paused = true)]
    async fn releasing_without_speaking_reports_nothing_useful_and_sends_nothing() {
        let mut h = harness(
            ScriptOptions::playing(quiet(1000)),
            SequenceEngine::new(&["unused"], true),
        );
        h.controller.begin_hold_to_talk();
        tokio::time::sleep(Duration::from_millis(500)).await;
        h.controller.finish_hold_to_talk();
        assert_eq!(h.next_outcome().await, VoiceOutcome::NothingUseful);
        assert_eq!(h.engine.calls(), 0, "silence is never sent to an engine");
    }

    #[tokio::test(start_paused = true)]
    async fn hold_to_talk_finishes_by_itself_at_thirty_seconds() {
        let mut h = harness(
            ScriptOptions::playing(tone(500)),
            SequenceEngine::new(&["open notepad"], false),
        );
        h.controller.begin_hold_to_talk();
        let outcome = h.next_outcome().await;
        assert!(is_goal(&outcome, "open notepad"));
    }

    #[tokio::test(start_paused = true)]
    async fn hands_free_turns_off_after_sixty_seconds_of_silence() {
        let mut h = harness(
            ScriptOptions::playing(Vec::new()),
            SequenceEngine::new(&[], false),
        );
        h.controller.start_hands_free();
        tokio::time::sleep(Duration::from_secs(59)).await;
        assert!(h.controller.is_active());
        assert_eq!(h.next_outcome().await, VoiceOutcome::HandsFreeEnded);
        assert!(h.microphone_closed.load(Ordering::SeqCst));
    }

    #[tokio::test(start_paused = true)]
    async fn stopping_from_outside_tells_the_dock_listening_is_over() {
        let mut h = harness(
            ScriptOptions::playing(Vec::new()),
            SequenceEngine::new(&[], false),
        );
        h.controller.begin_hold_to_talk();
        tokio::time::sleep(Duration::from_secs(1)).await;
        assert!(h.controller.stop_everything());
        assert_eq!(h.next_outcome().await, VoiceOutcome::HandsFreeEnded);
    }

    #[tokio::test(start_paused = true)]
    async fn hands_free_drops_speech_without_the_wake_word() {
        let mut h = harness(
            ScriptOptions::playing([tone(500), quiet(700)].concat()),
            SequenceEngine::new(&["open notepad please"], false),
        );
        h.controller.start_hands_free();
        tokio::time::sleep(Duration::from_secs(5)).await;
        assert_eq!(h.engine.calls(), 1, "it was transcribed, then dropped");
        assert!(h.outcomes.try_recv().is_err(), "nothing is reported");
        h.controller.stop_everything();
    }

    #[tokio::test(start_paused = true)]
    async fn hands_free_forwards_a_request_that_starts_with_the_wake_word() {
        let mut h = harness(
            ScriptOptions::playing([tone(500), quiet(700)].concat()),
            SequenceEngine::new(&["Blue dive, open notepad"], false),
        );
        h.controller.start_hands_free();
        let outcome = h.next_outcome().await;
        assert!(is_goal(&outcome, "open notepad"));
        h.controller.stop_everything();
    }

    #[tokio::test(start_paused = true)]
    async fn hands_free_forwards_a_stop_phrase() {
        let mut h = harness(
            ScriptOptions::playing([tone(500), quiet(700)].concat()),
            SequenceEngine::new(&["stop"], false),
        );
        h.controller.start_hands_free();
        assert_eq!(h.next_outcome().await, VoiceOutcome::StopRequested);
        h.controller.stop_everything();
    }

    #[tokio::test(start_paused = true)]
    async fn stop_everything_closes_the_microphone_and_reports_it_was_active() {
        let h = harness(
            ScriptOptions::playing(Vec::new()),
            SequenceEngine::new(&[], false),
        );
        h.controller.start_hands_free();
        tokio::time::sleep(Duration::from_millis(200)).await;
        assert!(h.controller.stop_everything());
        tokio::time::sleep(Duration::from_millis(100)).await;
        assert!(h.microphone_closed.load(Ordering::SeqCst));
        assert!(!h.controller.stop_everything(), "nothing was left to stop");
    }

    #[tokio::test(start_paused = true)]
    async fn a_lost_microphone_ends_the_session_with_its_message() {
        let mut h = harness(
            ScriptOptions {
                chunks: Vec::new(),
                silence_after_script: true,
                fail_after_ticks: Some((5, || MicrophoneError::DeviceLost)),
            },
            SequenceEngine::new(&[], false),
        );
        h.controller.begin_hold_to_talk();
        assert_eq!(
            h.next_outcome().await,
            VoiceOutcome::Problem(MicrophoneError::DeviceLost.to_string())
        );
    }

    #[tokio::test(start_paused = true)]
    async fn a_silent_stall_ends_the_session_with_the_no_sound_message() {
        let mut h = harness(
            ScriptOptions {
                chunks: Vec::new(),
                silence_after_script: false,
                fail_after_ticks: None,
            },
            SequenceEngine::new(&[], false),
        );
        h.controller.begin_hold_to_talk();
        assert_eq!(
            h.next_outcome().await,
            VoiceOutcome::Problem(MicrophoneError::NoSoundArriving.to_string())
        );
    }

    #[tokio::test(start_paused = true)]
    async fn the_level_callback_is_throttled() {
        let h = harness(
            ScriptOptions::playing(tone(1000)),
            SequenceEngine::new(&[], false),
        );
        h.controller.begin_hold_to_talk();
        tokio::time::sleep(Duration::from_millis(1010)).await;
        let sent = h.levels.lock().unwrap().len();
        assert!((1..=15).contains(&sent), "sent {sent} levels in one second");
        h.controller.stop_everything();
    }

    #[tokio::test(start_paused = true)]
    async fn a_microphone_that_cannot_open_is_reported_as_a_problem() {
        let (outcome_sender, mut outcomes) = mpsc::unbounded_channel();
        let engine: Arc<dyn SpeechToText> = SequenceEngine::new(&[], false);
        let dependencies = SessionDependencies {
            resources: Arc::new(move |_| {
                Ok(SessionResources {
                    engine: Arc::clone(&engine),
                    wake_word: "BlueDive".into(),
                    input_device_name: None,
                })
            }),
            open_source: Arc::new(|_| Err(MicrophoneError::NoInputDevice)),
            new_detector: Arc::new(|| Box::new(LoudnessDetector)),
            outcomes: Arc::new(move |outcome| {
                let _ = outcome_sender.send(outcome);
            }),
            levels: Arc::new(|_| {}),
        };
        let controller = VoiceController::new(dependencies, tokio::runtime::Handle::current());
        controller.begin_hold_to_talk();
        let outcome = outcomes.recv().await.unwrap();
        assert_eq!(
            outcome,
            VoiceOutcome::Problem(MicrophoneError::NoInputDevice.to_string())
        );
        tokio::time::sleep(Duration::from_millis(50)).await;
        assert!(
            !controller.is_active(),
            "a failed start must not block the next press"
        );
    }

    #[tokio::test(start_paused = true)]
    async fn no_transcript_text_appears_in_the_debug_output_of_the_controller() {
        let mut h = harness(
            ScriptOptions::playing(two_phrases()),
            SequenceEngine::new(&["my secret passphrase", "second secret"], false),
        );
        h.controller.begin_hold_to_talk();
        tokio::time::sleep(Duration::from_millis(1800)).await;
        h.controller.finish_hold_to_talk();
        let outcome = h.next_outcome().await;
        let shown = format!("{:?} {outcome:?}", h.controller);
        assert!(!shown.contains("secret"));
        assert!(shown.contains("VoiceController"));
    }
}
