//! Test doubles shared by the unit tests. Only compiled for tests.
//!
//! Each fake stands in for something slow, risky or external (the screen, the keyboard, the
//! model, the user, Windows itself) so the agent loop can be tested quickly and safely.

use crate::agent::preview::{ActionPreview, PreviewAction};
use crate::agent::{Confirmer, Stepper};
use crate::capture::{Capture, CaptureError, Frame, Thumbnail};
use crate::commands::Command;
use crate::geometry::ScreenMetrics;
use crate::input::{Input, InputError};
use crate::models::{
    ModelError, PlanStep, Planner, ProgressJudge, ProgressRequest, ProgressVerdict, TurnRequest,
};
use crate::quick::launcher::LaunchError;
use crate::quick::{AppLauncher, KnownApp};
use crate::safety::ForegroundWindow;
use crate::voice::{SpeechError, SpeechToText, Transcript, Utterance};
use async_trait::async_trait;
use std::collections::VecDeque;
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use tokio::sync::mpsc;
use tokio_util::sync::CancellationToken;

/// A planner that replays scripted turns, then either repeats a command list or says "done".
pub struct ScriptedPlanner {
    turns: Mutex<VecDeque<PlanStep>>,
    repeat: Option<Vec<Command>>,
    calls: AtomicUsize,
    notes_seen: Mutex<Vec<Vec<String>>>,
}

impl ScriptedPlanner {
    /// Plays `turns` once, then answers `done`.
    pub fn once(turns: Vec<PlanStep>) -> Self {
        Self {
            turns: Mutex::new(turns.into()),
            repeat: None,
            calls: AtomicUsize::new(0),
            notes_seen: Mutex::default(),
        }
    }

    /// Answers the same commands forever.
    pub fn repeating(commands: Vec<Command>) -> Self {
        Self {
            turns: Mutex::new(VecDeque::new()),
            repeat: Some(commands),
            calls: AtomicUsize::new(0),
            notes_seen: Mutex::default(),
        }
    }

    /// How many times the planner was asked.
    pub fn calls(&self) -> usize {
        self.calls.load(Ordering::SeqCst)
    }

    /// The notes the agent passed along with each request, in order.
    pub fn notes_per_call(&self) -> Vec<Vec<String>> {
        self.notes_seen.lock().unwrap().clone()
    }
}

#[async_trait]
impl Planner for ScriptedPlanner {
    async fn next_turn(
        &self,
        request: &TurnRequest<'_>,
        out: mpsc::Sender<PlanStep>,
        _: &CancellationToken,
    ) -> Result<(), ModelError> {
        self.calls.fetch_add(1, Ordering::SeqCst);
        self.notes_seen.lock().unwrap().push(request.notes.to_vec());
        let scripted = self.turns.lock().unwrap().pop_front();
        let step = scripted.unwrap_or_else(|| PlanStep {
            commands: self.repeat.clone().unwrap_or_else(|| {
                vec![Command::Done {
                    summary: "script finished".into(),
                }]
            }),
            confirm_reason: None,
            blocked_reason: None,
        });
        out.send(step).await.map_err(|_| ModelError::Cancelled)
    }
}

/// A planner whose every call fails.
pub struct FailingPlanner;

#[async_trait]
impl Planner for FailingPlanner {
    async fn next_turn(
        &self,
        _: &TurnRequest<'_>,
        _: mpsc::Sender<PlanStep>,
        _: &CancellationToken,
    ) -> Result<(), ModelError> {
        Err(ModelError::Status {
            status: 500,
            body: "boom".into(),
        })
    }
}

/// A planner that never answers.
pub struct HangingPlanner;

#[async_trait]
impl Planner for HangingPlanner {
    async fn next_turn(
        &self,
        _: &TurnRequest<'_>,
        _: mpsc::Sender<PlanStep>,
        _: &CancellationToken,
    ) -> Result<(), ModelError> {
        std::future::pending().await
    }
}

/// A planner that sends one step and then keeps "writing" forever, like a model that has
/// decided on its first action but has not finished its reply.
pub struct SlowFinishPlanner(pub PlanStep);

#[async_trait]
impl Planner for SlowFinishPlanner {
    async fn next_turn(
        &self,
        _: &TurnRequest<'_>,
        out: mpsc::Sender<PlanStep>,
        _: &CancellationToken,
    ) -> Result<(), ModelError> {
        out.send(self.0.clone())
            .await
            .map_err(|_| ModelError::Cancelled)?;
        std::future::pending().await
    }
}

/// How a progress judge behaves.
enum JudgeBehaviour {
    Answer(ProgressVerdict),
    NeverAnswer,
}

/// A progress judge with a fixed answer, or none at all.
pub struct FakeJudge {
    behaviour: JudgeBehaviour,
}

impl FakeJudge {
    /// Always answers "not done yet", with full confidence.
    pub fn not_done() -> Self {
        Self::saying(false, 1.0, "not yet")
    }

    /// Always gives this answer.
    pub fn saying(goal_reached: bool, confidence: f32, reason: &str) -> Self {
        Self {
            behaviour: JudgeBehaviour::Answer(ProgressVerdict {
                goal_reached,
                confidence,
                reason: reason.into(),
            }),
        }
    }

    /// Never answers, like a model that is too slow.
    pub fn never_answers() -> Self {
        Self {
            behaviour: JudgeBehaviour::NeverAnswer,
        }
    }
}

#[async_trait]
impl ProgressJudge for FakeJudge {
    async fn judge(
        &self,
        _: &ProgressRequest<'_>,
        _: &CancellationToken,
    ) -> Result<ProgressVerdict, ModelError> {
        match &self.behaviour {
            JudgeBehaviour::Answer(verdict) => Ok(verdict.clone()),
            JudgeBehaviour::NeverAnswer => std::future::pending().await,
        }
    }
}

/// A screen with scripted behaviour.
///
/// Full screenshots ([`Capture::grab`]) either change on every grab or never change. Quick
/// looks ([`Capture::glance`]) normally show the screen as of the last grab, so a plan never
/// looks stale by accident; the builder methods change that.
pub struct FakeCapture {
    changing: bool,
    counter: AtomicU64,
    /// How the screen looked at the last grab.
    last: Mutex<Thumbnail>,
    /// Glances to return before falling back to the normal behaviour. The final entry repeats.
    scripted_glances: Mutex<VecDeque<Thumbnail>>,
    /// When set, glances show a small change from the last grab, as if the screen reacted.
    reacting: bool,
    failing: bool,
}

impl FakeCapture {
    fn new(changing: bool) -> Self {
        Self {
            changing,
            counter: AtomicU64::new(0),
            last: Mutex::new(Thumbnail::uniform(0)),
            scripted_glances: Mutex::default(),
            reacting: false,
            failing: false,
        }
    }

    /// A screen that looks different on every grab.
    pub fn changing() -> Self {
        Self::new(true)
    }

    /// A screen that never changes.
    pub fn frozen() -> Self {
        Self::new(false)
    }

    /// A screen whose every operation fails.
    pub fn failing() -> Self {
        Self {
            failing: true,
            ..Self::new(false)
        }
    }

    /// Glances return `glances` in order (the last one repeats) instead of the last grab.
    #[must_use]
    pub fn with_glances(self, glances: Vec<Thumbnail>) -> Self {
        *self.scripted_glances.lock().unwrap() = glances.into();
        self
    }

    /// Glances show a small change from the last grab, as if the screen reacted to an action.
    /// The change is small enough that a plan is not mistaken for stale.
    #[must_use]
    pub fn reacting(mut self) -> Self {
        self.reacting = true;
        self
    }
}

#[async_trait]
impl Capture for FakeCapture {
    async fn grab(&self) -> Result<Frame, CaptureError> {
        if self.failing {
            return Err(CaptureError::Backend("the screen is unavailable".into()));
        }
        let n = self.counter.fetch_add(1, Ordering::SeqCst);
        // Levels 40 apart are always visibly different; a frozen screen stays at level 0.
        let level = if self.changing {
            ((n * 40) % 250) as u8
        } else {
            0
        };
        let thumbnail = Thumbnail::uniform(level);
        *self.last.lock().unwrap() = thumbnail.clone();
        let jpeg: Arc<[u8]> = Arc::from(Vec::<u8>::new());
        Ok(Frame {
            jpeg,
            metrics: ScreenMetrics {
                origin_x: 0,
                origin_y: 0,
                width: 1920,
                height: 1080,
            },
            thumbnail,
        })
    }

    async fn glance(&self) -> Result<Thumbnail, CaptureError> {
        if self.failing {
            return Err(CaptureError::Backend("the screen is unavailable".into()));
        }
        {
            let mut scripted = self.scripted_glances.lock().unwrap();
            if scripted.len() > 1 {
                return Ok(scripted.pop_front().expect("length checked above"));
            }
            if let Some(last) = scripted.front() {
                return Ok(last.clone());
            }
        }
        let last = self.last.lock().unwrap().clone();
        Ok(if self.reacting {
            last.with_changed_cells(10)
        } else {
            last
        })
    }
}

/// Records what it was asked to do instead of touching the computer.
#[derive(Default)]
pub struct FakeInput {
    performed: Mutex<Vec<String>>,
    releases: AtomicUsize,
    failing: bool,
}

impl FakeInput {
    /// An input driver whose every action fails, like input blocked by an administrator window.
    pub fn failing() -> Self {
        Self {
            failing: true,
            ..Self::default()
        }
    }

    pub fn performed(&self) -> Vec<String> {
        self.performed.lock().unwrap().clone()
    }

    pub fn releases(&self) -> usize {
        self.releases.load(Ordering::SeqCst)
    }
}

#[async_trait]
impl Input for FakeInput {
    async fn perform(&self, command: &Command, _: &ScreenMetrics) -> Result<(), InputError> {
        if self.failing {
            return Err(InputError::Os("input is blocked".into()));
        }
        self.performed.lock().unwrap().push(command.to_string());
        Ok(())
    }

    fn release_all(&self) {
        self.releases.fetch_add(1, Ordering::SeqCst);
    }
}

/// A user who always gives the same answer.
pub struct FakeConfirmer {
    pub answer: bool,
}

#[async_trait]
impl Confirmer for FakeConfirmer {
    async fn confirm(&self, _: &str, _: &str, _: &CancellationToken) -> bool {
        self.answer
    }
}

/// A user who answers every "Next?" the same way, and counts how often they were asked.
pub struct FakeStepper {
    pub answer: bool,
    asked: AtomicUsize,
}

impl FakeStepper {
    pub fn answering(answer: bool) -> Self {
        Self {
            answer,
            asked: AtomicUsize::new(0),
        }
    }

    pub fn times_asked(&self) -> usize {
        self.asked.load(Ordering::SeqCst)
    }
}

#[async_trait]
impl Stepper for FakeStepper {
    async fn wait_for_next(&self, _: &str, _: &CancellationToken) -> bool {
        self.asked.fetch_add(1, Ordering::SeqCst);
        self.answer
    }
}

/// A foreground window with a fixed title.
#[derive(Default)]
pub struct FakeWindow {
    title: Option<String>,
}

impl FakeWindow {
    pub fn titled(title: &str) -> Self {
        Self {
            title: Some(title.to_string()),
        }
    }
}

impl ForegroundWindow for FakeWindow {
    fn title(&self) -> Option<String> {
        self.title.clone()
    }
}

/// A preview that remembers what it was shown, and whether the run finished.
#[derive(Default)]
pub struct RecordingPreview {
    shown: Mutex<Vec<PreviewAction>>,
    finished: AtomicUsize,
}

impl RecordingPreview {
    pub fn shown(&self) -> Vec<PreviewAction> {
        self.shown.lock().unwrap().clone()
    }

    pub fn finish_count(&self) -> usize {
        self.finished.load(Ordering::SeqCst)
    }
}

impl ActionPreview for RecordingPreview {
    fn show(&self, action: &PreviewAction) {
        self.shown.lock().unwrap().push(action.clone());
    }

    fn finish(&self) {
        self.finished.fetch_add(1, Ordering::SeqCst);
    }
}

/// A launcher that records which programs it was asked to open.
#[derive(Default)]
pub struct FakeLauncher {
    launched: Mutex<Vec<KnownApp>>,
    failing: bool,
}

impl FakeLauncher {
    /// A launcher that cannot start anything.
    pub fn failing() -> Self {
        Self {
            failing: true,
            ..Self::default()
        }
    }

    pub fn launched(&self) -> Vec<KnownApp> {
        self.launched.lock().unwrap().clone()
    }
}

#[async_trait]
impl AppLauncher for FakeLauncher {
    async fn launch(&self, app: KnownApp) -> Result<(), LaunchError> {
        if self.failing {
            return Err(LaunchError::new(app, "it is not installed"));
        }
        self.launched.lock().unwrap().push(app);
        Ok(())
    }
}

/// A speech engine that answers with fixed text, or fails, without any model or microphone.
pub struct FakeSpeechEngine {
    reply: Result<String, fn() -> SpeechError>,
    prefers_whole_clip: bool,
    calls: AtomicUsize,
}

impl FakeSpeechEngine {
    /// Every phrase is "heard" as `text`.
    pub fn replying(text: &str) -> Self {
        Self {
            reply: Ok(text.to_string()),
            prefers_whole_clip: false,
            calls: AtomicUsize::new(0),
        }
    }

    /// Every phrase fails with the error `make_error` builds.
    pub fn failing(make_error: fn() -> SpeechError) -> Self {
        Self {
            reply: Err(make_error),
            prefers_whole_clip: false,
            calls: AtomicUsize::new(0),
        }
    }

    /// Makes the engine ask for one whole clip at the end, like the cloud engine does.
    pub fn wanting_the_whole_clip(mut self) -> Self {
        self.prefers_whole_clip = true;
        self
    }

    /// How many phrases it was asked to transcribe.
    pub fn calls(&self) -> usize {
        self.calls.load(Ordering::SeqCst)
    }
}

#[async_trait]
impl SpeechToText for FakeSpeechEngine {
    async fn transcribe_utterance(
        &self,
        _utterance: &Utterance,
        cancel: &CancellationToken,
    ) -> Result<Transcript, SpeechError> {
        self.calls.fetch_add(1, Ordering::SeqCst);
        if cancel.is_cancelled() {
            return Err(SpeechError::Cancelled);
        }
        match &self.reply {
            Ok(text) => Ok(Transcript { text: text.clone() }),
            Err(make_error) => Err(make_error()),
        }
    }

    fn prefers_whole_clip(&self) -> bool {
        self.prefers_whole_clip
    }
}
