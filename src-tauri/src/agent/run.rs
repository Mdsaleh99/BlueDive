//! The turn loop. See the parent module for the big picture.

use super::limits::{
    CONFIRM_TIMEOUT, FINAL_EVENT_TIMEOUT, MAX_COMMANDS_PER_TURN, MAX_STEPS, MODEL_TIMEOUT,
    PLAN_CHANNEL_CAPACITY, SETTLE_WAIT,
};
use super::stuck::StuckDetector;
use crate::capture::{Capture, Frame};
use crate::commands::Command;
use crate::input::Input;
use crate::models::{ModelError, PlanStep, Planner, TurnRequest};
use crate::safety::{self, Ctx, Mode, Verdict};
use async_trait::async_trait;
use serde::Serialize;
use std::sync::Arc;
use std::time::Duration;
use tokio::sync::mpsc;
use tokio::time::Instant;
use tokio_util::sync::CancellationToken;

/// Why a run ended. Sent to the interface as the final event.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "kind", content = "detail", rename_all = "camelCase")]
pub enum StopReason {
    /// The model said the task is finished.
    Done(String),
    /// Dry-run or guide mode: one planning turn was shown and nothing was performed.
    DryRunComplete,
    /// The user stopped the run (stop button or Esc twice).
    Stopped,
    /// The user said no to a confirmation, or did not answer in time.
    Declined,
    /// The step limit was reached.
    MaxSteps,
    /// The same action kept failing to change the screen.
    Stuck,
    ModelError(String),
    CaptureError(String),
    InputError(String),
}

/// Progress messages for the user interface. Commands are sent as their text form.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(
    tag = "type",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
pub enum Event {
    Step {
        n: u32,
    },
    Planned {
        commands: Vec<String>,
    },
    /// Performed for real.
    Executed {
        command: String,
    },
    /// Dry-run or guide mode: this is what would have happened.
    Simulated {
        command: String,
    },
    /// Dry-run or guide mode: this is what would have needed approval.
    WouldAsk {
        command: String,
        reason: String,
    },
    /// Waiting for the user's yes or no.
    NeedsConfirm {
        command: String,
        reason: String,
    },
    /// Refused by the safety gate.
    Denied {
        command: String,
        reason: String,
    },
    Say {
        text: String,
    },
    /// Where the time of one turn went, in milliseconds.
    Timing {
        step: u32,
        /// Capturing and encoding the screenshot.
        see_ms: u64,
        /// From sending the request until the first action arrived (upload plus thinking).
        first_action_ms: Option<u64>,
        /// Until the model had finished its whole answer.
        plan_ms: u64,
        /// Time spent performing actions.
        act_ms: u64,
    },
    Finished {
        reason: StopReason,
    },
}

/// Asks the user for a yes or no. The real implementation shows a dialog.
#[async_trait]
pub trait Confirmer: Send + Sync {
    /// Returns true only if the user explicitly approves. Must return promptly (with `false`)
    /// when `cancel` fires.
    async fn confirm(&self, command: &str, reason: &str, cancel: &CancellationToken) -> bool;
}

/// Runs goals. Cheap to share: all parts are behind `Arc`.
pub struct Agent {
    planner: Arc<dyn Planner>,
    capture: Arc<dyn Capture>,
    input: Arc<dyn Input>,
    confirmer: Arc<dyn Confirmer>,
    /// How long to wait after acting before looking at the screen again.
    settle_wait: Duration,
}

/// What happened during one turn.
#[derive(Debug, Default)]
struct TurnSummary {
    /// Every command that was planned, in order (used to detect a stuck run).
    lines: Vec<String>,
    /// True if something that changes the screen was performed.
    acted: bool,
    /// True once the "too many actions" note was shown, so it is shown only once.
    truncated: bool,
    /// Time until the first step arrived.
    first_step: Option<Duration>,
    /// Time until the model finished its answer.
    planning: Duration,
    /// Time spent performing actions.
    acting: Duration,
}

/// Whole milliseconds, saturating instead of wrapping.
fn millis(duration: Duration) -> u64 {
    u64::try_from(duration.as_millis()).unwrap_or(u64::MAX)
}

/// What to do after handling one command.
enum Flow {
    Next,
    Finish(StopReason),
}

/// Values shared by every command of one turn, bundled to keep signatures short.
struct TurnContext<'a> {
    mode: Mode,
    frame: &'a Frame,
    /// Set when the model itself asked for the user's approval this turn.
    model_confirm: Option<&'a str>,
    events: &'a mpsc::Sender<Event>,
    cancel: &'a CancellationToken,
}

impl Agent {
    pub fn new(
        planner: Arc<dyn Planner>,
        capture: Arc<dyn Capture>,
        input: Arc<dyn Input>,
        confirmer: Arc<dyn Confirmer>,
    ) -> Self {
        Self {
            planner,
            capture,
            input,
            confirmer,
            settle_wait: SETTLE_WAIT,
        }
    }

    /// Changes the pause after acting. Tests use zero so they run instantly.
    #[cfg(test)]
    #[must_use]
    pub fn with_settle_wait(mut self, wait: Duration) -> Self {
        self.settle_wait = wait;
        self
    }

    /// Runs one goal to completion and returns why it ended.
    ///
    /// Always releases held keys and buttons before returning, and always tries to send a final
    /// [`Event::Finished`].
    pub async fn run(
        &self,
        goal: &str,
        mode: Mode,
        events: &mpsc::Sender<Event>,
        cancel: &CancellationToken,
    ) -> StopReason {
        self.planner.reset();
        let reason = self.run_steps(goal, mode, events, cancel).await;
        self.input.release_all();
        // Best effort, and bounded: a stalled interface must not keep the run alive.
        let finished = Event::Finished {
            reason: reason.clone(),
        };
        let _ = tokio::time::timeout(FINAL_EVENT_TIMEOUT, events.send(finished)).await;
        reason
    }

    async fn run_steps(
        &self,
        goal: &str,
        mode: Mode,
        events: &mpsc::Sender<Event>,
        cancel: &CancellationToken,
    ) -> StopReason {
        let mut stuck = StuckDetector::new();

        for step in 1..=MAX_STEPS {
            if !emit(events, cancel, Event::Step { n: step }).await {
                return StopReason::Stopped;
            }

            // See: capture (and encode) the screen.
            let seeing = Instant::now();
            let frame = tokio::select! {
                biased;
                () = cancel.cancelled() => return StopReason::Stopped,
                grabbed = self.capture.grab() => match grabbed {
                    Ok(frame) => frame,
                    Err(error) => return StopReason::CaptureError(error.to_string()),
                },
            };
            let see = seeing.elapsed();

            // Plan and act, overlapped: each step is performed as soon as the model finishes it.
            let turn = match self.run_turn(goal, mode, &frame, events, cancel).await {
                Ok(turn) => turn,
                Err(reason) => return reason,
            };

            let timing = Event::Timing {
                step,
                see_ms: millis(see),
                first_action_ms: turn.first_step.map(millis),
                plan_ms: millis(turn.planning),
                act_ms: millis(turn.acting),
            };
            if !emit(events, cancel, timing).await {
                return StopReason::Stopped;
            }

            if stuck.observe(frame.thumb_hash, &turn.lines) {
                return StopReason::Stuck;
            }
            // Outside drive mode nothing changes on screen, so further turns would only repeat.
            if mode != Mode::Drive {
                return StopReason::DryRunComplete;
            }
            // Give the screen a moment to react before looking at it again.
            if turn.acted && !self.settle_wait.is_zero() {
                tokio::select! {
                    biased;
                    () = cancel.cancelled() => return StopReason::Stopped,
                    () = tokio::time::sleep(self.settle_wait) => {}
                }
            }
        }
        StopReason::MaxSteps
    }

    /// Runs one turn: asks the planner and performs each step it streams back, while it is
    /// still writing. Returns what happened, or the reason the whole run must end.
    async fn run_turn(
        &self,
        goal: &str,
        mode: Mode,
        frame: &Frame,
        events: &mpsc::Sender<Event>,
        cancel: &CancellationToken,
    ) -> Result<TurnSummary, StopReason> {
        let request = TurnRequest { goal, frame };
        let (steps_tx, mut steps) = mpsc::channel::<PlanStep>(PLAN_CHANNEL_CAPACITY);
        let started = Instant::now();
        // The planner owns the sender, so `steps` closes by itself when the planner finishes.
        let planning = self.planner.next_turn(&request, steps_tx, cancel);
        tokio::pin!(planning);
        let deadline = tokio::time::sleep(MODEL_TIMEOUT);
        tokio::pin!(deadline);

        let mut summary = TurnSummary::default();
        let mut outcome: Option<Result<(), ModelError>> = None;

        loop {
            tokio::select! {
                biased;
                () = cancel.cancelled() => return Err(StopReason::Stopped),
                () = &mut deadline => {
                    return Err(StopReason::ModelError("the model did not answer in time".into()));
                }
                step = steps.recv() => {
                    let Some(step) = step else { break };
                    summary.first_step.get_or_insert_with(|| started.elapsed());
                    self.run_step(step, mode, frame, &mut summary, events, cancel).await?;
                }
                result = &mut planning, if outcome.is_none() => {
                    summary.planning = started.elapsed();
                    outcome = Some(result);
                }
            }
        }

        let outcome = match outcome {
            Some(result) => result,
            // The steps channel closed before the planner reported back (it dropped its sender).
            None => tokio::select! {
                biased;
                () = cancel.cancelled() => return Err(StopReason::Stopped),
                () = &mut deadline => {
                    return Err(StopReason::ModelError("the model did not answer in time".into()));
                }
                result = &mut planning => result,
            },
        };
        match outcome {
            Ok(()) => Ok(summary),
            Err(ModelError::Cancelled) => Err(StopReason::Stopped),
            Err(error) => Err(StopReason::ModelError(error.to_string())),
        }
    }

    /// Announces and performs the commands of one planned step.
    async fn run_step(
        &self,
        step: PlanStep,
        mode: Mode,
        frame: &Frame,
        summary: &mut TurnSummary,
        events: &mpsc::Sender<Event>,
        cancel: &CancellationToken,
    ) -> Result<(), StopReason> {
        let mut commands = step.commands;
        // The whole turn shares one budget, however many steps the model splits it into.
        let room = MAX_COMMANDS_PER_TURN.saturating_sub(summary.lines.len());
        if commands.len() > room {
            commands.truncate(room);
            if !summary.truncated {
                summary.truncated = true;
                let note = Event::Say {
                    text: format!(
                        "The model asked for more than {MAX_COMMANDS_PER_TURN} actions; extras were skipped."
                    ),
                };
                if !emit(events, cancel, note).await {
                    return Err(StopReason::Stopped);
                }
            }
        }
        if commands.is_empty() {
            return Ok(());
        }

        let lines: Vec<String> = commands.iter().map(ToString::to_string).collect();
        summary.lines.extend(lines.iter().cloned());
        let planned = Event::Planned {
            commands: lines.clone(),
        };
        if !emit(events, cancel, planned).await {
            return Err(StopReason::Stopped);
        }

        let turn = TurnContext {
            mode,
            frame,
            model_confirm: step.confirm_reason.as_deref(),
            events,
            cancel,
        };
        for (command, line) in commands.iter().zip(&lines) {
            let acting = Instant::now();
            let flow = self.handle(command, line, &turn).await;
            if command.is_action() {
                summary.acting += acting.elapsed();
                summary.acted |= mode == Mode::Drive;
            }
            if let Flow::Finish(reason) = flow {
                return Err(reason);
            }
        }
        Ok(())
    }

    /// Runs one command through the safety gate and, if allowed, performs it.
    async fn handle(&self, command: &Command, line: &str, turn: &TurnContext<'_>) -> Flow {
        // Commands that never touch the computer.
        match command {
            Command::Say { text } => {
                return flow_after_emit(turn, Event::Say { text: text.clone() }).await;
            }
            Command::Done { summary } => return Flow::Finish(StopReason::Done(summary.clone())),
            Command::Wait { ms } => {
                if turn.mode == Mode::Drive {
                    tokio::select! {
                        biased;
                        () = turn.cancel.cancelled() => return Flow::Finish(StopReason::Stopped),
                        () = tokio::time::sleep(Duration::from_millis(u64::from(*ms))) => {}
                    }
                }
                return Flow::Next;
            }
            _ => {}
        }

        let mut verdict = safety::evaluate(command, turn.mode, &Ctx::default());
        // If the model flagged this step, an otherwise-allowed action needs approval too.
        if matches!(verdict, Verdict::Allow)
            && let Some(reason) = turn.model_confirm
        {
            verdict = Verdict::Confirm {
                reason: reason.to_string(),
            };
        }
        let command_text = line.to_string();

        match verdict {
            Verdict::Simulate => {
                flow_after_emit(
                    turn,
                    Event::Simulated {
                        command: command_text,
                    },
                )
                .await
            }
            Verdict::Deny { reason } => {
                flow_after_emit(
                    turn,
                    Event::Denied {
                        command: command_text,
                        reason,
                    },
                )
                .await
            }
            Verdict::Confirm { reason } if turn.mode != Mode::Drive => {
                flow_after_emit(
                    turn,
                    Event::WouldAsk {
                        command: command_text,
                        reason,
                    },
                )
                .await
            }
            Verdict::Confirm { reason } => {
                let ask = Event::NeedsConfirm {
                    command: command_text.clone(),
                    reason: reason.clone(),
                };
                if !emit(turn.events, turn.cancel, ask).await {
                    return Flow::Finish(StopReason::Stopped);
                }
                let approved = tokio::select! {
                    biased;
                    () = turn.cancel.cancelled() => return Flow::Finish(StopReason::Stopped),
                    answer = tokio::time::timeout(
                        CONFIRM_TIMEOUT,
                        self.confirmer.confirm(&command_text, &reason, turn.cancel),
                    ) => answer.unwrap_or(false),
                };
                if approved {
                    self.perform(command, command_text, turn).await
                } else {
                    Flow::Finish(StopReason::Declined)
                }
            }
            Verdict::Allow => self.perform(command, command_text, turn).await,
        }
    }

    /// Performs an approved command, stopping promptly if the run is cancelled mid-action.
    async fn perform(
        &self,
        command: &Command,
        command_text: String,
        turn: &TurnContext<'_>,
    ) -> Flow {
        let result = tokio::select! {
            biased;
            () = turn.cancel.cancelled() => return Flow::Finish(StopReason::Stopped),
            result = self.input.perform(command, &turn.frame.metrics) => result,
        };
        match result {
            Ok(()) => {
                flow_after_emit(
                    turn,
                    Event::Executed {
                        command: command_text,
                    },
                )
                .await
            }
            Err(error) => Flow::Finish(StopReason::InputError(error.to_string())),
        }
    }
}

/// Sends `event`, or reports that the run should end because it was cancelled or the
/// interface went away.
async fn flow_after_emit(turn: &TurnContext<'_>, event: Event) -> Flow {
    if emit(turn.events, turn.cancel, event).await {
        Flow::Next
    } else {
        Flow::Finish(StopReason::Stopped)
    }
}

/// Delivers an event. Returns false if the run was cancelled or the receiver is gone, in which
/// case the caller must stop. Waiting on a full channel is cancel-safe, so a slow interface
/// can never deadlock the loop.
async fn emit(events: &mpsc::Sender<Event>, cancel: &CancellationToken, event: Event) -> bool {
    tokio::select! {
        biased;
        () = cancel.cancelled() => false,
        sent = events.send(event) => sent.is_ok(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::commands::{Button, Point};
    use crate::models::PlanStep;
    use crate::testing::{
        FailingPlanner, FakeCapture, FakeConfirmer, FakeInput, HangingPlanner, ScriptedPlanner,
        SlowFinishPlanner,
    };

    fn click() -> Command {
        Command::Click {
            at: Point::new(10, 10).unwrap(),
            button: Button::Left,
            count: 1,
        }
    }

    fn turn(commands: Vec<Command>) -> PlanStep {
        PlanStep {
            commands,
            confirm_reason: None,
        }
    }

    struct Rig {
        agent: Agent,
        planner: Arc<ScriptedPlanner>,
        input: Arc<FakeInput>,
    }

    fn rig(planner: ScriptedPlanner, capture: FakeCapture, approve: bool) -> Rig {
        let planner = Arc::new(planner);
        let input = Arc::new(FakeInput::default());
        let agent = Agent::new(
            planner.clone(),
            Arc::new(capture),
            input.clone(),
            Arc::new(FakeConfirmer { answer: approve }),
        )
        .with_settle_wait(Duration::ZERO);
        Rig {
            agent,
            planner,
            input,
        }
    }

    async fn run(rig: &Rig, mode: Mode) -> (StopReason, Vec<Event>) {
        let (tx, mut rx) = mpsc::channel(4_000);
        let cancel = CancellationToken::new();
        let reason = rig.agent.run("goal", mode, &tx, &cancel).await;
        drop(tx);
        let mut events = Vec::new();
        while let Ok(event) = rx.try_recv() {
            events.push(event);
        }
        (reason, events)
    }

    #[tokio::test]
    async fn done_command_ends_the_run() {
        let rig = rig(
            ScriptedPlanner::once(vec![turn(vec![Command::Done {
                summary: "ok".into(),
            }])]),
            FakeCapture::changing(),
            true,
        );
        let (reason, events) = run(&rig, Mode::Drive).await;
        assert_eq!(reason, StopReason::Done("ok".into()));
        assert!(matches!(events.last(), Some(Event::Finished { .. })));
    }

    #[tokio::test]
    async fn drive_mode_performs_allowed_actions() {
        let rig = rig(
            ScriptedPlanner::once(vec![
                turn(vec![click()]),
                turn(vec![Command::Done {
                    summary: String::new(),
                }]),
            ]),
            FakeCapture::changing(),
            true,
        );
        let (reason, _) = run(&rig, Mode::Drive).await;
        assert!(matches!(reason, StopReason::Done(_)));
        assert_eq!(rig.input.performed(), vec!["click 10 10".to_string()]);
    }

    #[tokio::test]
    async fn dry_run_performs_nothing_and_ends_after_one_turn() {
        let rig = rig(
            ScriptedPlanner::repeating(vec![click()]),
            FakeCapture::changing(),
            true,
        );
        let (reason, events) = run(&rig, Mode::DryRun).await;
        assert_eq!(reason, StopReason::DryRunComplete);
        assert!(rig.input.performed().is_empty());
        assert!(events.iter().any(|e| matches!(e, Event::Simulated { .. })));
        assert_eq!(rig.planner.calls(), 1);
    }

    #[tokio::test]
    async fn stops_at_the_step_limit() {
        let rig = rig(
            ScriptedPlanner::repeating(vec![click()]),
            FakeCapture::changing(),
            true,
        );
        let (reason, _) = run(&rig, Mode::Drive).await;
        assert_eq!(reason, StopReason::MaxSteps);
        assert_eq!(rig.planner.calls(), MAX_STEPS as usize);
        assert_eq!(rig.input.performed().len(), MAX_STEPS as usize);
    }

    #[tokio::test]
    async fn an_unchanging_screen_with_the_same_action_is_stuck() {
        let rig = rig(
            ScriptedPlanner::repeating(vec![click()]),
            FakeCapture::frozen(),
            true,
        );
        let (reason, _) = run(&rig, Mode::Drive).await;
        assert_eq!(reason, StopReason::Stuck);
        // The third identical turn is noticed as soon as it has been planned.
        assert_eq!(rig.input.performed().len(), 3);
    }

    #[tokio::test]
    async fn extra_commands_are_truncated_with_a_visible_note() {
        let many = vec![click(); MAX_COMMANDS_PER_TURN + 3];
        let rig = rig(
            ScriptedPlanner::once(vec![turn(many)]),
            FakeCapture::changing(),
            true,
        );
        let (_, events) = run(&rig, Mode::Drive).await;
        assert!(events.iter().any(|e| matches!(e, Event::Say { .. })));
        assert_eq!(rig.input.performed().len(), MAX_COMMANDS_PER_TURN);
    }

    #[tokio::test]
    async fn denied_commands_are_skipped_and_the_run_continues() {
        let rig = rig(
            ScriptedPlanner::once(vec![turn(vec![
                Command::Type {
                    text: "rm -rf /".into(),
                },
                Command::Done {
                    summary: "x".into(),
                },
            ])]),
            FakeCapture::changing(),
            true,
        );
        let (reason, events) = run(&rig, Mode::Drive).await;
        assert!(matches!(reason, StopReason::Done(_)));
        assert!(rig.input.performed().is_empty());
        assert!(events.iter().any(|e| matches!(e, Event::Denied { .. })));
    }

    #[tokio::test]
    async fn declining_a_confirmation_stops_the_run_without_acting() {
        let risky = Command::Type {
            text: "a\nb".into(),
        };
        let rig = rig(
            ScriptedPlanner::once(vec![turn(vec![risky])]),
            FakeCapture::changing(),
            false,
        );
        let (reason, _) = run(&rig, Mode::Drive).await;
        assert_eq!(reason, StopReason::Declined);
        assert!(rig.input.performed().is_empty());
    }

    #[tokio::test]
    async fn approving_a_confirmation_performs_the_action() {
        let risky = Command::Type {
            text: "a\nb".into(),
        };
        let rig = rig(
            ScriptedPlanner::once(vec![
                turn(vec![risky]),
                turn(vec![Command::Done {
                    summary: String::new(),
                }]),
            ]),
            FakeCapture::changing(),
            true,
        );
        let (reason, _) = run(&rig, Mode::Drive).await;
        assert!(matches!(reason, StopReason::Done(_)));
        assert_eq!(rig.input.performed().len(), 1);
    }

    #[tokio::test]
    async fn the_models_own_confirmation_request_is_honoured() {
        let flagged = PlanStep {
            commands: vec![click()],
            confirm_reason: Some("sure?".into()),
        };
        let rig = rig(
            ScriptedPlanner::once(vec![flagged]),
            FakeCapture::changing(),
            false,
        );
        let (reason, _) = run(&rig, Mode::Drive).await;
        assert_eq!(reason, StopReason::Declined);
        assert!(rig.input.performed().is_empty());
    }

    #[tokio::test]
    async fn a_failing_model_ends_the_run_with_a_reason() {
        let agent = Agent::new(
            Arc::new(FailingPlanner),
            Arc::new(FakeCapture::changing()),
            Arc::new(FakeInput::default()),
            Arc::new(FakeConfirmer { answer: true }),
        );
        let (tx, _rx) = mpsc::channel(64);
        let reason = agent
            .run("goal", Mode::Drive, &tx, &CancellationToken::new())
            .await;
        assert!(matches!(reason, StopReason::ModelError(_)));
    }

    #[tokio::test(start_paused = true)]
    async fn a_model_that_never_answers_times_out() {
        let agent = Agent::new(
            Arc::new(HangingPlanner),
            Arc::new(FakeCapture::changing()),
            Arc::new(FakeInput::default()),
            Arc::new(FakeConfirmer { answer: true }),
        );
        let (tx, _rx) = mpsc::channel(64);
        let reason = agent
            .run("goal", Mode::Drive, &tx, &CancellationToken::new())
            .await;
        assert!(matches!(reason, StopReason::ModelError(_)));
    }

    #[tokio::test(start_paused = true)]
    async fn cancelling_mid_request_stops_promptly_and_releases_inputs() {
        let input = Arc::new(FakeInput::default());
        let agent = Agent::new(
            Arc::new(HangingPlanner),
            Arc::new(FakeCapture::changing()),
            input.clone(),
            Arc::new(FakeConfirmer { answer: true }),
        );
        let (tx, _rx) = mpsc::channel(64);
        let cancel = CancellationToken::new();
        let canceller = cancel.clone();
        let (reason, ()) = tokio::join!(agent.run("goal", Mode::Drive, &tx, &cancel), async move {
            tokio::time::sleep(Duration::from_millis(10)).await;
            canceller.cancel();
        });
        assert_eq!(reason, StopReason::Stopped);
        assert!(input.releases() >= 1);
    }

    #[tokio::test(start_paused = true)]
    async fn a_full_event_channel_does_not_deadlock_a_cancelled_run() {
        let rig = rig(
            ScriptedPlanner::repeating(vec![click()]),
            FakeCapture::changing(),
            true,
        );
        // Capacity 1 and nobody reading: the loop blocks on the second event.
        let (tx, _rx) = mpsc::channel(1);
        let cancel = CancellationToken::new();
        let canceller = cancel.clone();
        let (reason, ()) = tokio::join!(
            rig.agent.run("goal", Mode::Drive, &tx, &cancel),
            async move {
                tokio::task::yield_now().await;
                canceller.cancel();
            }
        );
        assert_eq!(reason, StopReason::Stopped);
    }

    #[tokio::test(start_paused = true)]
    async fn acts_on_the_first_step_while_the_model_is_still_writing() {
        let input = Arc::new(FakeInput::default());
        let agent = Agent::new(
            Arc::new(SlowFinishPlanner(turn(vec![click()]))),
            Arc::new(FakeCapture::changing()),
            input.clone(),
            Arc::new(FakeConfirmer { answer: true }),
        )
        .with_settle_wait(Duration::ZERO);
        let (tx, _rx) = mpsc::channel(64);
        let cancel = CancellationToken::new();
        let canceller = cancel.clone();
        let watched = input.clone();
        // The planner never finishes its reply; the click must still happen.
        let (reason, ()) = tokio::join!(agent.run("goal", Mode::Drive, &tx, &cancel), async move {
            while watched.performed().is_empty() {
                tokio::task::yield_now().await;
            }
            canceller.cancel();
        });
        assert_eq!(reason, StopReason::Stopped);
        assert_eq!(input.performed(), vec!["click 10 10".to_string()]);
    }

    #[tokio::test]
    async fn each_turn_reports_where_the_time_went() {
        let rig = rig(
            ScriptedPlanner::once(vec![
                turn(vec![click()]),
                turn(vec![Command::Done {
                    summary: String::new(),
                }]),
            ]),
            FakeCapture::changing(),
            true,
        );
        let (_, events) = run(&rig, Mode::Drive).await;
        let timings: Vec<&Event> = events
            .iter()
            .filter(|e| matches!(e, Event::Timing { .. }))
            .collect();
        // Turn 1 finished normally and reported; turn 2 ended the run with `done` before it could.
        assert_eq!(timings.len(), 1);
        assert!(matches!(
            timings[0],
            Event::Timing {
                step: 1,
                first_action_ms: Some(_),
                ..
            }
        ));
    }
}
