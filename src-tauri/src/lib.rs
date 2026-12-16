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
//! | `secrets`   | API keys in the Windows Credential Manager                   |
//! | `session`   | Tauri commands and shared state for the interface            |
//! | `win`       | The only place with `unsafe` (raw Windows API calls)         |

mod agent;
mod capture;
mod commands;
mod error;
mod geometry;
mod hooks;
mod input;
mod models;
mod quick;
mod safety;
mod secrets;
mod session;
mod win;

#[cfg(test)]
mod testing;

use capture::DxgiCapture;
use quick::WindowsLauncher;
use secrets::KeyringStore;
use session::AppState;
use std::sync::Arc;
use tauri::Manager;
use tauri_plugin_global_shortcut::{GlobalShortcutExt, ShortcutState};
use win::hook::InputWatcher;

/// Shows or hides the main window. Bound to a global hotkey.
const TOGGLE_SHORTCUT: &str = "Ctrl+Alt+Space";

/// Keeps the input watcher alive for the lifetime of the app; dropping it removes the hooks.
struct InputGuard(#[allow(dead_code)] InputWatcher);

fn toggle_main_window(app: &tauri::AppHandle) {
    let Some(window) = app.get_webview_window("main") else {
        return;
    };
    if window.is_visible().unwrap_or(false) {
        let _ = window.hide();
    } else {
        let _ = window.show();
        let _ = window.set_focus();
    }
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
            let state = AppState::new(
                Arc::new(KeyringStore),
                Arc::new(DxgiCapture::new()?),
                Arc::new(WindowsLauncher),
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

            app.global_shortcut()
                .on_shortcut(TOGGLE_SHORTCUT, |app, _shortcut, event| {
                    if event.state == ShortcutState::Pressed {
                        toggle_main_window(app);
                    }
                })?;
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            session::start_run,
            session::stop_run,
            session::answer_confirm,
            session::save_key,
            session::has_key,
            session::delete_key,
        ])
        .run(tauri::generate_context!())
        .expect("error while running the BlueDive application");
}
