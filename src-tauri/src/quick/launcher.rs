//! Starting a [`KnownApp`].
//!
//! The real launcher asks Windows to start the program's fixed launch target. Tests use a fake.

use super::apps::KnownApp;
use async_trait::async_trait;
use std::os::windows::process::CommandExt;
use std::process::Command;

/// Windows process flag that keeps the helper console window from flashing on screen.
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

/// Why a program could not be started.
#[derive(Debug, thiserror::Error)]
#[error("could not open {name}: {reason}")]
pub struct LaunchError {
    name: &'static str,
    reason: String,
}

impl LaunchError {
    /// An error for `app`, with a short explanation of what went wrong.
    pub fn new(app: KnownApp, reason: impl Into<String>) -> Self {
        Self {
            name: app.display_name(),
            reason: reason.into(),
        }
    }
}

/// Something that can start a program.
#[async_trait]
pub trait AppLauncher: Send + Sync {
    /// Starts `app` and returns as soon as Windows has accepted the request. The program's
    /// window appears a moment later.
    async fn launch(&self, app: KnownApp) -> Result<(), LaunchError>;
}

/// Starts programs through the Windows shell (`start`), the same way the Run box does.
#[derive(Debug, Default, Clone, Copy)]
pub struct WindowsLauncher;

#[async_trait]
impl AppLauncher for WindowsLauncher {
    async fn launch(&self, app: KnownApp) -> Result<(), LaunchError> {
        let failed = |reason: String| LaunchError::new(app, reason);
        // `start` returns at once; waiting for it is quick but still blocking, so keep it off
        // the async executor.
        let status = tokio::task::spawn_blocking(move || {
            // The empty argument is the window title that `start` expects before the target.
            Command::new("cmd")
                .args(["/C", "start", "", app.launch_target()])
                .creation_flags(CREATE_NO_WINDOW)
                .status()
        })
        .await
        .map_err(|e| failed(e.to_string()))?
        .map_err(|e| failed(e.to_string()))?;

        if status.success() {
            Ok(())
        } else {
            Err(failed(format!("Windows answered {status}")))
        }
    }
}
