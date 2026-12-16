//! The status overlay ("the Dock"): a small animated logo with a status pill and a Stop button,
//! drawn on top of the desktop while BlueDive works.
//!
//! | File        | Responsibility                                                   |
//! |-------------|------------------------------------------------------------------|
//! | `clearance` | Hides the Dock for the instant the agent clicks beneath it       |
//! | `status`    | Which agent event means which Dock state, in plain words         |
//! | `window`    | Where the Dock sits, when it shows, and when clicks pass through |

mod clearance;
mod status;
mod window;

pub use clearance::DockClearingInput;
pub use status::OverlayStatus;
pub use window::OverlayWindow;

use tauri::AppHandle;

/// Hides the Dock. The interface calls this when the Dock's farewell animation has finished.
#[tauri::command]
pub fn hide_overlay(app: AppHandle) {
    if let Err(error) = OverlayWindow::new(app).conceal() {
        tracing::warn!(%error, "could not hide the overlay");
    }
}
