//! Test doubles shared by the unit tests. Only compiled for tests.
//!
//! Each fake stands in for something slow, risky or external (the screen, the keyboard, the
//! model, the user) so the agent loop can be tested quickly and safely.

use crate::agent::Confirmer;
use crate::capture::{Capture, CaptureError, Frame};
use crate::commands::Command;
use crate::geometry::ScreenMetrics;
use crate::input::{Input, InputError};
use crate::models::{ModelError, PlanStep, Planner, TurnRequest};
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
}

impl ScriptedPlanner {
    /// Plays `turns` once, then answers `done`.
    pub fn once(turns: Vec<PlanStep>) -> Self {
        Self {
            turns: Mutex::new(turns.into()),
            repeat: None,
            calls: AtomicUsize::new(0),
        }
    }

    /// Answers the same commands forever.
    pub fn repeating(commands: Vec<Command>) -> Self {
        Self {
            turns: Mutex::new(VecDeque::new()),
            repeat: Some(commands),
            calls: AtomicUsize::new(0),
        }
    }

    /// How many times the planner was asked.
    pub fn calls(&self) -> usize {
        self.calls.load(Ordering::SeqCst)
    }
}

#[async_trait]
impl Planner for ScriptedPlanner {
    async fn next_turn(
        &self,
        _: &TurnRequest<'_>,
        out: mpsc::Sender<PlanStep>,
        _: &CancellationToken,
    ) -> Result<(), ModelError> {
        self.calls.fetch_add(1, Ordering::SeqCst);
        let scripted = self.turns.lock().unwrap().pop_front();
        let step = scripted.unwrap_or_else(|| PlanStep {
            commands: self.repeat.clone().unwrap_or_else(|| {
                vec![Command::Done {
                    summary: "script finished".into(),
                }]
            }),
            confirm_reason: None,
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

/// A screen that either changes on every grab or never changes.
pub struct FakeCapture {
    changing: bool,
    counter: AtomicU64,
}

impl FakeCapture {
    pub fn changing() -> Self {
        Self {
            changing: true,
            counter: AtomicU64::new(0),
        }
    }

    pub fn frozen() -> Self {
        Self {
            changing: false,
            counter: AtomicU64::new(0),
        }
    }
}

#[async_trait]
impl Capture for FakeCapture {
    async fn grab(&self) -> Result<Frame, CaptureError> {
        let n = self.counter.fetch_add(1, Ordering::SeqCst);
        let jpeg: Arc<[u8]> = Arc::from(Vec::<u8>::new());
        Ok(Frame {
            jpeg,
            metrics: ScreenMetrics {
                origin_x: 0,
                origin_y: 0,
                width: 1920,
                height: 1080,
            },
            thumb_hash: if self.changing { n } else { 7 },
        })
    }
}

/// Records what it was asked to do instead of touching the computer.
#[derive(Default)]
pub struct FakeInput {
    performed: Mutex<Vec<String>>,
    releases: AtomicUsize,
}

impl FakeInput {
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
