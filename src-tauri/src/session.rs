//! The bridge between the user interface and the agent.
//!
//! This module owns the app's shared state (the current run, the saved-key store, the pending
//! confirmation) and the Tauri commands the web view can call. It contains no agent logic: it
//! only wires the interface to [`crate::agent`].

use crate::agent::{Agent, Confirmer, Event};
use crate::capture::DxgiCapture;
use crate::error::AppError;
use crate::input::SendInputDriver;
use crate::models::ModelError;
use crate::models::gemini::GeminiPlanner;
use crate::safety::Mode;
use crate::secrets::SecretStore;
use async_trait::async_trait;
use std::sync::{Arc, Mutex, PoisonError};
use tauri::State;
use tauri::ipc::Channel;
use tokio::sync::{mpsc, oneshot};
use tokio_util::sync::CancellationToken;
use url::Url;

/// The only provider supported so far. Provider names are checked against an allow-list so the
/// interface cannot create arbitrary Credential Manager entries.
const PROVIDER_GEMINI: &str = "gemini";
/// Model used when the interface does not name one. Confirmed (or changed) by the live contract
/// test in `tests/gemini_contract.rs`.
const DEFAULT_MODEL: &str = "gemini-3.5-flash-lite";
/// Longest goal accepted from the interface.
const MAX_GOAL_LEN: usize = 2_000;
/// Events buffered between the agent and the interface. Bounded on purpose (see the agent).
const EVENT_BUFFER: usize = 64;

/// A run that is in progress (or has just finished).
struct ActiveRun {
    cancel: CancellationToken,
    handle: tauri::async_runtime::JoinHandle<()>,
}

type RunSlot = Arc<Mutex<Option<ActiveRun>>>;
type ConfirmSlot = Arc<Mutex<Option<oneshot::Sender<bool>>>>;

/// Shared application state, registered with Tauri once at startup.
pub struct AppState {
    secrets: Arc<dyn SecretStore>,
    run: RunSlot,
    confirm: ConfirmSlot,
}

impl AppState {
    pub fn new(secrets: Arc<dyn SecretStore>) -> Self {
        Self {
            secrets,
            run: Arc::default(),
            confirm: Arc::default(),
        }
    }

    /// A handle that can cancel the current run from any thread (used by the Esc-twice hook).
    pub fn canceller(&self) -> impl Fn() + Send + 'static {
        let run = Arc::clone(&self.run);
        move || cancel_current(&run)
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

fn cancel_current(run: &RunSlot) {
    if let Some(active) = run.lock().unwrap_or_else(PoisonError::into_inner).as_ref() {
        active.cancel.cancel();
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
        let (sender, receiver) = oneshot::channel();
        // Replacing an older sender (there should never be one) makes its waiter see `false`.
        *self.slot.lock().unwrap_or_else(PoisonError::into_inner) = Some(sender);
        let answer = tokio::select! {
            biased;
            () = cancel.cancelled() => false,
            answer = receiver => answer.unwrap_or(false),
        };
        *self.slot.lock().unwrap_or_else(PoisonError::into_inner) = None;
        answer
    }
}

/// Runs the agent and forwards its events to the interface. Both halves finish before this
/// returns, so no task is left behind.
async fn run_and_forward(
    agent: Agent,
    goal: String,
    mode: Mode,
    on_event: Channel<Event>,
    cancel: CancellationToken,
) {
    let (sender, mut receiver) = mpsc::channel::<Event>(EVENT_BUFFER);
    let forwarder = tauri::async_runtime::spawn(async move {
        while let Some(event) = receiver.recv().await {
            // If the interface is gone there is nobody to tell: stop forwarding. Dropping the
            // receiver then makes the agent's next send fail, which ends the run.
            if on_event.send(event).is_err() {
                break;
            }
        }
    });
    agent.run(&goal, mode, &sender, &cancel).await;
    drop(sender);
    let _ = forwarder.await;
}

/// Starts a run. Any run already in progress is stopped first.
#[tauri::command]
pub async fn start_run(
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

    let key = state
        .secrets
        .get(PROVIDER_GEMINI)?
        .ok_or(ModelError::MissingKey)?;
    let base_url = Url::parse(GeminiPlanner::DEFAULT_BASE_URL)
        .map_err(|e| AppError::Message(e.to_string()))?;
    let model = model
        .filter(|m| !m.trim().is_empty())
        .unwrap_or_else(|| DEFAULT_MODEL.to_string());
    let planner = GeminiPlanner::new(key, base_url, model)?;

    state.stop_and_wait().await;

    let agent = Agent::new(
        Arc::new(planner),
        Arc::new(DxgiCapture::new()?),
        Arc::new(SendInputDriver::new()),
        Arc::new(ChannelConfirmer {
            slot: Arc::clone(&state.confirm),
        }),
    );
    let cancel = CancellationToken::new();
    let handle =
        tauri::async_runtime::spawn(run_and_forward(agent, goal, mode, on_event, cancel.clone()));
    *state.run.lock().unwrap_or_else(PoisonError::into_inner) = Some(ActiveRun { cancel, handle });
    Ok(())
}

/// Stops the current run, if any.
#[tauri::command]
pub fn stop_run(state: State<'_, AppState>) {
    cancel_current(&state.run);
}

/// Delivers the user's yes or no to a pending confirmation.
#[tauri::command]
pub fn answer_confirm(state: State<'_, AppState>, approve: bool) {
    let sender = state
        .confirm
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .take();
    if let Some(sender) = sender {
        // The agent may have timed out in the meantime; then nobody is listening, which is fine.
        let _ = sender.send(approve);
    }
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
    async fn confirmer_says_no_when_cancelled() {
        let confirmer = ChannelConfirmer {
            slot: ConfirmSlot::default(),
        };
        let cancel = CancellationToken::new();
        cancel.cancel();
        assert!(!confirmer.confirm("click 1 1", "why", &cancel).await);
    }
}
