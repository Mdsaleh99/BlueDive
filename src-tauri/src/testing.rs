//! Test doubles shared by the unit tests. Only compiled for tests.
//!
//! Each fake stands in for something slow, risky or external (the screen, the keyboard, the
//! model, the user) so the agent loop can be tested quickly and safely.

use crate::agent::Confirmer;
use crate::capture::{Capture, CaptureError, Frame};
use crate::commands::Command;
use crate::geometry::ScreenMetrics;
use crate::input::{Input, InputError};
use crate::models::{ModelError, Planner, TurnRequest, TurnResponse};
use async_trait::async_trait;
use std::collections::VecDeque;
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use tokio_util::sync::CancellationToken;

/// A planner that replays scripted turns, then either repeats a command list or says "done".
pub struct ScriptedPlanner {
    turns: Mutex<VecDeque<TurnResponse>>,
    repeat: Option<Vec<Command>>,
    calls: AtomicUsize,
}

impl ScriptedPlanner {
    /// Plays `turns` once, then answers `done`.
    pub fn once(turns: Vec<TurnResponse>) -> Self {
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
        _: &CancellationToken,
    ) -> Result<TurnResponse, ModelError> {
        self.calls.fetch_add(1, Ordering::SeqCst);
        if let Some(turn) = self.turns.lock().unwrap().pop_front() {
            return Ok(turn);
        }
        let commands = self.repeat.clone().unwrap_or_else(|| {
            vec![Command::Done {
                summary: "script finished".into(),
            }]
        });
        Ok(TurnResponse {
            commands,
            confirm_reason: None,
        })
    }
}

/// A planner whose every call fails.
pub struct FailingPlanner;

#[async_trait]
impl Planner for FailingPlanner {
    async fn next_turn(
        &self,
        _: &TurnRequest<'_>,
        _: &CancellationToken,
    ) -> Result<TurnResponse, ModelError> {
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
        _: &CancellationToken,
    ) -> Result<TurnResponse, ModelError> {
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
        let png: Arc<[u8]> = Arc::from(Vec::<u8>::new());
        Ok(Frame {
            png,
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
