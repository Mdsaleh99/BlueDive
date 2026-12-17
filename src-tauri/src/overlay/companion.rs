//! The companion window: a see-through, click-through window over the captured monitor where the
//! cursor, ripples and labels for each action are drawn.
//!
//! The window is declared in `tauri.conf.json` (so Windows builds it at startup, not in the
//! middle of a run) and stays hidden until the first action of a run. It never takes the
//! keyboard, never catches a click, and is hidden from screen capture, so the model never sees
//! it and the user's clicks always reach the program underneath.

use crate::agent::preview::{ActionPreview, PreviewAction, PreviewFraming, PreviewKind};
use serde::Serialize;
use tauri::{
    AppHandle, Emitter, Manager, PhysicalPosition, WebviewUrl, WebviewWindow, WebviewWindowBuilder,
};

/// The label that `tauri.conf.json` gives the companion window.
pub const COMPANION_WINDOW_LABEL: &str = "companion";
/// The event that carries one action to draw.
pub const COMPANION_ACTION_EVENT: &str = "companion-action";
/// The event that says the run is over and everything should disappear.
pub const COMPANION_FINISH_EVENT: &str = "companion-finish";

/// Builds the companion window, hidden. Called from the app's setup, after the shared state is
/// registered: windows declared in `tauri.conf.json` are created before setup runs, so a heavier
/// start-up gave the dashboard time to ask for state that did not exist yet.
pub fn create_companion_window(app: &AppHandle) -> tauri::Result<()> {
    WebviewWindowBuilder::new(
        app,
        COMPANION_WINDOW_LABEL,
        WebviewUrl::App("companion.html".into()),
    )
    .title("BlueDive companion")
    .visible(false)
    .transparent(true)
    .decorations(false)
    .shadow(false)
    .resizable(false)
    .maximizable(false)
    .minimizable(false)
    .closable(false)
    .always_on_top(true)
    .skip_taskbar(true)
    .focused(false)
    .focusable(false)
    .build()?;
    Ok(())
}

/// What the companion page is told about an action. Mirrors `CompanionAction` in the interface.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
struct CompanionActionPayload {
    kind: PreviewKind,
    x: Option<i32>,
    y: Option<i32>,
    label: String,
    framing: PreviewFraming,
}

impl CompanionActionPayload {
    /// The page draws in CSS pixels, which are physical pixels divided by the display's scale
    /// (1.5 at 150%), while the agent works in physical pixels. Converting here keeps the cursor
    /// on the spot that is really clicked on a scaled display.
    fn new(action: &PreviewAction, scale_factor: f64) -> Self {
        let to_css_pixels = |physical: i32| (f64::from(physical) / scale_factor).round() as i32;
        Self {
            kind: action.kind,
            x: action.at.map(|point| to_css_pixels(point.x)),
            y: action.at.map(|point| to_css_pixels(point.y)),
            label: action.label.clone(),
            framing: action.framing,
        }
    }
}

/// Draws previews in the companion window.
pub struct CompanionPreview {
    app: AppHandle,
}

impl CompanionPreview {
    pub fn new(app: AppHandle) -> Self {
        Self { app }
    }

    fn window(&self) -> Option<WebviewWindow> {
        self.app.get_webview_window(COMPANION_WINDOW_LABEL)
    }

    /// Covers the captured monitor, switches on the protections, shows the window and sends the
    /// action. Every step is best effort: a refused setting must not stop the run it decorates.
    fn try_show(&self, action: &PreviewAction) -> tauri::Result<()> {
        let Some(window) = self.window() else {
            tracing::warn!("the companion window is missing");
            return Ok(());
        };
        let mut scale_factor = 1.0;
        if let Some(monitor) = window.primary_monitor()? {
            scale_factor = monitor.scale_factor();
            window.set_position(PhysicalPosition::new(
                monitor.position().x,
                monitor.position().y,
            ))?;
            // Exactly the size of the screen the model sees, so a pixel position from the agent
            // is a pixel position in this window.
            window.set_size(*monitor.size())?;
        }
        window.set_ignore_cursor_events(true)?;
        window.set_content_protected(true)?;
        window.show()?;
        window.emit(
            COMPANION_ACTION_EVENT,
            CompanionActionPayload::new(action, scale_factor),
        )?;
        Ok(())
    }
}

impl ActionPreview for CompanionPreview {
    fn show(&self, action: &PreviewAction) {
        if let Err(error) = self.try_show(action) {
            tracing::warn!(%error, "could not show the action on screen");
        }
    }

    fn finish(&self) {
        let Some(window) = self.window() else {
            return;
        };
        if let Err(error) = window
            .emit(COMPANION_FINISH_EVENT, ())
            .and_then(|()| window.hide())
        {
            tracing::warn!(%error, "could not hide the companion");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::agent::preview::PixelPoint;

    #[test]
    fn the_action_payload_uses_the_interface_spelling() {
        let action = PreviewAction {
            kind: PreviewKind::DoubleClick,
            at: Some(PixelPoint { x: 10, y: 20 }),
            label: "Double-click".into(),
            framing: PreviewFraming::WouldDo,
        };
        let json = serde_json::to_value(CompanionActionPayload::new(&action, 1.0)).unwrap();
        assert_eq!(json["kind"], "doubleClick");
        assert_eq!(json["x"], 10);
        assert_eq!(json["framing"], "wouldDo");
    }

    #[test]
    fn a_scaled_display_gets_css_pixels() {
        let action = PreviewAction {
            kind: PreviewKind::Click,
            at: Some(PixelPoint { x: 1500, y: 750 }),
            label: "Click".into(),
            framing: PreviewFraming::Doing,
        };
        let json = serde_json::to_value(CompanionActionPayload::new(&action, 1.5)).unwrap();
        assert_eq!(json["x"], 1000);
        assert_eq!(json["y"], 500);
    }

    #[test]
    fn an_action_without_a_place_has_no_coordinates() {
        let action = PreviewAction {
            kind: PreviewKind::Press,
            at: None,
            label: "Press ctrl+t".into(),
            framing: PreviewFraming::Doing,
        };
        let json = serde_json::to_value(CompanionActionPayload::new(&action, 1.0)).unwrap();
        assert!(json["x"].is_null() && json["y"].is_null());
    }
}
