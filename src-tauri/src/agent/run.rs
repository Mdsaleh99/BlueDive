//! The turn loop. See the parent module for the big picture.

use super::limits::{
    CONFIRM_TIMEOUT, FINAL_EVENT_TIMEOUT, MAX_COMMANDS_PER_TURN, MAX_STEPS, MODEL_TIMEOUT,
};
use super::stuck::StuckDetector;
use crate::capture::{Capture, Frame};
use crate::commands::Command;
use crate::input::Input;
use crate::models::{ModelError, Planner, TurnRequest};
use crate::safety::{self, Ctx, Mode, Verdict};
use async_trait::async_trait;
use serde::Serialize;
use std::sync::Arc;
use std::time::Duration;
use tokio::sync::mpsc;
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
#[serde(tag = "type", rename_all = "camelCase")]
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
        }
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

            let frame = tokio::select! {
                biased;
                () = cancel.cancelled() => return StopReason::Stopped,
                grabbed = self.capture.grab() => match grabbed {
                    Ok(frame) => frame,
                    Err(error) => return StopReason::CaptureError(error.to_string()),
                },
            };

            let request = TurnRequest {
                goal,
                frame: &frame,
            };
            let response = tokio::select! {
                biased;
                () = cancel.cancelled() => return StopReason::Stopped,
                answered = tokio::time::timeout(MODEL_TIMEOUT, self.planner.next_turn(&request, cancel)) => {
                    match answered {
                        Err(_) => return StopReason::ModelError("the model did not answer in time".into()),
                        Ok(Err(ModelError::Cancelled)) => return StopReason::Stopped,
                        Ok(Err(error)) => return StopReason::ModelError(error.to_string()),
                        Ok(Ok(response)) => response,
                    }
                }
            };

            let mut commands = response.commands;
            if commands.len() > MAX_COMMANDS_PER_TURN {
                commands.truncate(MAX_COMMANDS_PER_TURN);
                let note = Event::Say {
                    text: format!(
                        "The model asked for more than {MAX_COMMANDS_PER_TURN} actions; extras were skipped."
                    ),
                };
                if !emit(events, cancel, note).await {
                    return StopReason::Stopped;
                }
            }

            let lines: Vec<String> = commands.iter().map(ToString::to_string).collect();
            if !emit(
                events,
                cancel,
                Event::Planned {
                    commands: lines.clone(),
                },
            )
            .await
            {
                return StopReason::Stopped;
            }
            if stuck.observe(frame.thumb_hash, &lines) {
                return StopReason::Stuck;
            }

            let turn = TurnContext {
                mode,
                frame: &frame,
                model_confirm: response.confirm_reason.as_deref(),
                events,
                cancel,
            };
            for (command, line) in commands.iter().zip(&lines) {
                match self.handle(command, line, &turn).await {
                    Flow::Next => {}
                    Flow::Finish(reason) => return reason,
                }
            }

            // Outside drive mode nothing changes on screen, so further turns would only repeat.
            if mode != Mode::Drive {
                return StopReason::DryRunComplete;
            }
        }
        StopReason::MaxSteps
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
    use crate::models::TurnResponse;
    use crate::testing::{
        FailingPlanner, FakeCapture, FakeConfirmer, FakeInput, HangingPlanner, ScriptedPlanner,
    };

    fn click() -> Command {
        Command::Click {
            at: Point::new(10, 10).unwrap(),
            button: Button::Left,
            count: 1,
        }
    }

    fn turn(commands: Vec<Command>) -> TurnResponse {
        TurnResponse {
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
        );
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
        // The third identical turn is rejected before it runs.
        assert_eq!(rig.input.performed().len(), 2);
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
        let flagged = TurnResponse {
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
}
