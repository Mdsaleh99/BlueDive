//! Controls the Dock's window: where it sits, when it is visible, and when mouse clicks pass
//! through it to the program underneath.
//!
//! The window itself is declared in `tauri.conf.json` (transparent, no frame, always on top,
//! hidden from the taskbar). Everything that changes while the app runs happens here, including
//! whether screen capture can see the Dock: see [`hides_from_screen_capture`].

use super::clearance::PixelRect;
use super::status::{OverlayState, OverlayStatus};
use serde::Serialize;
use tauri::{AppHandle, Emitter, Manager, PhysicalPosition, PhysicalSize, WebviewWindow};
use thiserror::Error;

/// The label that `tauri.conf.json` gives the overlay window.
pub const OVERLAY_WINDOW_LABEL: &str = "overlay";

/// The event the Dock's interface listens to for status updates.
pub const OVERLAY_STATUS_EVENT: &str = "overlay-status";

/// The event that carries the words the user just spoke. The Dock puts them in its text field as
/// if they had been typed, so voice cannot skip the safety gate or the Drive consent.
pub const OVERLAY_TRANSCRIPT_EVENT: &str = "overlay-transcript";

/// The event that carries how loud the user is speaking, for the Dock's listening animation.
pub const OVERLAY_LEVEL_EVENT: &str = "overlay-level";

/// The event that says hands-free listening was turned on or off, including when it turns itself
/// off after a minute of silence.
pub const OVERLAY_HANDS_FREE_EVENT: &str = "overlay-hands-free";

/// Gap between the top edge of the screen and the Dock, in logical pixels.
const TOP_MARGIN_LOGICAL_PIXELS: f64 = 12.0;

/// The payload of [`OVERLAY_TRANSCRIPT_EVENT`]: the words and nothing else.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct TranscriptPayload {
    pub text: String,
}

/// The payload of [`OVERLAY_LEVEL_EVENT`]: a number from 0 (silence) to 1 (loud) and nothing else.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct LevelPayload {
    pub level: f32,
}

/// The payload of [`OVERLAY_HANDS_FREE_EVENT`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct HandsFreePayload {
    pub is_on: bool,
}

/// What can go wrong while controlling the Dock. None of these should ever stop a run.
#[derive(Debug, Error)]
pub enum OverlayError {
    #[error("the overlay window is not available")]
    WindowMissing,
    #[error("no monitor was found to place the overlay on")]
    MonitorMissing,
    #[error("the window system refused the request: {0}")]
    Window(#[from] tauri::Error),
}

/// A handle to the Dock's window. Cheap to clone and safe to use from any thread.
#[derive(Clone)]
pub struct OverlayWindow {
    app: AppHandle,
}

impl OverlayWindow {
    pub fn new(app: AppHandle) -> Self {
        Self { app }
    }

    fn window(&self) -> Result<WebviewWindow, OverlayError> {
        self.app
            .get_webview_window(OVERLAY_WINDOW_LABEL)
            .ok_or(OverlayError::WindowMissing)
    }

    /// Places the Dock at the top centre of the primary monitor and makes it visible.
    /// It is shown without taking keyboard focus, so whatever the user was typing into keeps it.
    pub fn reveal(&self) -> Result<(), OverlayError> {
        let window = self.window()?;
        let monitor = window
            .primary_monitor()?
            .ok_or(OverlayError::MonitorMissing)?;
        let position = top_center_position(
            *monitor.position(),
            *monitor.size(),
            window.outer_size()?,
            monitor.scale_factor(),
        );
        window.set_position(position)?;
        window.show()?;
        Ok(())
    }

    /// Shows the Dock ready for a goal and gives it the keyboard, so the user can start typing.
    pub fn summon(&self) -> Result<(), OverlayError> {
        self.reveal()?;
        self.publish(&OverlayStatus::ready())?;
        self.window()?.set_focus()?;
        Ok(())
    }

    /// Whether the Dock is on screen right now.
    pub fn is_visible(&self) -> bool {
        self.window()
            .and_then(|window| Ok(window.is_visible()?))
            .unwrap_or(false)
    }

    /// Sends a new status to the Dock, and applies the window settings that go with it.
    pub fn publish(&self, status: &OverlayStatus) -> Result<(), OverlayError> {
        let window = self.window()?;
        // These window settings are best effort: if the window system refuses one (an older
        // Windows build, say), the Dock must still show the new status. The capture setting is
        // applied before the status is sent, so the Dock is already hidden when the next
        // capture runs.
        warn_if_failed(
            "hide the Dock from screen capture",
            window.set_content_protected(hides_from_screen_capture(status.state)),
        );
        warn_if_failed(
            "change whether the Dock takes the keyboard",
            window.set_focusable(takes_keyboard_focus(status.state)),
        );
        window.emit(OVERLAY_STATUS_EVENT, status)?;
        Ok(())
    }

    /// Tells the Dock the words the user spoke.
    pub fn publish_transcript(&self, text: String) -> Result<(), OverlayError> {
        Ok(self
            .window()?
            .emit(OVERLAY_TRANSCRIPT_EVENT, TranscriptPayload { text })?)
    }

    /// Tells the Dock how loud the user is speaking.
    pub fn publish_level(&self, level: f32) -> Result<(), OverlayError> {
        Ok(self
            .window()?
            .emit(OVERLAY_LEVEL_EVENT, LevelPayload { level })?)
    }

    /// Tells the Dock that hands-free listening is now on or off.
    pub fn publish_hands_free(&self, is_on: bool) -> Result<(), OverlayError> {
        Ok(self
            .window()?
            .emit(OVERLAY_HANDS_FREE_EVENT, HandsFreePayload { is_on })?)
    }

    /// The screen pixels the Dock covers right now, or `None` when it is not on screen.
    pub fn screen_area(&self) -> Option<PixelRect> {
        let window = self.window().ok()?;
        if !window.is_visible().unwrap_or(false) {
            return None;
        }
        let position = window.outer_position().ok()?;
        let size = window.outer_size().ok()?;
        let width = i32::try_from(size.width).ok()?;
        let height = i32::try_from(size.height).ok()?;
        Some(PixelRect {
            left: position.x,
            top: position.y,
            right: position.x + width - 1,
            bottom: position.y + height - 1,
        })
    }

    /// Hides the Dock and gives back a guard that shows it again when dropped, even if the run
    /// is cancelled in between. Returns `None` if the Dock could not be hidden.
    pub fn hide_until_dropped(&self) -> Option<HiddenDock> {
        self.window().ok()?.hide().ok()?;
        Some(HiddenDock(self.clone()))
    }

    /// Hides the Dock. The interface calls this once its farewell animation has finished.
    pub fn conceal(&self) -> Result<(), OverlayError> {
        self.window()?.hide()?;
        Ok(())
    }
}

/// Shows the Dock again when dropped. Made by [`OverlayWindow::hide_until_dropped`].
pub struct HiddenDock(OverlayWindow);

impl Drop for HiddenDock {
    fn drop(&mut self) {
        if let Err(error) = self.0.window().and_then(|window| Ok(window.show()?)) {
            tracing::warn!(%error, "could not show the overlay again");
        }
    }
}

/// Logs a refused window setting without failing the whole status update.
fn warn_if_failed(what: &str, result: tauri::Result<()>) {
    if let Err(error) = result {
        tracing::warn!(%error, "could not {what}");
    }
}

/// While a run is going the Dock must not appear in screenshots, or the AI would see the Dock
/// on the screen and might try to click it. Hiding it also hides it from the user's own
/// screenshots and recordings, so this is done only for as long as a run is in progress: once
/// the run is over, or before one starts, the Dock can be captured like any other window.
fn hides_from_screen_capture(state: OverlayState) -> bool {
    matches!(
        state,
        OverlayState::Thinking
            | OverlayState::Working
            | OverlayState::NeedsYou
            | OverlayState::NeedsNext
    )
}

/// The Dock takes the keyboard only while it waits for a goal. During a run it must never steal
/// focus from the program BlueDive is working in.
fn takes_keyboard_focus(state: OverlayState) -> bool {
    state == OverlayState::Ready
}

/// The top-left corner that centres a window of `window_size` along the top edge of a monitor.
fn top_center_position(
    monitor_origin: PhysicalPosition<i32>,
    monitor_size: PhysicalSize<u32>,
    window_size: PhysicalSize<u32>,
    scale_factor: f64,
) -> PhysicalPosition<i32> {
    let free_width = i64::from(monitor_size.width) - i64::from(window_size.width);
    let centered_x = i64::from(monitor_origin.x) + free_width / 2;
    let margin = (TOP_MARGIN_LOGICAL_PIXELS * scale_factor).round() as i64;
    PhysicalPosition::new(
        i32::try_from(centered_x).unwrap_or(monitor_origin.x),
        i32::try_from(i64::from(monitor_origin.y) + margin).unwrap_or(monitor_origin.y),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_dock_is_centred_along_the_top_edge() {
        let position = top_center_position(
            PhysicalPosition::new(0, 0),
            PhysicalSize::new(1920, 1080),
            PhysicalSize::new(400, 160),
            1.0,
        );
        assert_eq!(position, PhysicalPosition::new(760, 12));
    }

    #[test]
    fn the_margin_grows_with_the_display_scale() {
        let position = top_center_position(
            PhysicalPosition::new(0, 0),
            PhysicalSize::new(3840, 2160),
            PhysicalSize::new(800, 320),
            2.0,
        );
        assert_eq!(position, PhysicalPosition::new(1520, 24));
    }

    #[test]
    fn a_monitor_to_the_left_of_the_primary_one_keeps_its_offset() {
        let position = top_center_position(
            PhysicalPosition::new(-1920, 0),
            PhysicalSize::new(1920, 1080),
            PhysicalSize::new(400, 160),
            1.0,
        );
        assert_eq!(position, PhysicalPosition::new(-1160, 12));
    }

    #[test]
    fn the_dock_hides_from_capture_only_while_a_run_is_going() {
        for state in [
            OverlayState::Thinking,
            OverlayState::Working,
            OverlayState::NeedsYou,
            OverlayState::NeedsNext,
        ] {
            assert!(hides_from_screen_capture(state), "{state:?}");
        }
        for state in [
            OverlayState::Ready,
            OverlayState::Paused,
            OverlayState::Error,
            OverlayState::Done,
        ] {
            assert!(!hides_from_screen_capture(state), "{state:?}");
        }
    }

    #[test]
    fn listening_neither_takes_the_keyboard_nor_hides_from_capture() {
        // Hold-to-talk starts while the user is typing somewhere else, so the Dock must not steal
        // that focus, and nothing is being driven yet, so there is nothing to hide.
        assert!(!takes_keyboard_focus(OverlayState::Listening));
        assert!(!hides_from_screen_capture(OverlayState::Listening));
    }

    #[test]
    fn a_transcript_event_payload_has_only_a_text_field() {
        let json = serde_json::to_value(TranscriptPayload {
            text: "open notepad".into(),
        })
        .unwrap();
        assert_eq!(json, serde_json::json!({ "text": "open notepad" }));
    }

    #[test]
    fn the_level_event_payload_has_only_a_level_field() {
        let json = serde_json::to_value(LevelPayload { level: 0.5 }).unwrap();
        assert_eq!(json, serde_json::json!({ "level": 0.5 }));
    }

    #[test]
    fn the_hands_free_event_payload_uses_the_interface_spelling() {
        let json = serde_json::to_value(HandsFreePayload { is_on: true }).unwrap();
        assert_eq!(json, serde_json::json!({ "isOn": true }));
    }

    #[test]
    fn only_the_ready_state_takes_the_keyboard() {
        assert!(takes_keyboard_focus(OverlayState::Ready));
        assert!(!takes_keyboard_focus(OverlayState::Working));
        assert!(!takes_keyboard_focus(OverlayState::NeedsYou));
    }
}
