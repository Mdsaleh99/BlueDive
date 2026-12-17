//! The run loop. See the parent module for the big picture.
//!
//! One run is: (maybe a quick action) then up to [`MAX_STEPS`] turns of
//! *see -> plan and act -> watch the screen settle*. Between turns the loop carries a small
//! amount of memory ([`RunMemory`]): what was really performed and what the model could not
//! have noticed itself.

use super::events::{Confirmer, Event, Stepper, StopReason, emit, millis};
use super::limits::{
    FINAL_EVENT_TIMEOUT, MAX_ACTION_HISTORY, MAX_CONSECUTIVE_REPLANS, MAX_STEPS, PREVIEW_LINGER,
};
use super::preview::{ActionPreview, PreviewAction, PreviewFraming};
use super::repeat_guard::RepeatGuard;
use super::run_summary::RunTally;
use super::settle::{ScreenReaction, SettleTiming, wait_for_settle};
use super::takeover::Takeover;
use super::turn::{TurnSetup, TurnSummary};
use crate::capture::Capture;
use crate::commands::Command;
use crate::geometry::ScreenMetrics;
use crate::input::Input;
use crate::models::{Planner, ProgressJudge};
use crate::quick::{self, AppLauncher, ForegroundKind, KnownApp, QuickAction};
use crate::safety::{self, Ctx, ForegroundWindow, Mode, Verdict};
use std::sync::Arc;
use std::time::Duration;
use tokio::sync::mpsc;
use tokio::time::Instant;
use tokio_util::sync::CancellationToken;

/// The parts an [`Agent`] is built from. Every part is a trait object so tests can swap in
/// fakes.
pub struct AgentParts {
    /// Decides what to do next.
    pub planner: Arc<dyn Planner>,
    /// Decides whether the goal is already reached.
    pub judge: Arc<dyn ProgressJudge>,
    /// Looks at the screen.
    pub capture: Arc<dyn Capture>,
    /// Moves the mouse and types.
    pub input: Arc<dyn Input>,
    /// Asks the user before risky actions.
    pub confirmer: Arc<dyn Confirmer>,
    /// Waits for Next in the one-step-at-a-time mode.
    pub stepper: Arc<dyn Stepper>,
    /// Opens programs directly for quick actions.
    pub launcher: Arc<dyn AppLauncher>,
    /// Tells the safety gate which window an action will land in.
    pub window: Arc<dyn ForegroundWindow>,
    /// Shows the user each action before and while it happens.
    pub preview: Arc<dyn ActionPreview>,
}

/// Runs goals. Cheap to share: all parts are behind `Arc`.
pub struct Agent {
    pub(super) planner: Arc<dyn Planner>,
    pub(super) judge: Arc<dyn ProgressJudge>,
    pub(super) capture: Arc<dyn Capture>,
    pub(super) input: Arc<dyn Input>,
    pub(super) confirmer: Arc<dyn Confirmer>,
    pub(super) stepper: Arc<dyn Stepper>,
    launcher: Arc<dyn AppLauncher>,
    pub(super) window: Arc<dyn ForegroundWindow>,
    pub(super) preview: Arc<dyn ActionPreview>,
    /// How long the last action stays on screen after a run ends by itself.
    preview_linger: Duration,
    /// How long to watch the screen after acting.
    settle_timing: SettleTiming,
    /// Set by the input hook when the user grabs the mouse or keyboard.
    takeover: Takeover,
}

/// What the loop remembers from turn to turn.
#[derive(Debug, Default)]
struct RunMemory {
    /// Actions really performed, oldest first, capped at [`MAX_ACTION_HISTORY`].
    actions_taken: Vec<String>,
    /// Observations for the model about the turn that just ended.
    notes: Vec<String>,
    /// Refuses to repeat a command that already changed nothing, and detects a stuck run.
    guard: RepeatGuard,
    /// How many turns in a row were thrown away because the screen changed under them.
    consecutive_replans: u32,
    /// How the screen reacted to the previous turn's actions, if it acted.
    last_reaction: Option<ScreenReaction>,
}

impl RunMemory {
    /// Adds performed actions and forgets the oldest beyond [`MAX_ACTION_HISTORY`].
    fn remember_actions(&mut self, performed: Vec<String>) {
        self.actions_taken.extend(performed);
        let excess = self.actions_taken.len().saturating_sub(MAX_ACTION_HISTORY);
        self.actions_taken.drain(..excess);
    }

    /// Local pre-check for the progress check: it is only worth a model call if BlueDive has
    /// acted, and the screen did not just ignore the last actions.
    fn worth_checking_progress(&self) -> bool {
        !self.actions_taken.is_empty() && self.last_reaction != Some(ScreenReaction::Unchanged)
    }
}

/// Observations about a finished turn that the model could not have made itself.
fn notes_about(turn: &TurnSummary, reaction: Option<ScreenReaction>) -> Vec<String> {
    let mut notes = Vec::new();
    if turn.replanned {
        notes.push(
            "The screen changed while you were planning, so your planned actions were not performed. \
             Look at this new screenshot and plan again."
                .to_string(),
        );
    }
    for line in &turn.blocked {
        notes.push(format!(
            "`{line}` was not performed again because the screen has not changed since you last \
             did it. Try something different."
        ));
    }
    if reaction == Some(ScreenReaction::Unchanged) {
        notes.push(
            "The screen did not visibly change after your last actions, so they may not have worked."
                .to_string(),
        );
    }
    notes
}

impl Agent {
    pub fn new(parts: AgentParts) -> Self {
        Self {
            planner: parts.planner,
            judge: parts.judge,
            capture: parts.capture,
            input: parts.input,
            confirmer: parts.confirmer,
            stepper: parts.stepper,
            launcher: parts.launcher,
            window: parts.window,
            preview: parts.preview,
            preview_linger: PREVIEW_LINGER,
            settle_timing: SettleTiming::default(),
            takeover: Takeover::default(),
        }
    }

    /// Uses `takeover` to learn whether the user grabbed the mouse or keyboard. The same flag
    /// must be given to whatever watches the input.
    #[must_use]
    pub fn with_takeover(mut self, takeover: Takeover) -> Self {
        self.takeover = takeover;
        self
    }

    /// Changes how long the screen is watched after acting. Tests use near-zero waits.
    #[cfg(test)]
    #[must_use]
    pub fn with_settle_timing(mut self, timing: SettleTiming) -> Self {
        self.settle_timing = timing;
        self
    }

    /// Changes how long the last action lingers on screen. Tests use no wait.
    #[cfg(test)]
    #[must_use]
    pub fn with_preview_linger(mut self, linger: Duration) -> Self {
        self.preview_linger = linger;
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
        let started = Instant::now();
        let mut tally = RunTally::default();
        let mut reason = self
            .run_goal(goal, mode, events, cancel, started, &mut tally)
            .await;
        // Measured before the linger below, which is for the user's eyes, not part of the work.
        let summary = tally.into_summary(started.elapsed());
        self.input.release_all();
        // A run that ended by itself leaves its last action up for a moment so it can be seen; a
        // stop (or the user grabbing the mouse) clears everything at once.
        if !matches!(reason, StopReason::Stopped) {
            tokio::select! {
                biased;
                () = cancel.cancelled() => {}
                () = tokio::time::sleep(self.preview_linger) => {}
            }
        }
        // However the run ended, the preview must not be left on screen.
        self.preview.finish();
        if reason == StopReason::Stopped && self.takeover.happened() {
            reason = StopReason::UserTookOver;
        }
        // Best effort, and bounded: a stalled interface must not keep the run alive.
        let _ =
            tokio::time::timeout(FINAL_EVENT_TIMEOUT, events.send(Event::Summary(summary))).await;
        let finished = Event::Finished {
            reason: reason.clone(),
        };
        let _ = tokio::time::timeout(FINAL_EVENT_TIMEOUT, events.send(finished)).await;
        reason
    }

    /// Tries the quick route first, then falls back to the model.
    async fn run_goal(
        &self,
        goal: &str,
        mode: Mode,
        events: &mpsc::Sender<Event>,
        cancel: &CancellationToken,
        started: Instant,
        tally: &mut RunTally,
    ) -> StopReason {
        // "Show me how" teaches by pointing at each step on the real screen, so it never takes a
        // shortcut that would skip straight to the answer.
        if mode != Mode::Guide {
            if let Some(QuickAction::OpenApp(app)) = quick::route(goal)
                && let Some(reason) = self.open_app(app, mode, events, cancel).await
            {
                tally.note_quick_action(started.elapsed());
                return reason;
            }
            let foreground = ForegroundKind::from_title(self.window.title().as_deref());
            if let Some(command) = quick::shortcut_for(goal, foreground)
                && let Some(reason) = self.press_shortcut(command, mode, events, cancel).await
            {
                tally.note_quick_action(started.elapsed());
                return reason;
            }
        }
        self.run_turns(goal, mode, events, cancel, started, tally)
            .await
    }

    /// Shows a key press to the user. A key press has no place on screen, so no size is needed.
    fn show_key_press(&self, command: &Command, framing: PreviewFraming) {
        let no_screen = ScreenMetrics {
            origin_x: 0,
            origin_y: 0,
            width: 1,
            height: 1,
        };
        if let Some(action) = PreviewAction::from_command(command, &no_screen, framing) {
            self.preview.show(&action);
        }
    }

    /// Presses a shortcut key directly: no screenshot and no model call. It is an ordinary
    /// command, so it goes through the same safety gate and events as any other action.
    /// Returns the reason the run ends, or `None` if the model should take over (the gate wants
    /// the user's say, which the model's normal path already knows how to ask for).
    async fn press_shortcut(
        &self,
        command: Command,
        mode: Mode,
        events: &mpsc::Sender<Event>,
        cancel: &CancellationToken,
    ) -> Option<StopReason> {
        let command_text = command.to_string();
        let planned = Event::Planned {
            commands: vec![command_text.clone()],
        };
        if !emit(events, cancel, planned).await {
            return Some(StopReason::Stopped);
        }
        let verdict = safety::evaluate(
            &command,
            mode,
            &Ctx {
                window_title: self.window.title(),
                target_name: None,
            },
        );
        let (event, reason) = match verdict {
            Verdict::Simulate => {
                self.show_key_press(&command, PreviewFraming::shown_in(mode));
                (
                    Event::Simulated {
                        command: command_text,
                    },
                    StopReason::DryRunComplete,
                )
            }
            Verdict::Deny { reason } => (
                Event::Denied {
                    command: command_text,
                    reason: reason.clone(),
                },
                StopReason::Blocked(reason),
            ),
            Verdict::Confirm { .. } => return None,
            Verdict::Allow => {
                if mode == Mode::Step {
                    self.show_key_press(&command, PreviewFraming::WouldDo);
                    if !self.ask_to_continue(&command_text, events, cancel).await {
                        return Some(StopReason::Stopped);
                    }
                }
                self.show_key_press(&command, PreviewFraming::Doing);
                // A key press does not depend on the size of the screen, so none is looked up.
                let unused_screen = ScreenMetrics {
                    origin_x: 0,
                    origin_y: 0,
                    width: 1,
                    height: 1,
                };
                let pressed = tokio::select! {
                    biased;
                    () = cancel.cancelled() => return Some(StopReason::Stopped),
                    pressed = self.input.perform(&command, &unused_screen) => pressed,
                };
                if let Err(error) = pressed {
                    return Some(StopReason::InputError(error.to_string()));
                }
                (
                    Event::Executed {
                        command: command_text,
                    },
                    StopReason::Done("Done.".into()),
                )
            }
        };
        Some(if emit(events, cancel, event).await {
            reason
        } else {
            StopReason::Stopped
        })
    }

    /// Opens `app` directly. Returns the reason the run ends, or `None` if the program could
    /// not be started and the model should take over.
    async fn open_app(
        &self,
        app: KnownApp,
        mode: Mode,
        events: &mpsc::Sender<Event>,
        cancel: &CancellationToken,
    ) -> Option<StopReason> {
        let command = format!("open {}", app.display_name().to_lowercase());
        let planned = Event::Planned {
            commands: vec![command.clone()],
        };
        if !emit(events, cancel, planned).await {
            return Some(StopReason::Stopped);
        }
        if mode == Mode::Step {
            self.preview.show(&PreviewAction::opening(
                app.display_name(),
                PreviewFraming::WouldDo,
            ));
            if !self.ask_to_continue(&command, events, cancel).await {
                return Some(StopReason::Stopped);
            }
        }
        let framing = if mode.acts() {
            PreviewFraming::Doing
        } else {
            PreviewFraming::shown_in(mode)
        };
        self.preview
            .show(&PreviewAction::opening(app.display_name(), framing));
        if !mode.acts() {
            let simulated = Event::Simulated { command };
            return Some(if emit(events, cancel, simulated).await {
                StopReason::DryRunComplete
            } else {
                StopReason::Stopped
            });
        }

        // Remember how the screen looks now, so we can tell when the program's window appears.
        let before = tokio::select! {
            biased;
            () = cancel.cancelled() => return Some(StopReason::Stopped),
            glance = self.capture.glance() => match glance {
                Ok(thumbnail) => thumbnail,
                Err(error) => return Some(StopReason::CaptureError(error.to_string())),
            },
        };
        let launched = tokio::select! {
            biased;
            () = cancel.cancelled() => return Some(StopReason::Stopped),
            launched = self.launcher.launch(app) => launched,
        };
        if let Err(error) = launched {
            let note = Event::Say {
                text: format!("{error}. Asking the model instead."),
            };
            return if emit(events, cancel, note).await {
                None
            } else {
                Some(StopReason::Stopped)
            };
        }
        if !emit(events, cancel, Event::Executed { command }).await {
            return Some(StopReason::Stopped);
        }

        // Give the window a moment to appear, so the run does not end before it is visible.
        let settled = tokio::select! {
            biased;
            () = cancel.cancelled() => return Some(StopReason::Stopped),
            settled = wait_for_settle(self.capture.as_ref(), &before, &self.settle_timing) => settled,
        };
        if let Err(error) = settled {
            tracing::debug!(%error, "could not watch the program open; carrying on");
        }
        Some(StopReason::Done(format!("Opened {}.", app.display_name())))
    }

    /// The model-driven loop: up to [`MAX_STEPS`] turns of see, plan and act, settle.
    async fn run_turns(
        &self,
        goal: &str,
        mode: Mode,
        events: &mpsc::Sender<Event>,
        cancel: &CancellationToken,
        started: Instant,
        tally: &mut RunTally,
    ) -> StopReason {
        let mut memory = RunMemory::default();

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
            let blocked_lines = memory.guard.lines_to_block(&frame.thumbnail).to_vec();
            let setup = TurnSetup {
                goal,
                mode,
                frame: &frame,
                actions_taken: &memory.actions_taken,
                notes: &memory.notes,
                blocked_lines: &blocked_lines,
                may_replan: memory.consecutive_replans < MAX_CONSECUTIVE_REPLANS,
                check_progress: mode.acts() && memory.worth_checking_progress(),
            };
            let planning_began = started.elapsed();
            let turn = match self.run_turn(&setup, events, cancel).await {
                Ok(turn) => turn,
                Err(reason) => {
                    // The model was still asked, so a failed or timed-out turn counts as a call.
                    tally.note_turn(setup.check_progress, None);
                    return reason;
                }
            };
            tally.note_turn(
                setup.check_progress,
                turn.first_step.map(|first| planning_began + first),
            );

            // Settle: after acting, wait for the screen to react and calm down.
            let settling = Instant::now();
            let reaction = if turn.acted {
                let watched = tokio::select! {
                    biased;
                    () = cancel.cancelled() => return StopReason::Stopped,
                    watched = wait_for_settle(self.capture.as_ref(), &frame.thumbnail, &self.settle_timing) => watched,
                };
                match watched {
                    Ok(reaction) => Some(reaction),
                    Err(error) => return StopReason::CaptureError(error.to_string()),
                }
            } else {
                None
            };
            let settle = settling.elapsed();

            let timing = Event::Timing {
                step,
                see_ms: millis(see),
                first_action_ms: turn.first_step.map(millis),
                plan_ms: millis(turn.planning),
                act_ms: millis(turn.acting),
                settle_ms: millis(settle),
            };
            if !emit(events, cancel, timing).await {
                return StopReason::Stopped;
            }

            memory.notes = notes_about(&turn, reaction);
            // Show me how performs nothing, so the model cannot learn what happened from the
            // screen alone: it is told the user was pointed at these steps and moved on.
            if mode == Mode::Guide && !turn.lines.is_empty() {
                memory.notes.push(format!(
                    "You pointed the user at these steps and they pressed Next, so they have \
                     probably done them: {}. Look at the new screenshot and point at the next step.",
                    turn.lines.join("; ")
                ));
            }
            let showed_nothing = turn.lines.is_empty();
            memory.last_reaction = reaction;
            memory.consecutive_replans = if turn.replanned {
                memory.consecutive_replans + 1
            } else {
                0
            };
            memory.remember_actions(turn.performed);
            if memory
                .guard
                .finish_turn(frame.thumbnail.clone(), turn.lines)
            {
                return StopReason::Stuck;
            }
            // A preview changes nothing on screen, so further turns would only repeat. Show me
            // how goes on after each Next, as long as the model still has something to show.
            if mode == Mode::DryRun || (mode == Mode::Guide && showed_nothing) {
                return StopReason::DryRunComplete;
            }
        }
        StopReason::MaxSteps
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::capture::Thumbnail;
    use crate::commands::{Button, Command, Point};
    use crate::models::PlanStep;
    use crate::testing::{
        FailingPlanner, FakeCapture, FakeConfirmer, FakeInput, FakeJudge, FakeLauncher,
        FakeStepper, FakeWindow, HangingPlanner, RecordingPreview, ScriptedPlanner,
        SlowFinishPlanner,
    };
    use std::time::Duration;

    fn click() -> Command {
        Command::Click {
            at: Point::new(10, 10).unwrap(),
            button: Button::Left,
            count: 1,
        }
    }

    fn done() -> Command {
        Command::Done {
            summary: String::new(),
        }
    }

    fn turn(commands: Vec<Command>) -> PlanStep {
        PlanStep {
            commands,
            confirm_reason: None,
            blocked_reason: None,
        }
    }

    /// An agent built from fakes, plus handles to inspect what happened.
    struct Rig {
        planner: Arc<ScriptedPlanner>,
        input: Arc<FakeInput>,
        launcher: Arc<FakeLauncher>,
        preview: Arc<RecordingPreview>,
        parts: AgentParts,
    }

    impl Rig {
        fn new(planner: ScriptedPlanner, capture: FakeCapture) -> Self {
            let planner = Arc::new(planner);
            let input = Arc::new(FakeInput::default());
            let launcher = Arc::new(FakeLauncher::default());
            let preview = Arc::new(RecordingPreview::default());
            let parts = AgentParts {
                planner: planner.clone(),
                judge: Arc::new(FakeJudge::not_done()),
                capture: Arc::new(capture),
                input: input.clone(),
                confirmer: Arc::new(FakeConfirmer { answer: true }),
                stepper: Arc::new(FakeStepper::answering(true)),
                launcher: launcher.clone(),
                window: Arc::new(FakeWindow::default()),
                preview: preview.clone(),
            };
            Self {
                planner,
                input,
                launcher,
                preview,
                parts,
            }
        }

        fn focused_on(mut self, title: &str) -> Self {
            self.parts.window = Arc::new(FakeWindow::titled(title));
            self
        }

        fn declining(mut self) -> Self {
            self.parts.confirmer = Arc::new(FakeConfirmer { answer: false });
            self
        }

        fn stepping_with(mut self, stepper: Arc<FakeStepper>) -> Self {
            self.parts.stepper = stepper;
            self
        }

        fn judged_by(mut self, judge: FakeJudge) -> Self {
            self.parts.judge = Arc::new(judge);
            self
        }

        fn agent(
            self,
        ) -> (
            Agent,
            Arc<ScriptedPlanner>,
            Arc<FakeInput>,
            Arc<FakeLauncher>,
        ) {
            let agent = Agent::new(self.parts)
                .with_settle_timing(SettleTiming::instant())
                .with_preview_linger(Duration::ZERO);
            (agent, self.planner, self.input, self.launcher)
        }
    }

    async fn run(agent: &Agent, goal: &str, mode: Mode) -> (StopReason, Vec<Event>) {
        let (tx, mut rx) = mpsc::channel(4_000);
        let cancel = CancellationToken::new();
        let reason = agent.run(goal, mode, &tx, &cancel).await;
        drop(tx);
        let mut events = Vec::new();
        while let Ok(event) = rx.try_recv() {
            events.push(event);
        }
        (reason, events)
    }

    #[tokio::test]
    async fn done_command_ends_the_run() {
        let (agent, ..) = Rig::new(
            ScriptedPlanner::once(vec![turn(vec![Command::Done {
                summary: "ok".into(),
            }])]),
            FakeCapture::changing(),
        )
        .agent();
        let (reason, events) = run(&agent, "goal", Mode::Drive).await;
        assert_eq!(reason, StopReason::Done("ok".into()));
        assert!(matches!(events.last(), Some(Event::Finished { .. })));
    }

    #[tokio::test]
    async fn drive_mode_performs_allowed_actions() {
        let (agent, _, input, _) = Rig::new(
            ScriptedPlanner::once(vec![turn(vec![click()]), turn(vec![done()])]),
            FakeCapture::changing(),
        )
        .agent();
        let (reason, _) = run(&agent, "goal", Mode::Drive).await;
        assert!(matches!(reason, StopReason::Done(_)));
        assert_eq!(input.performed(), vec!["click 10 10".to_string()]);
    }

    #[tokio::test]
    async fn dry_run_performs_nothing_and_ends_after_one_turn() {
        let (agent, planner, input, _) = Rig::new(
            ScriptedPlanner::repeating(vec![click()]),
            FakeCapture::changing(),
        )
        .agent();
        let (reason, events) = run(&agent, "goal", Mode::DryRun).await;
        assert_eq!(reason, StopReason::DryRunComplete);
        assert!(input.performed().is_empty());
        assert!(events.iter().any(|e| matches!(e, Event::Simulated { .. })));
        assert_eq!(planner.calls(), 1);
    }

    #[tokio::test]
    async fn stops_at_the_step_limit() {
        // A different click each turn, so the repeat guard has nothing to object to.
        let clicks: Vec<PlanStep> = (0..u16::try_from(MAX_STEPS).unwrap())
            .map(|n| {
                turn(vec![Command::Click {
                    at: Point::new(n, n).unwrap(),
                    button: Button::Left,
                    count: 1,
                }])
            })
            .collect();
        let (agent, planner, input, _) =
            Rig::new(ScriptedPlanner::once(clicks), FakeCapture::changing()).agent();
        let (reason, _) = run(&agent, "goal", Mode::Drive).await;
        assert_eq!(reason, StopReason::MaxSteps);
        assert_eq!(planner.calls(), MAX_STEPS as usize);
        assert_eq!(input.performed().len(), MAX_STEPS as usize);
    }

    #[tokio::test]
    async fn repeating_a_command_on_an_unchanged_screen_is_blocked_and_then_stuck() {
        let (agent, _, input, _) = Rig::new(
            ScriptedPlanner::repeating(vec![click()]),
            FakeCapture::frozen(),
        )
        .agent();
        let (reason, events) = run(&agent, "goal", Mode::Drive).await;
        assert_eq!(reason, StopReason::Stuck);
        // Only the first click ran; the two repeats were skipped with a visible note.
        assert_eq!(input.performed().len(), 1);
        let skipped = events
            .iter()
            .filter(|e| matches!(e, Event::Say { text } if text.starts_with("Skipped")))
            .count();
        assert_eq!(skipped, 2);
    }

    #[tokio::test]
    async fn the_model_is_told_when_a_repeat_was_blocked() {
        let (agent, planner, ..) = Rig::new(
            ScriptedPlanner::repeating(vec![click()]),
            FakeCapture::frozen(),
        )
        .agent();
        run(&agent, "goal", Mode::Drive).await;
        // The note about the blocked repeat (turn 2) reaches the model on its third request.
        let notes = planner.notes_per_call();
        assert!(
            notes[2]
                .iter()
                .any(|note| note.contains("was not performed again"))
        );
    }

    #[tokio::test]
    async fn extra_commands_are_truncated_with_a_visible_note() {
        let many = vec![click(); crate::agent::limits::MAX_COMMANDS_PER_TURN + 3];
        let (agent, _, input, _) = Rig::new(
            ScriptedPlanner::once(vec![turn(many)]),
            FakeCapture::changing(),
        )
        .agent();
        let (_, events) = run(&agent, "goal", Mode::Drive).await;
        assert!(events.iter().any(|e| matches!(e, Event::Say { .. })));
        // The identical clicks are within one turn, so none of them is a "repeat".
        assert_eq!(
            input.performed().len(),
            crate::agent::limits::MAX_COMMANDS_PER_TURN
        );
    }

    #[tokio::test]
    async fn denied_commands_are_skipped_and_the_run_continues() {
        let (agent, _, input, _) = Rig::new(
            ScriptedPlanner::once(vec![turn(vec![
                Command::Type {
                    text: "rm -rf /".into(),
                },
                Command::Done {
                    summary: "x".into(),
                },
            ])]),
            FakeCapture::changing(),
        )
        .agent();
        let (reason, events) = run(&agent, "goal", Mode::Drive).await;
        assert!(matches!(reason, StopReason::Done(_)));
        assert!(input.performed().is_empty());
        assert!(events.iter().any(|e| matches!(e, Event::Denied { .. })));
    }

    #[tokio::test]
    async fn declining_a_confirmation_stops_the_run_without_acting() {
        let risky = Command::Type {
            text: "a\nb".into(),
        };
        let (agent, _, input, _) = Rig::new(
            ScriptedPlanner::once(vec![turn(vec![risky])]),
            FakeCapture::changing(),
        )
        .declining()
        .agent();
        let (reason, _) = run(&agent, "goal", Mode::Drive).await;
        assert_eq!(reason, StopReason::Declined);
        assert!(input.performed().is_empty());
    }

    #[tokio::test]
    async fn typing_into_a_terminal_window_is_refused_using_the_real_focus() {
        let (agent, _, input, _) = Rig::new(
            ScriptedPlanner::once(vec![
                turn(vec![Command::Type { text: "dir".into() }]),
                turn(vec![done()]),
            ]),
            FakeCapture::changing(),
        )
        .focused_on("Windows PowerShell")
        .agent();
        let (_, events) = run(&agent, "goal", Mode::Drive).await;
        assert!(
            input.performed().is_empty(),
            "nothing may be typed into a terminal"
        );
        assert!(events.iter().any(|e| matches!(e, Event::Denied { .. })));
    }

    #[tokio::test]
    async fn a_model_blocked_step_stops_the_run_and_acts_on_nothing() {
        let blocked = PlanStep {
            commands: Vec::new(),
            confirm_reason: None,
            blocked_reason: Some("hidden instructions on the page".into()),
        };
        let (agent, _, input, _) = Rig::new(
            ScriptedPlanner::once(vec![blocked]),
            FakeCapture::changing(),
        )
        .agent();
        let (reason, _) = run(&agent, "goal", Mode::Drive).await;
        assert_eq!(
            reason,
            StopReason::Blocked("hidden instructions on the page".into())
        );
        assert!(input.performed().is_empty());
    }

    #[tokio::test]
    async fn asking_the_user_ends_the_run_with_the_question() {
        let (agent, _, input, _) = Rig::new(
            ScriptedPlanner::once(vec![turn(vec![Command::Ask {
                question: "Which file?".into(),
            }])]),
            FakeCapture::changing(),
        )
        .agent();
        let (reason, _) = run(&agent, "goal", Mode::Drive).await;
        assert_eq!(reason, StopReason::NeedsInput("Which file?".into()));
        assert!(input.performed().is_empty());
    }

    #[tokio::test]
    async fn approving_a_confirmation_performs_the_action() {
        let risky = Command::Type {
            text: "a\nb".into(),
        };
        let (agent, _, input, _) = Rig::new(
            ScriptedPlanner::once(vec![turn(vec![risky]), turn(vec![done()])]),
            FakeCapture::changing(),
        )
        .agent();
        let (reason, _) = run(&agent, "goal", Mode::Drive).await;
        assert!(matches!(reason, StopReason::Done(_)));
        assert_eq!(input.performed().len(), 1);
    }

    #[tokio::test]
    async fn the_models_own_confirmation_request_is_honoured() {
        let flagged = PlanStep {
            commands: vec![click()],
            confirm_reason: Some("sure?".into()),
            blocked_reason: None,
        };
        let (agent, _, input, _) = Rig::new(
            ScriptedPlanner::once(vec![flagged]),
            FakeCapture::changing(),
        )
        .declining()
        .agent();
        let (reason, _) = run(&agent, "goal", Mode::Drive).await;
        assert_eq!(reason, StopReason::Declined);
        assert!(input.performed().is_empty());
    }

    #[tokio::test]
    async fn a_failing_model_ends_the_run_with_a_reason() {
        let mut rig = Rig::new(ScriptedPlanner::once(vec![]), FakeCapture::changing());
        rig.parts.planner = Arc::new(FailingPlanner);
        let (agent, ..) = rig.agent();
        let (reason, _) = run(&agent, "goal", Mode::Drive).await;
        assert!(matches!(reason, StopReason::ModelError(_)));
    }

    #[tokio::test(start_paused = true)]
    async fn a_model_that_never_answers_times_out() {
        let mut rig = Rig::new(ScriptedPlanner::once(vec![]), FakeCapture::changing());
        rig.parts.planner = Arc::new(HangingPlanner);
        let (agent, ..) = rig.agent();
        let (reason, _) = run(&agent, "goal", Mode::Drive).await;
        assert!(matches!(reason, StopReason::ModelError(_)));
    }

    #[tokio::test(start_paused = true)]
    async fn cancelling_mid_request_stops_promptly_and_releases_inputs() {
        let mut rig = Rig::new(ScriptedPlanner::once(vec![]), FakeCapture::changing());
        rig.parts.planner = Arc::new(HangingPlanner);
        let (agent, _, input, _) = rig.agent();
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

    #[tokio::test]
    async fn held_keys_are_released_when_an_input_fails() {
        let mut rig = Rig::new(
            ScriptedPlanner::once(vec![turn(vec![click()])]),
            FakeCapture::changing(),
        );
        let input = Arc::new(FakeInput::failing());
        rig.parts.input = input.clone();
        let (agent, ..) = rig.agent();
        let (reason, _) = run(&agent, "goal", Mode::Drive).await;
        assert!(matches!(reason, StopReason::InputError(_)));
        assert!(
            input.releases() >= 1,
            "a failed run must still let go of held input"
        );
    }

    #[tokio::test(start_paused = true)]
    async fn a_full_event_channel_does_not_deadlock_a_cancelled_run() {
        let (agent, ..) = Rig::new(
            ScriptedPlanner::repeating(vec![click()]),
            FakeCapture::changing(),
        )
        .agent();
        // Capacity 1 and nobody reading: the loop blocks on the second event.
        let (tx, _rx) = mpsc::channel(1);
        let cancel = CancellationToken::new();
        let canceller = cancel.clone();
        let (reason, ()) = tokio::join!(agent.run("goal", Mode::Drive, &tx, &cancel), async move {
            tokio::task::yield_now().await;
            canceller.cancel();
        });
        assert_eq!(reason, StopReason::Stopped);
    }

    #[tokio::test(start_paused = true)]
    async fn acts_on_the_first_step_while_the_model_is_still_writing() {
        let mut rig = Rig::new(ScriptedPlanner::once(vec![]), FakeCapture::changing());
        rig.parts.planner = Arc::new(SlowFinishPlanner(turn(vec![click()])));
        let (agent, _, input, _) = rig.agent();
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
        let (agent, ..) = Rig::new(
            ScriptedPlanner::once(vec![turn(vec![click()]), turn(vec![done()])]),
            FakeCapture::changing(),
        )
        .agent();
        let (_, events) = run(&agent, "goal", Mode::Drive).await;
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

    // --- Quick actions ---

    #[tokio::test]
    async fn open_notepad_runs_without_calling_the_model() {
        let (agent, planner, _, launcher) =
            Rig::new(ScriptedPlanner::once(vec![]), FakeCapture::changing()).agent();
        let (reason, events) = run(&agent, "open notepad", Mode::Drive).await;
        assert_eq!(reason, StopReason::Done("Opened Notepad.".into()));
        assert_eq!(launcher.launched(), vec![KnownApp::Notepad]);
        assert_eq!(planner.calls(), 0);
        assert!(
            events
                .iter()
                .any(|e| matches!(e, Event::Executed { command } if command == "open notepad"))
        );
    }

    #[tokio::test]
    async fn open_notepad_in_a_dry_run_only_shows_what_would_happen() {
        let (agent, _, _, launcher) =
            Rig::new(ScriptedPlanner::once(vec![]), FakeCapture::changing()).agent();
        let (reason, events) = run(&agent, "open notepad", Mode::DryRun).await;
        assert_eq!(reason, StopReason::DryRunComplete);
        assert!(launcher.launched().is_empty());
        assert!(events.iter().any(|e| matches!(e, Event::Simulated { .. })));
    }

    #[tokio::test]
    async fn a_program_that_will_not_start_is_left_to_the_model() {
        let mut rig = Rig::new(
            ScriptedPlanner::once(vec![turn(vec![done()])]),
            FakeCapture::changing(),
        );
        rig.launcher = Arc::new(FakeLauncher::failing());
        rig.parts.launcher = rig.launcher.clone();
        let (agent, planner, ..) = rig.agent();
        let (reason, _) = run(&agent, "open notepad", Mode::Drive).await;
        assert!(matches!(reason, StopReason::Done(_)));
        assert_eq!(planner.calls(), 1, "the model took over");
    }

    fn summary_of(events: &[Event]) -> crate::agent::run_summary::RunSummary {
        events
            .iter()
            .find_map(|event| match event {
                Event::Summary(summary) => Some(summary.clone()),
                _ => None,
            })
            .expect("every run reports a summary")
    }

    #[tokio::test]
    async fn a_quick_open_reports_no_model_calls_before_the_final_event() {
        let rig = Rig::new(ScriptedPlanner::once(vec![]), FakeCapture::changing());
        let (agent, ..) = rig.agent();
        let (_, events) = run(&agent, "open notepad", Mode::Drive).await;
        let summary = summary_of(&events);
        assert_eq!(summary.model_calls, 0);
        assert!(!summary.used_model_for_first_action);
        assert!(summary.first_action_ms.is_some());
        let positions: Vec<_> = events
            .iter()
            .filter(|event| matches!(event, Event::Summary(_) | Event::Finished { .. }))
            .collect();
        assert!(matches!(positions[0], Event::Summary(_)));
        assert!(matches!(positions[1], Event::Finished { .. }));
    }

    #[tokio::test]
    async fn a_model_run_reports_its_turns_and_calls() {
        let rig = Rig::new(
            ScriptedPlanner::once(vec![turn(vec![click(), done()])]),
            FakeCapture::changing(),
        );
        let (agent, ..) = rig.agent();
        let (_, events) = run(&agent, "click the button", Mode::Drive).await;
        let summary = summary_of(&events);
        assert_eq!(summary.turns, 1);
        assert!(summary.model_calls >= 1);
        assert!(summary.used_model_for_first_action);
    }

    #[tokio::test]
    async fn one_step_at_a_time_waits_for_next_after_each_action() {
        let stepper = Arc::new(FakeStepper::answering(true));
        let rig = Rig::new(
            ScriptedPlanner::once(vec![turn(vec![click(), click()])]),
            FakeCapture::changing(),
        )
        .stepping_with(stepper.clone());
        let (agent, _, input, _) = rig.agent();
        let (reason, _) = run(&agent, "click twice", Mode::Guide).await;
        // After the last Next the model is asked again, and the script has nothing more to show.
        assert!(matches!(reason, StopReason::Done(_)));
        assert_eq!(stepper.times_asked(), 2);
        assert!(input.performed().is_empty());
    }

    #[tokio::test]
    async fn show_me_how_looks_at_the_new_screen_after_next_and_says_what_it_showed() {
        let rig = Rig::new(
            ScriptedPlanner::once(vec![turn(vec![click()]), turn(vec![done()])]),
            FakeCapture::changing(),
        );
        let (agent, planner, input, _) = rig.agent();
        let (reason, _) = run(&agent, "open the menu", Mode::Guide).await;
        assert!(matches!(reason, StopReason::Done(_)));
        assert_eq!(planner.calls(), 2);
        assert!(input.performed().is_empty());
        let notes = planner.notes_per_call();
        assert!(notes[1].iter().any(|note| note.contains("pressed Next")));
    }

    #[tokio::test]
    async fn show_me_how_never_takes_a_shortcut() {
        let rig = Rig::new(ScriptedPlanner::once(vec![]), FakeCapture::changing());
        let (agent, planner, input, launcher) = rig.agent();
        run(&agent, "open notepad", Mode::Guide).await;
        assert_eq!(planner.calls(), 1, "the model was asked, not skipped");
        assert!(launcher.launched().is_empty());
        assert!(input.performed().is_empty());
    }

    #[tokio::test]
    async fn one_step_at_a_time_acts_only_after_next() {
        let stepper = Arc::new(FakeStepper::answering(true));
        let rig = Rig::new(
            ScriptedPlanner::once(vec![turn(vec![click(), done()])]),
            FakeCapture::changing(),
        )
        .stepping_with(stepper.clone());
        let (agent, _, input, _) = rig.agent();
        run(&agent, "click once", Mode::Step).await;
        assert_eq!(stepper.times_asked(), 1);
        assert_eq!(input.performed().len(), 1);
    }

    #[tokio::test]
    async fn one_step_at_a_time_does_nothing_when_the_user_presses_stop() {
        let stepper = Arc::new(FakeStepper::answering(false));
        let rig = Rig::new(
            ScriptedPlanner::once(vec![turn(vec![click(), done()])]),
            FakeCapture::changing(),
        )
        .stepping_with(stepper.clone());
        let (agent, _, input, _) = rig.agent();
        let (reason, _) = run(&agent, "click once", Mode::Step).await;
        assert_eq!(reason, StopReason::Stopped);
        assert!(input.performed().is_empty());
    }

    #[tokio::test]
    async fn a_quick_open_waits_for_next_in_one_step_at_a_time() {
        let stepper = Arc::new(FakeStepper::answering(false));
        let rig = Rig::new(ScriptedPlanner::once(vec![]), FakeCapture::changing())
            .stepping_with(stepper.clone());
        let (agent, _, _, launcher) = rig.agent();
        let (reason, _) = run(&agent, "open notepad", Mode::Step).await;
        assert_eq!(reason, StopReason::Stopped);
        assert_eq!(stepper.times_asked(), 1);
        assert!(launcher.launched().is_empty());
    }

    #[tokio::test]
    async fn a_shortcut_waits_for_next_in_one_step_at_a_time() {
        let stepper = Arc::new(FakeStepper::answering(false));
        let rig = Rig::new(ScriptedPlanner::once(vec![]), FakeCapture::changing())
            .stepping_with(stepper.clone());
        let (agent, _, input, _) = rig.agent();
        run(&agent, "scroll down", Mode::Step).await;
        assert_eq!(stepper.times_asked(), 1);
        assert!(input.performed().is_empty());
    }

    #[tokio::test]
    async fn pressing_stop_while_waiting_ends_the_run() {
        let stepper = Arc::new(FakeStepper::answering(false));
        let rig = Rig::new(
            ScriptedPlanner::once(vec![turn(vec![click(), click()])]),
            FakeCapture::changing(),
        )
        .stepping_with(stepper.clone());
        let (agent, _, input, _) = rig.agent();
        let (reason, _) = run(&agent, "click twice", Mode::Guide).await;
        assert_eq!(reason, StopReason::Stopped);
        // The second step is never shown.
        assert_eq!(stepper.times_asked(), 1);
        assert!(input.performed().is_empty());
    }

    #[tokio::test]
    async fn preview_only_does_not_wait() {
        let stepper = Arc::new(FakeStepper::answering(true));
        let rig = Rig::new(
            ScriptedPlanner::once(vec![turn(vec![click(), click()])]),
            FakeCapture::changing(),
        )
        .stepping_with(stepper.clone());
        let (agent, ..) = rig.agent();
        run(&agent, "click twice", Mode::DryRun).await;
        assert_eq!(stepper.times_asked(), 0);
    }

    #[tokio::test]
    async fn a_drive_run_never_waits_for_next() {
        let stepper = Arc::new(FakeStepper::answering(true));
        let rig = Rig::new(
            ScriptedPlanner::once(vec![turn(vec![click(), done()])]),
            FakeCapture::changing(),
        )
        .stepping_with(stepper.clone());
        let (agent, ..) = rig.agent();
        run(&agent, "click once", Mode::Drive).await;
        assert_eq!(stepper.times_asked(), 0);
    }

    #[tokio::test]
    async fn a_run_that_ends_by_itself_lingers_but_a_stop_does_not() {
        let rig = Rig::new(ScriptedPlanner::once(vec![]), FakeCapture::changing());
        let (agent, ..) = rig.agent();
        let agent = agent.with_preview_linger(Duration::from_secs(3_600));
        let (events, _receiver) = mpsc::channel(16);
        let cancel = CancellationToken::new();
        cancel.cancel();
        // If a stop lingered, this would wait an hour.
        tokio::time::timeout(
            Duration::from_secs(5),
            agent.run("click", Mode::Drive, &events, &cancel),
        )
        .await
        .expect("a stopped run clears the preview at once");
    }

    #[tokio::test]
    async fn a_dry_run_previews_without_performing() {
        let rig = Rig::new(
            ScriptedPlanner::once(vec![turn(vec![click()])]),
            FakeCapture::changing(),
        );
        let preview = rig.preview.clone();
        let (agent, _, input, _) = rig.agent();
        run(&agent, "click the button", Mode::DryRun).await;
        let shown = preview.shown();
        assert_eq!(shown.len(), 1);
        assert_eq!(shown[0].framing, PreviewFraming::WouldDo);
        assert!(input.performed().is_empty());
    }

    #[tokio::test]
    async fn a_drive_run_previews_then_performs() {
        let rig = Rig::new(
            ScriptedPlanner::once(vec![turn(vec![click(), done()])]),
            FakeCapture::changing(),
        );
        let preview = rig.preview.clone();
        let (agent, _, input, _) = rig.agent();
        run(&agent, "click the button", Mode::Drive).await;
        let shown = preview.shown();
        assert_eq!(shown.len(), 1);
        assert_eq!(shown[0].framing, PreviewFraming::Doing);
        assert_eq!(input.performed().len(), 1);
    }

    #[tokio::test]
    async fn a_stopped_run_still_finishes_the_preview() {
        let rig = Rig::new(ScriptedPlanner::once(vec![]), FakeCapture::changing());
        let preview = rig.preview.clone();
        let (agent, ..) = rig.agent();
        let (events, _receiver) = mpsc::channel(16);
        let cancel = CancellationToken::new();
        cancel.cancel();
        agent
            .run("click the button", Mode::Drive, &events, &cancel)
            .await;
        assert_eq!(preview.finish_count(), 1);
    }

    #[tokio::test]
    async fn the_shortcut_path_previews_too() {
        let rig = Rig::new(ScriptedPlanner::once(vec![]), FakeCapture::changing());
        let preview = rig.preview.clone();
        let (agent, ..) = rig.agent();
        run(&agent, "scroll down", Mode::Drive).await;
        let shown = preview.shown();
        assert_eq!(shown.len(), 1);
        assert_eq!(shown[0].label, "Press pagedown");
    }

    #[tokio::test]
    async fn opening_a_program_previews_its_name() {
        let rig = Rig::new(ScriptedPlanner::once(vec![]), FakeCapture::changing());
        let preview = rig.preview.clone();
        let (agent, ..) = rig.agent();
        run(&agent, "open notepad", Mode::DryRun).await;
        assert_eq!(preview.shown()[0].label, "Open Notepad");
    }

    #[tokio::test]
    async fn scroll_down_presses_the_key_without_calling_the_model() {
        let (agent, planner, input, _) =
            Rig::new(ScriptedPlanner::once(vec![]), FakeCapture::changing()).agent();
        let (reason, events) = run(&agent, "scroll down", Mode::Drive).await;
        assert_eq!(reason, StopReason::Done("Done.".into()));
        assert_eq!(input.performed().len(), 1);
        assert_eq!(planner.calls(), 0);
        assert!(events.iter().any(|e| matches!(e, Event::Executed { .. })));
    }

    #[tokio::test]
    async fn a_shortcut_in_a_dry_run_presses_nothing() {
        let (agent, planner, input, _) =
            Rig::new(ScriptedPlanner::once(vec![]), FakeCapture::changing()).agent();
        let (reason, events) = run(&agent, "scroll down", Mode::DryRun).await;
        assert_eq!(reason, StopReason::DryRunComplete);
        assert!(input.performed().is_empty());
        assert_eq!(planner.calls(), 0);
        assert!(events.iter().any(|e| matches!(e, Event::Simulated { .. })));
    }

    #[tokio::test]
    async fn a_browser_shortcut_in_another_program_goes_to_the_model() {
        let (agent, planner, input, _) = Rig::new(
            ScriptedPlanner::once(vec![turn(vec![done()])]),
            FakeCapture::changing(),
        )
        .focused_on("Untitled - Notepad")
        .agent();
        run(&agent, "go back", Mode::Drive).await;
        assert!(input.performed().is_empty());
        assert_eq!(planner.calls(), 1);
    }

    #[tokio::test]
    async fn a_browser_shortcut_acts_when_a_browser_is_in_front() {
        let (agent, planner, input, _) =
            Rig::new(ScriptedPlanner::once(vec![]), FakeCapture::changing())
                .focused_on("Inbox - Google Chrome")
                .agent();
        let (reason, _) = run(&agent, "go back", Mode::Drive).await;
        assert!(matches!(reason, StopReason::Done(_)));
        assert_eq!(input.performed().len(), 1);
        assert_eq!(planner.calls(), 0);
    }

    #[tokio::test]
    async fn shortcuts_still_pass_through_the_safety_gate() {
        // In a permission window the gate wants the user's say for any action. The shortcut steps
        // aside, so the model's normal path (which knows how to ask) takes over and nothing is pressed.
        let (agent, planner, input, _) = Rig::new(
            ScriptedPlanner::once(vec![turn(vec![done()])]),
            FakeCapture::changing(),
        )
        .focused_on("User Account Control")
        .agent();
        run(&agent, "scroll down", Mode::Drive).await;
        assert!(input.performed().is_empty(), "nothing is pressed unasked");
        assert_eq!(planner.calls(), 1);
    }

    #[tokio::test]
    async fn longer_goals_are_not_quick_actions() {
        let (agent, planner, _, launcher) = Rig::new(
            ScriptedPlanner::once(vec![turn(vec![done()])]),
            FakeCapture::changing(),
        )
        .agent();
        run(&agent, "open notepad and type hello", Mode::Drive).await;
        assert!(launcher.launched().is_empty());
        assert_eq!(planner.calls(), 1);
    }

    // --- Stale plans ---

    #[tokio::test]
    async fn a_plan_made_for_a_screen_that_has_since_changed_is_not_carried_out() {
        // The screenshot is black (0); by the time the model answers, the screen is white.
        let capture = FakeCapture::frozen().with_glances(vec![Thumbnail::uniform(250)]);
        let (agent, planner, input, _) = Rig::new(
            ScriptedPlanner::once(vec![turn(vec![click()]), turn(vec![done()])]),
            capture,
        )
        .agent();
        let (reason, _) = run(&agent, "goal", Mode::Drive).await;
        assert!(matches!(reason, StopReason::Done(_)));
        assert!(
            input.performed().is_empty(),
            "the stale click must not happen"
        );
        assert_eq!(planner.calls(), 2, "the model was asked again");
        let notes = planner.notes_per_call();
        assert!(
            notes[1]
                .iter()
                .any(|note| note.contains("changed while you were planning"))
        );
    }

    #[tokio::test]
    async fn a_screen_that_never_stops_changing_is_eventually_acted_on() {
        // Every look shows a different screen, so every plan looks stale.
        let capture = FakeCapture::frozen().with_glances(
            (0..50)
                .map(|n| Thumbnail::uniform(if n % 2 == 0 { 250 } else { 100 }))
                .collect(),
        );
        let (agent, _, input, _) =
            Rig::new(ScriptedPlanner::repeating(vec![click()]), capture).agent();
        let (_, _) = run(&agent, "goal", Mode::Drive).await;
        assert!(
            !input.performed().is_empty(),
            "after a few stale plans the next one must be carried out"
        );
    }

    // --- Progress check ---

    #[tokio::test]
    async fn a_confident_progress_check_ends_the_run_before_the_next_action() {
        let (agent, _, input, _) = Rig::new(
            ScriptedPlanner::once(vec![turn(vec![click()]), turn(vec![click()])]),
            FakeCapture::changing().reacting(),
        )
        .judged_by(FakeJudge::saying(true, 0.95, "The goal is on screen."))
        .agent();
        let (reason, _) = run(&agent, "goal", Mode::Drive).await;
        assert_eq!(reason, StopReason::Done("The goal is on screen.".into()));
        // Turn 1 acted (there was nothing to check yet); the verdict ended the run in turn 2.
        assert_eq!(input.performed().len(), 1);
    }

    #[tokio::test(start_paused = true)]
    async fn a_slow_progress_check_never_delays_the_first_action() {
        let (agent, _, input, _) = Rig::new(
            ScriptedPlanner::once(vec![
                turn(vec![click()]),
                turn(vec![click()]),
                turn(vec![done()]),
            ]),
            FakeCapture::changing().reacting(),
        )
        .judged_by(FakeJudge::never_answers())
        .agent();
        let started = Instant::now();
        let (reason, _) = run(&agent, "goal", Mode::Drive).await;
        assert!(matches!(reason, StopReason::Done(_)));
        assert_eq!(input.performed().len(), 2);
        // Nothing waited for the check that never answers (time is paused, so any wait shows).
        assert!(started.elapsed() < Duration::from_millis(100));
    }

    #[tokio::test]
    async fn a_doubtful_progress_check_changes_nothing() {
        let (agent, _, input, _) = Rig::new(
            ScriptedPlanner::once(vec![
                turn(vec![click()]),
                turn(vec![click()]),
                turn(vec![done()]),
            ]),
            FakeCapture::changing().reacting(),
        )
        .judged_by(FakeJudge::saying(true, 0.3, "maybe"))
        .agent();
        let (reason, _) = run(&agent, "goal", Mode::Drive).await;
        assert!(matches!(reason, StopReason::Done(_)));
        assert_eq!(input.performed().len(), 2);
    }

    // --- Taking over ---

    #[tokio::test]
    async fn a_user_takeover_is_reported_instead_of_a_plain_stop() {
        let takeover = Takeover::default();
        let mut rig = Rig::new(ScriptedPlanner::once(vec![]), FakeCapture::changing());
        rig.parts.planner = Arc::new(HangingPlanner);
        let (agent, ..) = rig.agent();
        let agent = agent.with_takeover(takeover.clone());
        let (tx, _rx) = mpsc::channel(64);
        let cancel = CancellationToken::new();
        let hook = cancel.clone();
        let (reason, ()) = tokio::join!(agent.run("goal", Mode::Drive, &tx, &cancel), async move {
            takeover.signal();
            hook.cancel();
        });
        assert_eq!(reason, StopReason::UserTookOver);
    }

    #[test]
    fn notes_describe_what_the_model_could_not_see() {
        let mut turn = TurnSummary::default();
        turn.blocked.push("click 1 1".into());
        turn.replanned = true;
        let notes = notes_about(&turn, Some(ScreenReaction::Unchanged));
        assert_eq!(notes.len(), 3);
        assert!(notes_about(&TurnSummary::default(), Some(ScreenReaction::Settled)).is_empty());
    }

    #[test]
    fn only_the_latest_actions_are_remembered() {
        let mut memory = RunMemory::default();
        memory.remember_actions((0..30).map(|n| format!("press {n}")).collect());
        assert_eq!(memory.actions_taken.len(), MAX_ACTION_HISTORY);
        assert_eq!(
            memory.actions_taken.first().map(String::as_str),
            Some("press 18")
        );
        assert_eq!(
            memory.actions_taken.last().map(String::as_str),
            Some("press 29")
        );
    }

    #[test]
    fn progress_is_only_checked_after_acting_on_a_screen_that_reacted() {
        let mut memory = RunMemory::default();
        assert!(!memory.worth_checking_progress(), "nothing done yet");
        memory.remember_actions(vec!["click 1 1".into()]);
        assert!(memory.worth_checking_progress());
        memory.last_reaction = Some(ScreenReaction::Unchanged);
        assert!(
            !memory.worth_checking_progress(),
            "the screen ignored the action"
        );
    }
}
