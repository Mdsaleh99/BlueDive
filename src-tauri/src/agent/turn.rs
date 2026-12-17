//! One turn of the agent: ask the model, perform each step it streams back while it is still
//! writing, and run the progress check alongside.
//!
//! Four protections live here, all of them cheap and all of them cancel-safe:
//!
//! - **Safety gate:** every command passes [`safety::evaluate`] before it touches the computer.
//! - **Stale-plan check:** if the screen changed a lot while the model was thinking, the plan
//!   was made for a screen that no longer exists, so nothing is clicked and the turn is planned
//!   again.
//! - **Repeat block:** a command that repeats the previous turn on an unchanged screen is
//!   skipped, because doing it again cannot help.
//! - **Progress check:** a small second model call asks whether the goal is already reached.
//!   The first action of the turn waits briefly for it, so a finished task is not acted on
//!   again.

use super::events::{Event, StopReason, emit};
use super::limits::{
    CONFIRM_TIMEOUT, EARLY_DONE_CONFIDENCE, MAX_COMMANDS_PER_TURN, MODEL_TIMEOUT,
    PLAN_CHANNEL_CAPACITY, REPLAN_MIN_SHARE,
};
use super::preview::{PreviewAction, PreviewFraming};
use super::run::Agent;
use crate::capture::Frame;
use crate::commands::Command;
use crate::models::{ModelError, PlanStep, ProgressRequest, ProgressVerdict, TurnRequest};
use crate::safety::{self, Ctx, Mode, Verdict};
use std::future::Future;
use std::pin::Pin;
use std::time::Duration;
use tokio::sync::mpsc;
use tokio::time::Instant;
use tokio_util::sync::CancellationToken;

/// Everything one turn needs to know, bundled to keep signatures short.
pub(super) struct TurnSetup<'a> {
    pub goal: &'a str,
    pub mode: Mode,
    /// The screenshot the model is shown.
    pub frame: &'a Frame,
    /// What BlueDive really did so far in this run.
    pub actions_taken: &'a [String],
    /// Observations about the last turn, passed on to the model.
    pub notes: &'a [String],
    /// Commands that must not run because they repeat the previous turn on an unchanged screen.
    pub blocked_lines: &'a [String],
    /// False once too many turns in a row were thrown away as stale.
    pub may_replan: bool,
    /// True if the progress check should run alongside the planner this turn.
    pub check_progress: bool,
}

/// What happened during one turn.
#[derive(Debug, Default)]
pub(super) struct TurnSummary {
    /// Every command that was planned, in order (used to detect a run that is going nowhere).
    pub lines: Vec<String>,
    /// The action commands that were really performed.
    pub performed: Vec<String>,
    /// The commands that were skipped because they repeated the previous turn.
    pub blocked: Vec<String>,
    /// True if something that changes the screen was performed.
    pub acted: bool,
    /// True if the plan was thrown away because the screen changed while the model planned.
    pub replanned: bool,
    /// True once the "too many actions" note was shown, so it is shown only once.
    truncated: bool,
    /// Time until the first step arrived.
    pub first_step: Option<Duration>,
    /// Time until the model finished its answer.
    pub planning: Duration,
    /// Time spent performing actions.
    pub acting: Duration,
}

/// What to do after one step of the plan.
#[derive(Debug, PartialEq, Eq)]
enum StepEnd {
    Continue,
    /// The plan is stale: stop and plan again from a fresh screenshot.
    Replan,
}

/// What happened to one command.
enum Outcome {
    /// It was performed on the computer.
    Performed,
    /// It was not performed (simulated, denied, or not an action) and the run goes on.
    Skipped,
    /// The run is over.
    Finish(StopReason),
}

/// Values shared by every command of one step.
struct StepContext<'a> {
    mode: Mode,
    frame: &'a Frame,
    /// Set when the model itself asked for the user's approval for this step.
    model_confirm: Option<&'a str>,
    events: &'a mpsc::Sender<Event>,
    cancel: &'a CancellationToken,
}

/// The progress check while it is still thinking.
type ProgressFuture<'a> =
    Pin<Box<dyn Future<Output = Result<ProgressVerdict, ModelError>> + Send + 'a>>;

/// Waits for the progress check, or forever if there is none (callers guard with `is_some`).
async fn await_progress(
    judging: &mut Option<ProgressFuture<'_>>,
) -> Result<ProgressVerdict, ModelError> {
    match judging {
        Some(check) => check.await,
        None => std::future::pending().await,
    }
}

/// The reason to show when the progress check ends the run, or `None` if it should be ignored.
/// Only a confident "yes" counts; an error or a doubtful answer means "not done yet".
fn early_done_reason(verdict: Result<ProgressVerdict, ModelError>) -> Option<String> {
    match verdict {
        Ok(verdict) if verdict.goal_reached && verdict.confidence >= EARLY_DONE_CONFIDENCE => {
            Some(if verdict.reason.is_empty() {
                "The screen shows the goal is reached.".to_string()
            } else {
                verdict.reason
            })
        }
        Ok(_) => None,
        Err(error) => {
            tracing::debug!(%error, "the progress check failed and was ignored");
            None
        }
    }
}

impl Agent {
    /// Runs one turn: asks the planner and performs each step it streams back, while it is
    /// still writing. Returns what happened, or the reason the whole run must end.
    pub(super) async fn run_turn(
        &self,
        setup: &TurnSetup<'_>,
        events: &mpsc::Sender<Event>,
        cancel: &CancellationToken,
    ) -> Result<TurnSummary, StopReason> {
        let request = TurnRequest {
            goal: setup.goal,
            frame: setup.frame,
            actions_taken: setup.actions_taken,
            notes: setup.notes,
        };
        let progress_request = ProgressRequest {
            goal: setup.goal,
            actions_taken: setup.actions_taken,
            frame: setup.frame,
        };
        let (steps_tx, mut steps) = mpsc::channel::<PlanStep>(PLAN_CHANNEL_CAPACITY);
        let started = Instant::now();
        // The planner owns the sender, so `steps` closes by itself when the planner finishes.
        let planning = self.planner.next_turn(&request, steps_tx, cancel);
        tokio::pin!(planning);
        let mut judging: Option<ProgressFuture<'_>> = setup
            .check_progress
            .then(|| self.judge.judge(&progress_request, cancel));
        let deadline = tokio::time::sleep(MODEL_TIMEOUT);
        tokio::pin!(deadline);

        let mut summary = TurnSummary::default();
        let mut outcome: Option<Result<(), ModelError>> = None;

        loop {
            let mut ready: Option<PlanStep> = None;
            tokio::select! {
                biased;
                () = cancel.cancelled() => return Err(StopReason::Stopped),
                () = &mut deadline => return Err(model_timeout()),
                // The check answers in four seconds or more, longer than any wait worth imposing
                // on the first action, so it never holds an action back. If it says "done" while
                // the turn is still going, the run ends then, and a late answer is dropped with
                // the turn it belonged to.
                verdict = await_progress(&mut judging), if judging.is_some() => {
                    judging = None;
                    if let Some(reason) = early_done_reason(verdict) {
                        return Err(StopReason::Done(reason));
                    }
                }
                step = steps.recv() => {
                    let Some(step) = step else { break };
                    summary.first_step.get_or_insert_with(|| started.elapsed());
                    ready = Some(step);
                }
                result = &mut planning, if outcome.is_none() => {
                    summary.planning = started.elapsed();
                    outcome = Some(result);
                }
            }

            if let Some(step) = ready
                && self
                    .run_step(step, setup, &mut summary, events, cancel)
                    .await?
                    == StepEnd::Replan
            {
                summary.replanned = true;
                return Ok(summary);
            }
        }

        let outcome = match outcome {
            Some(result) => result,
            // The steps channel closed before the planner reported back (it dropped its sender).
            None => tokio::select! {
                biased;
                () = cancel.cancelled() => return Err(StopReason::Stopped),
                () = &mut deadline => return Err(model_timeout()),
                result = &mut planning => result,
            },
        };
        match outcome {
            Ok(()) => Ok(summary),
            Err(ModelError::Cancelled) => Err(StopReason::Stopped),
            Err(ModelError::RateLimited { retry_after }) => Err(StopReason::RateLimited(
                retry_after.map(|wait| wait.as_secs()),
            )),
            Err(error) => Err(StopReason::ModelError(error.to_string())),
        }
    }

    /// Announces and performs the commands of one planned step.
    async fn run_step(
        &self,
        step: PlanStep,
        setup: &TurnSetup<'_>,
        summary: &mut TurnSummary,
        events: &mpsc::Sender<Event>,
        cancel: &CancellationToken,
    ) -> Result<StepEnd, StopReason> {
        // The model's own safety system said no: stop, and say why.
        if let Some(reason) = step.blocked_reason {
            let denied = Event::Denied {
                command: "(an action the model's safety system blocked)".into(),
                reason: reason.clone(),
            };
            emit(events, cancel, denied).await;
            return Err(StopReason::Blocked(reason));
        }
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
            return Ok(StepEnd::Continue);
        }

        // Nothing of ours has touched the screen yet, so any big change since the screenshot
        // was made by something else, and the coordinates the model chose may now be wrong.
        if setup.mode.acts()
            && setup.may_replan
            && !summary.acted
            && commands.iter().any(Command::targets_screen_position)
            && self.screen_changed_since(setup.frame).await
        {
            let note = Event::Say {
                text:
                    "The screen changed while the model was planning, so BlueDive will look again."
                        .into(),
            };
            return if emit(events, cancel, note).await {
                Ok(StepEnd::Replan)
            } else {
                Err(StopReason::Stopped)
            };
        }

        let first_position = summary.lines.len();
        let lines: Vec<String> = commands.iter().map(ToString::to_string).collect();
        summary.lines.extend(lines.iter().cloned());
        let planned = Event::Planned {
            commands: lines.clone(),
        };
        if !emit(events, cancel, planned).await {
            return Err(StopReason::Stopped);
        }

        let context = StepContext {
            mode: setup.mode,
            frame: setup.frame,
            model_confirm: step.confirm_reason.as_deref(),
            events,
            cancel,
        };
        for (offset, (command, line)) in commands.iter().zip(&lines).enumerate() {
            if command.is_action() && setup.blocked_lines.get(first_position + offset) == Some(line)
            {
                summary.blocked.push(line.clone());
                let note = Event::Say {
                    text: format!(
                        "Skipped `{line}`: the screen has not changed since this was last tried."
                    ),
                };
                if !emit(events, cancel, note).await {
                    return Err(StopReason::Stopped);
                }
                continue;
            }

            let acting = Instant::now();
            match self.handle(command, line, &context).await {
                Outcome::Performed => {
                    summary.performed.push(line.clone());
                    summary.acting += acting.elapsed();
                    summary.acted = true;
                }
                Outcome::Skipped => {}
                Outcome::Finish(reason) => return Err(reason),
            }
        }
        Ok(StepEnd::Continue)
    }

    /// True if a large part of the screen looks different from `frame`. A failed look counts
    /// as "no", because a capture hiccup is no reason to throw a plan away.
    async fn screen_changed_since(&self, frame: &Frame) -> bool {
        match self.capture.glance().await {
            Ok(now) => now.changed_share(&frame.thumbnail) >= REPLAN_MIN_SHARE,
            Err(error) => {
                tracing::debug!(%error, "could not check whether the screen changed");
                false
            }
        }
    }

    /// Runs one command through the safety gate and, if allowed, performs it.
    async fn handle(&self, command: &Command, line: &str, step: &StepContext<'_>) -> Outcome {
        // Commands that never touch the computer.
        match command {
            Command::Say { text } => {
                return announce(step, Event::Say { text: text.clone() }, Outcome::Skipped).await;
            }
            Command::Done { summary } => return Outcome::Finish(StopReason::Done(summary.clone())),
            Command::Ask { question } => {
                return Outcome::Finish(StopReason::NeedsInput(question.clone()));
            }
            Command::Wait { ms } => {
                if step.mode.acts() {
                    tokio::select! {
                        biased;
                        () = step.cancel.cancelled() => return Outcome::Finish(StopReason::Stopped),
                        () = tokio::time::sleep(Duration::from_millis(u64::from(*ms))) => {}
                    }
                }
                return Outcome::Skipped;
            }
            _ => {}
        }

        let mut verdict = safety::evaluate(
            command,
            step.mode,
            &Ctx {
                window_title: self.window.title(),
                target_name: None,
            },
        );
        // If the model flagged this step, an otherwise-allowed action needs approval too.
        if matches!(verdict, Verdict::Allow)
            && let Some(reason) = step.model_confirm
        {
            verdict = Verdict::Confirm {
                reason: reason.to_string(),
            };
        }
        let command_text = line.to_string();

        // One step at a time: the step is shown first and only done once the user says so.
        if step.mode == Mode::Step && matches!(verdict, Verdict::Allow | Verdict::Confirm { .. }) {
            self.show_preview(command, step, PreviewFraming::WouldDo);
            let answer = self
                .pause_for_next_step(&command_text, Outcome::Skipped, step)
                .await;
            if let Outcome::Finish(reason) = answer {
                return Outcome::Finish(reason);
            }
        }

        match verdict {
            Verdict::Simulate => {
                self.show_preview(command, step, PreviewFraming::shown_in(step.mode));
                let event = Event::Simulated {
                    command: command_text.clone(),
                };
                let outcome = announce(step, event, Outcome::Skipped).await;
                self.pause_for_next_step(&command_text, outcome, step).await
            }
            Verdict::Deny { reason } => {
                let event = Event::Denied {
                    command: command_text,
                    reason,
                };
                announce(step, event, Outcome::Skipped).await
            }
            Verdict::Confirm { reason } if !step.mode.acts() => {
                self.show_preview(command, step, PreviewFraming::shown_in(step.mode));
                let event = Event::WouldAsk {
                    command: command_text.clone(),
                    reason,
                };
                let outcome = announce(step, event, Outcome::Skipped).await;
                self.pause_for_next_step(&command_text, outcome, step).await
            }
            Verdict::Confirm { reason } => {
                let ask = Event::NeedsConfirm {
                    command: command_text.clone(),
                    reason: reason.clone(),
                };
                if !emit(step.events, step.cancel, ask).await {
                    return Outcome::Finish(StopReason::Stopped);
                }
                let approved = tokio::select! {
                    biased;
                    () = step.cancel.cancelled() => return Outcome::Finish(StopReason::Stopped),
                    answer = tokio::time::timeout(
                        CONFIRM_TIMEOUT,
                        self.confirmer.confirm(&command_text, &reason, step.cancel),
                    ) => answer.unwrap_or(false),
                };
                if approved {
                    self.perform(command, command_text, step).await
                } else {
                    Outcome::Finish(StopReason::Declined)
                }
            }
            Verdict::Allow => self.perform(command, command_text, step).await,
        }
    }

    /// One step at a time: after a step was shown, waits for the user to press Next. In every
    /// other mode, and when the run is already ending, `outcome` passes through unchanged.
    /// Pressing Stop, no answer in time, or a cancelled run all end the run.
    async fn pause_for_next_step(
        &self,
        command_text: &str,
        outcome: Outcome,
        step: &StepContext<'_>,
    ) -> Outcome {
        if !step.mode.waits_for_next() || !matches!(outcome, Outcome::Skipped) {
            return outcome;
        }
        if self
            .ask_to_continue(command_text, step.events, step.cancel)
            .await
        {
            Outcome::Skipped
        } else {
            Outcome::Finish(StopReason::Stopped)
        }
    }

    /// Tells the user a step is waiting and returns true only if they press Next. Stop, no
    /// answer in time, a cancelled run or a vanished interface all return false.
    pub(super) async fn ask_to_continue(
        &self,
        command_text: &str,
        events: &mpsc::Sender<Event>,
        cancel: &CancellationToken,
    ) -> bool {
        let ask = Event::NeedsStep {
            command: command_text.to_string(),
        };
        if !emit(events, cancel, ask).await {
            return false;
        }
        tokio::select! {
            biased;
            () = cancel.cancelled() => false,
            answer = tokio::time::timeout(
                CONFIRM_TIMEOUT,
                self.stepper.wait_for_next(command_text, cancel),
            ) => answer.unwrap_or(false),
        }
    }

    /// Tells the user what is about to happen, from the same command that is about to run.
    fn show_preview(&self, command: &Command, step: &StepContext<'_>, framing: PreviewFraming) {
        if let Some(action) = PreviewAction::from_command(command, &step.frame.metrics, framing) {
            self.preview.show(&action);
        }
    }

    /// Performs an approved command, stopping promptly if the run is cancelled mid-action.
    async fn perform(
        &self,
        command: &Command,
        command_text: String,
        step: &StepContext<'_>,
    ) -> Outcome {
        self.show_preview(command, step, PreviewFraming::Doing);
        let result = tokio::select! {
            biased;
            () = step.cancel.cancelled() => return Outcome::Finish(StopReason::Stopped),
            result = self.input.perform(command, &step.frame.metrics) => result,
        };
        match result {
            Ok(()) => {
                let event = Event::Executed {
                    command: command_text,
                };
                announce(step, event, Outcome::Performed).await
            }
            Err(error) => Outcome::Finish(StopReason::InputError(error.to_string())),
        }
    }
}

fn model_timeout() -> StopReason {
    StopReason::ModelError("the model did not answer in time".into())
}

/// Sends `event` and then reports `then`, or reports that the run must end because it was
/// cancelled or the interface went away.
async fn announce(step: &StepContext<'_>, event: Event, then: Outcome) -> Outcome {
    if emit(step.events, step.cancel, event).await {
        then
    } else {
        Outcome::Finish(StopReason::Stopped)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn verdict(goal_reached: bool, confidence: f32, reason: &str) -> ProgressVerdict {
        ProgressVerdict {
            goal_reached,
            confidence,
            reason: reason.into(),
        }
    }

    #[test]
    fn a_confident_yes_ends_the_run_with_the_judges_reason() {
        let reason = early_done_reason(Ok(verdict(true, 0.9, "Notepad is open.")));
        assert_eq!(reason.as_deref(), Some("Notepad is open."));
    }

    #[test]
    fn a_confident_yes_without_a_reason_still_gets_one() {
        assert!(early_done_reason(Ok(verdict(true, 1.0, ""))).is_some());
    }

    #[test]
    fn a_doubtful_yes_is_ignored() {
        assert!(early_done_reason(Ok(verdict(true, 0.5, "maybe"))).is_none());
    }

    #[test]
    fn a_no_is_ignored_however_confident() {
        assert!(early_done_reason(Ok(verdict(false, 1.0, "not yet"))).is_none());
    }

    #[test]
    fn a_failed_check_is_ignored() {
        assert!(early_done_reason(Err(ModelError::Cancelled)).is_none());
    }
}
