//! BlueDive core.
//!
//! A Windows computer-use agent: it looks at your screen, asks an AI model what to do, checks
//! every action with a safety gate, and then clicks and types for you. See `docs/plan.txt` for
//! the design and `CONTRIBUTING.md` for how to work on it.
//!
//! Module map:
//!
//! | Module      | Responsibility                                               |
//! |-------------|--------------------------------------------------------------|
//! | `commands`  | The one-line command language the whole app speaks           |
//! | `geometry`  | Model grid coordinates to screen pixels                      |
//! | `safety`    | The gate every action must pass                              |
//! | `models`    | AI model adapters (Gemini first)                             |
//! | `capture`   | Screenshots and cheap "did the screen change?" looks         |
//! | `input`     | Mouse and keyboard                                           |
//! | `quick`     | Goals that need no model ("open Notepad")                    |
//! | `agent`     | The turn loop with hard limits                               |
//! | `hooks`     | Esc-twice stop and "the user took over" detection            |
//! | `overlay`   | The Dock: animated logo and status pill on top of the screen |
//! | `secrets`   | API keys in the Windows Credential Manager                   |
//! | `session`   | Tauri commands and shared state for the interface            |
//! | `voice`     | Speaking a goal: microphone, speech-to-text, wake word       |
//! | `win`       | The only place with `unsafe` (raw Windows API calls)         |

mod agent;
mod capture;
mod commands;
mod error;
mod geometry;
mod hooks;
mod input;
mod models;
mod overlay;
mod quick;
mod safety;
mod secrets;
mod session;
mod voice;
mod win;

#[cfg(test)]
mod testing;

use capture::DxgiCapture;
use overlay::{OverlayWindow, create_companion_window};
use quick::WindowsLauncher;
use secrets::KeyringStore;
use session::AppState;
use std::sync::Arc;
use tauri::Manager;
use tauri_plugin_global_shortcut::{GlobalShortcutExt, ShortcutState};
use voice::commands::VOICE_HOLD_SHORTCUT;
use voice::{VoiceState, build_voice_state};
use win::hook::InputWatcher;

/// Summons the Dock, or, if it is already showing, stops the current run and hides it.
const TOGGLE_SHORTCUT: &str = "Ctrl+Alt+Space";

/// Keeps the input watcher alive for the lifetime of the app; dropping it removes the hooks.
struct InputGuard(#[allow(dead_code)] InputWatcher);

/// The Dock's hotkey. While a run is going it does exactly what the Stop button does and leaves
/// the Dock showing "Stopped". With nothing running it hides the Dock if it is showing, or
/// shows it ready for a goal. The same key starts and ends a session, so the user never has to
/// remember two.
fn toggle_dock(app: &tauri::AppHandle) {
    if app.state::<AppState>().stop_current_run() {
        return;
    }
    let dock = OverlayWindow::new(app.clone());
    if dock.is_visible() {
        if let Err(error) = dock.conceal() {
            tracing::warn!(%error, "could not hide the overlay");
        }
    } else if let Err(error) = dock.summon() {
        tracing::warn!(%error, "could not show the overlay");
    }
}

/// Opens the dashboard: the main window, which holds settings and, later, history.
#[tauri::command]
fn open_dashboard(app: tauri::AppHandle) {
    focus_main_window(&app);
}

fn focus_main_window(app: &tauri::AppHandle) {
    if let Some(window) = app.get_webview_window("main") {
        let _ = window.show();
        let _ = window.unminimize();
        let _ = window.set_focus();
    }
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    // Logging goes to the terminal. Secrets are never logged anywhere in the app.
    let _ = tracing_subscriber::fmt()
        .with_max_level(tracing::Level::INFO)
        .try_init();

    tauri::Builder::default()
        // A second launch just brings the existing window forward.
        .plugin(tauri_plugin_single_instance::init(|app, _args, _cwd| {
            focus_main_window(app)
        }))
        .plugin(tauri_plugin_global_shortcut::Builder::new().build())
        .plugin(tauri_plugin_store::Builder::new().build())
        .setup(|app| {
            let secrets = Arc::new(KeyringStore);
            let voice = build_voice_state(app.handle(), secrets.clone())?;
            let state = AppState::new(
                secrets,
                Arc::new(DxgiCapture::new()?),
                Arc::new(WindowsLauncher),
                voice.controller(),
            );

            // Esc pressed twice stops the current run, whatever else is happening. Touching the
            // mouse or keyboard while BlueDive is driving hands control back to the user.
            match InputWatcher::start(state.stop_handler(), state.takeover_handler()) {
                Ok(watcher) => {
                    app.manage(InputGuard(watcher));
                }
                Err(error) => tracing::warn!(%error, "Esc-twice stop is unavailable"),
            }
            app.manage(state);
            app.manage(voice);
            // After the state exists, so the pages that load meanwhile can already use it.
            create_companion_window(app.handle())?;

            app.global_shortcut()
                .on_shortcut(TOGGLE_SHORTCUT, |app, _shortcut, event| {
                    if event.state == ShortcutState::Pressed {
                        toggle_dock(app);
                    }
                })?;

            // Hold Ctrl+Alt+V to talk. If another program owns the key, voice by key is
            // unavailable but everything else (typing, the hands-free button) still works.
            if let Err(error) =
                app.global_shortcut()
                    .on_shortcut(VOICE_HOLD_SHORTCUT, |app, _shortcut, event| {
                        let voice = app.state::<VoiceState>();
                        match event.state {
                            ShortcutState::Pressed => voice.hold_to_talk_pressed(app),
                            ShortcutState::Released => voice.hold_to_talk_released(app),
                        }
                    })
            {
                tracing::warn!(%error, "the hold-to-talk key could not be registered");
            }

            // The Dock is the front door, so it is there from the start.
            if let Err(error) = OverlayWindow::new(app.handle().clone()).summon() {
                tracing::warn!(%error, "could not show the overlay");
            }
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            session::start_run,
            session::stop_run,
            session::grant_acting_consent,
            session::is_acting_consented,
            session::get_selected_mode,
            session::select_mode,
            session::answer_confirm,
            session::answer_step,
            session::save_key,
            session::has_key,
            session::delete_key,
            overlay::hide_overlay,
            open_dashboard,
            voice::commands::get_voice_settings,
            voice::commands::save_voice_settings,
            voice::commands::list_voice_models,
            voice::commands::download_voice_model,
            voice::commands::cancel_voice_model_download,
            voice::commands::remove_voice_model,
            voice::commands::list_input_devices,
            voice::commands::start_hands_free,
            voice::commands::stop_hands_free,
            voice::commands::test_microphone,
        ])
        .run(tauri::generate_context!())
        .expect("error while running the BlueDive application");
}
