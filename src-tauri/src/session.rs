//! The bridge between the user interface and the agent.
//!
//! This module owns the app's shared state (the current run, the saved-key store, the pending
//! confirmation) and the Tauri commands the web view can call. It contains no agent logic: it
//! only wires the interface to [`crate::agent`].

use crate::agent::{Agent, AgentParts, Confirmer, Event, Stepper, Takeover};
use crate::capture::Capture;
use crate::error::AppError;
use crate::input::SendInputDriver;
use crate::models::gemini::GeminiPlanner;
use crate::models::{GeminiConnection, GeminiJudge, ModelError, SharedConnection};
use crate::overlay::{CompanionPreview, DockClearingInput, OverlayStatus, OverlayWindow};
use crate::quick::AppLauncher;
use crate::safety::Mode;
use crate::secrets::SecretStore;
use crate::win::window::SystemForegroundWindow;
use async_trait::async_trait;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};
use tauri::ipc::Channel;
use tauri::{AppHandle, Emitter, State};
use tokio::sync::{mpsc, oneshot};
use tokio_util::sync::CancellationToken;
use url::Url;

/// The only provider supported so far. Provider names are checked against an allow-list so the
/// interface cannot create arbitrary Credential Manager entries.
pub(crate) const PROVIDER_GEMINI: &str = "gemini";
/// Model that plans the actions when the interface does not name one. It accepts the
/// computer-use tool on the live API (see `docs/gemini-contract.md`). The flash-lite model is the
/// default because it answered in seconds while plain `gemini-3.5-flash` stalled for minutes on
/// the same trivial request when this was measured; any model can still be named by the caller.
const DEFAULT_MODEL: &str = "gemini-3.5-flash-lite";
/// Model that answers the small "is the goal already reached?" question. It is a quick yes/no,
/// so the cheapest model is the right one whatever model plans the actions.
pub(crate) const PROGRESS_MODEL: &str = "gemini-3.5-flash-lite";
/// After a run starts, input from the user is ignored for this long. Moving the mouse away from
/// the Start button is not "taking over".
const TAKEOVER_GRACE: Duration = Duration::from_secs(2);
/// Longest goal accepted from the interface.
const MAX_GOAL_LEN: usize = 2_000;
/// Events buffered between the agent and the interface. Bounded on purpose (see the agent).
const EVENT_BUFFER: usize = 64;

/// Stops listening to the microphone. A trait so the shared stop path can be tested without a
/// microphone.
pub trait VoiceStop: Send + Sync {
    /// Stops any listening and returns whether anything was listening.
    fn stop_everything(&self) -> bool;
}

/// A run that is in progress (or has just finished).
struct ActiveRun {
    cancel: CancellationToken,
    handle: tauri::async_runtime::JoinHandle<()>,
    /// Set (before cancelling) when the user grabs the mouse or keyboard.
    takeover: Takeover,
    /// Only a run that really acts can be taken over; a dry run touches nothing.
    interruptible: bool,
    started: Instant,
    /// Set by the run itself when the agent has stopped, so an old run that is still in the slot
    /// is not mistaken for one that is going.
    finished: Arc<AtomicBool>,
}

impl ActiveRun {
    fn is_running(&self) -> bool {
        !self.finished.load(Ordering::Acquire)
    }
}

/// Whether the user has agreed, in this session of the app, to let BlueDive click and type for
/// real. The agreement is asked for in the dashboard. The core keeps the answer and checks it for
/// every run, so no window can start a run that acts on its own say-so.
#[derive(Debug, Default)]
struct ActingConsent(AtomicBool);

impl ActingConsent {
    fn grant(&self) {
        self.0.store(true, Ordering::Release);
    }

    fn is_granted(&self) -> bool {
        self.0.load(Ordering::Acquire)
    }
}

type RunSlot = Arc<Mutex<Option<ActiveRun>>>;
type ConfirmSlot = Arc<Mutex<Option<oneshot::Sender<bool>>>>;

/// Shared application state, registered with Tauri once at startup.
pub struct AppState {
    secrets: Arc<dyn SecretStore>,
    /// One screen-capture session shared by every run, so it is not set up again each time.
    capture: Arc<dyn Capture>,
    launcher: Arc<dyn AppLauncher>,
    /// Stopping a run also stops listening, so every stop key ends everything at once.
    voice: Arc<dyn VoiceStop>,
    /// One Gemini connection reused by every run, so the secure handshake is not repeated.
    connection: SharedConnection,
    acting_consent: ActingConsent,
    /// The mode goals use, chosen from the dashboard or the Dock. Kept here so both windows agree.
    selected_mode: Mutex<Mode>,
    /// Held while a run is being started, so two goals arriving together cannot both claim the
    /// run slot (the loser would keep running with no way to stop it).
    start_lock: tokio::sync::Mutex<()>,
    run: RunSlot,
    confirm: ConfirmSlot,
    step: ConfirmSlot,
}

impl AppState {
    pub fn new(
        secrets: Arc<dyn SecretStore>,
        capture: Arc<dyn Capture>,
        launcher: Arc<dyn AppLauncher>,
        voice: Arc<dyn VoiceStop>,
    ) -> Self {
        Self {
            secrets,
            capture,
            launcher,
            voice,
            connection: SharedConnection::default(),
            acting_consent: ActingConsent::default(),
            selected_mode: Mutex::new(Mode::default()),
            start_lock: tokio::sync::Mutex::new(()),
            run: Arc::default(),
            confirm: Arc::default(),
            step: Arc::default(),
        }
    }

    /// Opens the connection to Gemini ahead of the run that is about to follow, for example while
    /// the user is still speaking. Best effort: with no key or no network the run itself will
    /// report the problem, so nothing is shown here.
    pub async fn warm_up_connection(&self) {
        let Ok(Some(key)) = self.secrets.get(PROVIDER_GEMINI) else {
            return;
        };
        let Ok(base_url) = Url::parse(GeminiConnection::DEFAULT_BASE_URL) else {
            return;
        };
        let Ok(connection) = self.connection.get_or_build(key, base_url) else {
            return;
        };
        if let Err(error) = connection.warm_up().await {
            tracing::debug!(%error, "could not warm up the Gemini connection");
        }
    }

    /// A handle that can cancel the current run from any thread (used by the Esc-twice hook).
    pub fn stop_handler(&self) -> impl Fn() + Send + 'static {
        let run = Arc::clone(&self.run);
        let voice = Arc::clone(&self.voice);
        move || {
            voice.stop_everything();
            cancel_current(&run);
        }
    }

    /// Cancels the run that is going and stops listening, exactly as the Stop button does.
    /// Returns whether either was going, so the caller can tell "stopped something" from "nothing
    /// was happening".
    pub fn stop_current_run(&self) -> bool {
        // Both are always stopped: `||` would skip the second when the first was going.
        let stopped_listening = self.voice.stop_everything();
        let stopped_run = cancel_current(&self.run);
        stopped_listening || stopped_run
    }

    /// Whether an agent run is going right now.
    pub fn is_run_active(&self) -> bool {
        self.run
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .as_ref()
            .is_some_and(ActiveRun::is_running)
    }

    /// A handle for the input hook to call when the user touches the mouse or keyboard. It
    /// stops the current run if the user really took over (see [`should_take_over`]).
    pub fn takeover_handler(&self) -> impl Fn() + Send + 'static {
        let run = Arc::clone(&self.run);
        let confirm = Arc::clone(&self.confirm);
        move || {
            let confirming = confirm
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .is_some();
            if let Some(active) = run.lock().unwrap_or_else(PoisonError::into_inner).as_ref()
                && should_take_over(active.interruptible, active.started.elapsed(), confirming)
            {
                active.takeover.signal();
                active.cancel.cancel();
            }
        }
    }

    /// Cancels the current run (if any) and waits for it to finish.
    async fn stop_and_wait(&self) {
        let previous = self
            .run
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .take();
        if let Some(active) = previous {
            active.cancel.cancel();
            // The run ends promptly after cancellation; its result is not interesting here.
            let _ = active.handle.await;
        }
    }
}

/// Decides whether user input should stop a run. Not while the run is only simulating, not in
/// the first moments (the user's hand is still leaving the Start button), and never while a
/// confirmation is open (answering it needs the mouse).
fn should_take_over(interruptible: bool, run_age: Duration, confirming: bool) -> bool {
    interruptible && !confirming && run_age >= TAKEOVER_GRACE
}

/// The one way to stop a run. The Stop button, Esc twice and the Dock hotkey all end here, so
/// they cancel exactly the same things. Returns whether a run was going.
fn cancel_current(run: &RunSlot) -> bool {
    match run.lock().unwrap_or_else(PoisonError::into_inner).as_ref() {
        Some(active) if active.is_running() => {
            active.cancel.cancel();
            true
        }
        _ => false,
    }
}

/// Waits until the interface sends a yes or a no through `slot`. Cancelling counts as no, and
/// the slot is always left empty afterwards.
async fn wait_for_answer(slot: &ConfirmSlot, cancel: &CancellationToken) -> bool {
    let (sender, receiver) = oneshot::channel();
    // Replacing an older sender (there should never be one) makes its waiter see `false`.
    *slot.lock().unwrap_or_else(PoisonError::into_inner) = Some(sender);
    let answer = tokio::select! {
        biased;
        () = cancel.cancelled() => false,
        answer = receiver => answer.unwrap_or(false),
    };
    *slot.lock().unwrap_or_else(PoisonError::into_inner) = None;
    answer
}

/// Hands the answer of a button press to whoever is waiting for it. Nobody waiting is fine:
/// the agent may have timed out in the meantime.
fn deliver_answer(slot: &ConfirmSlot, answer: bool) {
    let sender = slot.lock().unwrap_or_else(PoisonError::into_inner).take();
    if let Some(sender) = sender {
        let _ = sender.send(answer);
    }
}

/// Asks the user through the interface: the agent emits `needsConfirm`, then waits here until
/// the interface calls [`answer_confirm`].
struct ChannelConfirmer {
    slot: ConfirmSlot,
}

#[async_trait]
impl Confirmer for ChannelConfirmer {
    async fn confirm(&self, _command: &str, _reason: &str, cancel: &CancellationToken) -> bool {
        wait_for_answer(&self.slot, cancel).await
    }
}

/// Waits for Next in the one-step-at-a-time mode: the agent emits `needsStep`, then waits here
/// until the interface calls [`answer_step`].
struct ChannelStepper {
    slot: ConfirmSlot,
}

#[async_trait]
impl Stepper for ChannelStepper {
    async fn wait_for_next(&self, _command: &str, cancel: &CancellationToken) -> bool {
        wait_for_answer(&self.slot, cancel).await
    }
}

/// The event that carries every run event to the dashboard, whichever window started the run.
const RUN_EVENT: &str = "run-event";
/// Sent to every window when the selected mode changes. Its payload is the new mode.
const MODE_SELECTED_EVENT: &str = "mode-selected";

/// The window that shows the run log.
const DASHBOARD_WINDOW_LABEL: &str = "main";

/// Everywhere a run's events go: the caller that started the run, the Dock, and the dashboard.
struct EventDestinations {
    app: AppHandle,
    on_event: Channel<Event>,
    overlay: OverlayWindow,
}

/// Runs the agent and forwards its events to every destination. All halves finish before this
/// returns, so no task is left behind.
async fn run_and_forward(
    agent: Agent,
    goal: String,
    mode: Mode,
    destinations: EventDestinations,
    cancel: CancellationToken,
    finished: Arc<AtomicBool>,
) {
    let EventDestinations {
        app,
        on_event,
        overlay,
    } = destinations;
    let (sender, mut receiver) = mpsc::channel::<Event>(EVENT_BUFFER);
    let forwarder = tauri::async_runtime::spawn(async move {
        while let Some(event) = receiver.recv().await {
            // The Dock is a courtesy: if it cannot be updated, the run carries on.
            if let Some(status) = OverlayStatus::from_event(&event)
                && let Err(error) = overlay.publish(&status)
            {
                tracing::warn!(%error, "could not update the overlay");
            }
            // The dashboard's log is a courtesy too: it may be closed or not loaded yet.
            if let Err(error) = app.emit_to(DASHBOARD_WINDOW_LABEL, RUN_EVENT, &event) {
                tracing::debug!(%error, "the dashboard could not be told about a run event");
            }
            // If the interface is gone there is nobody to tell: stop forwarding. Dropping the
            // receiver then makes the agent's next send fail, which ends the run.
            if on_event.send(event).is_err() {
                break;
            }
        }
    });
    agent.run(&goal, mode, &sender, &cancel).await;
    finished.store(true, Ordering::Release);
    drop(sender);
    let _ = forwarder.await;
}

/// Records that the user accepted the warning about clicking and typing, in the dashboard.
#[tauri::command]
pub fn grant_acting_consent(state: State<'_, AppState>) {
    state.acting_consent.grant();
}

/// Whether the user has agreed to acting modes, so the Dock can offer them.
#[tauri::command]
pub fn is_acting_consented(state: State<'_, AppState>) -> bool {
    state.acting_consent.is_granted()
}

/// The mode goals use right now.
#[tauri::command]
pub fn get_selected_mode(state: State<'_, AppState>) -> Mode {
    *state
        .selected_mode
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
}

/// Chooses the mode goals use, and tells every window so the dashboard and the Dock agree.
/// A mode that acts is refused until the user has agreed to it.
#[tauri::command]
pub fn select_mode(app: AppHandle, state: State<'_, AppState>, mode: Mode) -> Result<(), AppError> {
    if mode.acts() && !state.acting_consent.is_granted() {
        return Err(AppError::Message(
            "Allow BlueDive to click and type in the dashboard first.".into(),
        ));
    }
    *state
        .selected_mode
        .lock()
        .unwrap_or_else(PoisonError::into_inner) = mode;
    if let Err(error) = app.emit(MODE_SELECTED_EVENT, mode) {
        // The choice is saved either way; a window that missed the news reads it when it opens.
        tracing::warn!(%error, "could not tell the windows about the new mode");
    }
    Ok(())
}

/// Starts a run. Any run already in progress is stopped first.
#[tauri::command]
pub async fn start_run(
    app: AppHandle,
    state: State<'_, AppState>,
    goal: String,
    mode: Mode,
    model: Option<String>,
    on_event: Channel<Event>,
) -> Result<(), AppError> {
    let goal = goal.trim().to_string();
    if goal.is_empty() {
        return Err(AppError::Message(
            "Type what you want BlueDive to do first.".into(),
        ));
    }
    if goal.len() > MAX_GOAL_LEN {
        return Err(AppError::Message(format!(
            "The goal is too long (limit {MAX_GOAL_LEN} characters)."
        )));
    }

    if mode.acts() && !state.acting_consent.is_granted() {
        return Err(AppError::Message(
            "Doing things for real needs your agreement first. Turn it on in the dashboard.".into(),
        ));
    }

    let key = state
        .secrets
        .get(PROVIDER_GEMINI)?
        .ok_or(ModelError::MissingKey)?;
    let base_url = Url::parse(GeminiConnection::DEFAULT_BASE_URL)
        .map_err(|error| AppError::Message(error.to_string()))?;
    let model = model
        .filter(|model_name| !model_name.trim().is_empty())
        .unwrap_or_else(|| DEFAULT_MODEL.to_string());
    let connection = state.connection.get_or_build(key, base_url)?;
    let planner = GeminiPlanner::new(Arc::clone(&connection), model);
    let judge = GeminiJudge::new(connection, PROGRESS_MODEL);

    // From here until the new run is in the slot, no other start may begin. A second goal waits,
    // then stops this run and replaces it, as intended.
    let _starting = state.start_lock.lock().await;
    state.stop_and_wait().await;

    let takeover = Takeover::default();
    let overlay = OverlayWindow::new(app.clone());
    let agent = Agent::new(AgentParts {
        planner: Arc::new(planner),
        judge: Arc::new(judge),
        capture: Arc::clone(&state.capture),
        // The Dock steps aside for any mouse action that would land on it.
        input: Arc::new(DockClearingInput::new(
            SendInputDriver::new(),
            overlay.clone(),
        )),
        confirmer: Arc::new(ChannelConfirmer {
            slot: Arc::clone(&state.confirm),
        }),
        stepper: Arc::new(ChannelStepper {
            slot: Arc::clone(&state.step),
        }),
        launcher: Arc::clone(&state.launcher),
        window: Arc::new(SystemForegroundWindow),
        preview: Arc::new(CompanionPreview::new(app.clone())),
    })
    .with_takeover(takeover.clone());
    let cancel = CancellationToken::new();
    // Show the Dock right away, so the user sees that BlueDive heard them.
    if let Err(error) = overlay
        .reveal()
        .and_then(|()| overlay.publish(&OverlayStatus::starting()))
    {
        tracing::warn!(%error, "could not show the overlay");
    }
    let finished = Arc::new(AtomicBool::new(false));
    let handle = tauri::async_runtime::spawn(run_and_forward(
        agent,
        goal,
        mode,
        EventDestinations {
            app: app.clone(),
            on_event,
            overlay,
        },
        cancel.clone(),
        Arc::clone(&finished),
    ));
    *state.run.lock().unwrap_or_else(PoisonError::into_inner) = Some(ActiveRun {
        cancel,
        handle,
        takeover,
        interruptible: mode == Mode::Drive,
        started: Instant::now(),
        finished,
    });
    Ok(())
}

/// Stops the current run, if any.
#[tauri::command]
pub fn stop_run(state: State<'_, AppState>) {
    state.stop_current_run();
}

/// Delivers the user's yes or no to a pending confirmation.
#[tauri::command]
pub fn answer_confirm(state: State<'_, AppState>, approve: bool) {
    deliver_answer(&state.confirm, approve);
}

/// Delivers the user's Next (true) or Stop (false) to a run that is waiting between steps.
#[tauri::command]
pub fn answer_step(state: State<'_, AppState>, next: bool) {
    deliver_answer(&state.step, next);
}

fn check_provider(provider: &str) -> Result<(), AppError> {
    if provider == PROVIDER_GEMINI {
        Ok(())
    } else {
        Err(AppError::Message(format!("Unknown provider `{provider}`.")))
    }
}

/// Saves an API key in the Windows Credential Manager.
#[tauri::command]
pub fn save_key(state: State<'_, AppState>, provider: String, key: String) -> Result<(), AppError> {
    check_provider(&provider)?;
    state.secrets.set(&provider, &key)?;
    Ok(())
}

/// Tells the interface whether a key is saved. The key itself is never sent to the interface.
#[tauri::command]
pub fn has_key(state: State<'_, AppState>, provider: String) -> Result<bool, AppError> {
    check_provider(&provider)?;
    Ok(state.secrets.get(&provider)?.is_some())
}

/// Removes a saved API key.
#[tauri::command]
pub fn delete_key(state: State<'_, AppState>, provider: String) -> Result<(), AppError> {
    check_provider(&provider)?;
    state.secrets.delete(&provider)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn acting_consent_starts_off_and_stays_on_once_granted() {
        let consent = ActingConsent::default();
        assert!(!consent.is_granted());
        consent.grant();
        assert!(consent.is_granted());
    }

    #[test]
    fn user_input_stops_a_driving_run_after_the_grace_period() {
        assert!(should_take_over(true, TAKEOVER_GRACE, false));
    }

    #[test]
    fn user_input_is_ignored_in_the_first_moments_of_a_run() {
        assert!(!should_take_over(true, Duration::from_millis(500), false));
    }

    #[test]
    fn user_input_never_stops_a_run_that_only_simulates() {
        assert!(!should_take_over(false, Duration::from_secs(60), false));
    }

    #[test]
    fn user_input_never_stops_a_run_that_is_waiting_for_an_answer() {
        assert!(!should_take_over(true, Duration::from_secs(60), true));
    }

    /// Counts how often it was asked to stop, and says it was listening the first time.
    struct FakeVoice {
        was_listening: AtomicBool,
        stops: std::sync::atomic::AtomicUsize,
    }

    impl VoiceStop for FakeVoice {
        fn stop_everything(&self) -> bool {
            self.stops.fetch_add(1, Ordering::SeqCst);
            self.was_listening.swap(false, Ordering::SeqCst)
        }
    }

    fn state_with(voice: Arc<FakeVoice>) -> AppState {
        AppState::new(
            Arc::new(crate::secrets::MemoryStore::default()),
            Arc::new(crate::testing::FakeCapture::changing()),
            Arc::new(crate::testing::FakeLauncher::default()),
            voice,
        )
    }

    fn fake_voice(was_listening: bool) -> Arc<FakeVoice> {
        Arc::new(FakeVoice {
            was_listening: AtomicBool::new(was_listening),
            stops: std::sync::atomic::AtomicUsize::new(0),
        })
    }

    #[test]
    fn stopping_the_run_also_stops_voice() {
        let voice = fake_voice(true);
        let state = state_with(Arc::clone(&voice));
        assert!(
            state.stop_current_run(),
            "it was listening, so something stopped"
        );
        assert_eq!(voice.stops.load(Ordering::SeqCst), 1);
    }

    #[test]
    fn stopping_when_nothing_is_going_reports_that_nothing_stopped() {
        let voice = fake_voice(false);
        let state = state_with(Arc::clone(&voice));
        assert!(!state.stop_current_run());
        assert_eq!(
            voice.stops.load(Ordering::SeqCst),
            1,
            "voice is always asked"
        );
        assert!(!state.is_run_active());
    }

    #[test]
    fn the_esc_twice_stop_handler_also_stops_voice() {
        let voice = fake_voice(true);
        let state = state_with(Arc::clone(&voice));
        (state.stop_handler())();
        assert_eq!(voice.stops.load(Ordering::SeqCst), 1);
    }

    #[test]
    fn only_known_providers_are_accepted() {
        assert!(check_provider("gemini").is_ok());
        assert!(check_provider("../../evil").is_err());
    }

    #[tokio::test]
    async fn confirmer_returns_the_users_answer_and_clears_the_slot() {
        let slot = ConfirmSlot::default();
        let confirmer = ChannelConfirmer {
            slot: Arc::clone(&slot),
        };
        let cancel = CancellationToken::new();
        let waiting = confirmer.confirm("click 1 1", "why", &cancel);
        let answering = async {
            // Wait until the confirmer has registered itself, then answer yes.
            loop {
                if let Some(sender) = slot.lock().unwrap().take() {
                    let _ = sender.send(true);
                    break;
                }
                tokio::task::yield_now().await;
            }
        };
        let (answer, ()) = tokio::join!(waiting, answering);
        assert!(answer);
        assert!(slot.lock().unwrap().is_none());
    }

    #[tokio::test]
    async fn the_stepper_waits_for_next_and_stop_says_no() {
        let slot = ConfirmSlot::default();
        let stepper = ChannelStepper {
            slot: Arc::clone(&slot),
        };
        let cancel = CancellationToken::new();
        let waiting = stepper.wait_for_next("click 1 1", &cancel);
        let pressing_stop = async {
            loop {
                if slot.lock().unwrap().is_some() {
                    deliver_answer(&slot, false);
                    break;
                }
                tokio::task::yield_now().await;
            }
        };
        let (pressed_next, ()) = tokio::join!(waiting, pressing_stop);
        assert!(!pressed_next);
        assert!(slot.lock().unwrap().is_none());
    }

    #[tokio::test]
    async fn confirmer_says_no_when_cancelled() {
        let confirmer = ChannelConfirmer {
            slot: ConfirmSlot::default(),
        };
        let cancel = CancellationToken::new();
        cancel.cancel();
        assert!(!confirmer.confirm("click 1 1", "why", &cancel).await);
    }
}
