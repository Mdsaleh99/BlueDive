//! The real input driver: turns [`Command`]s into Windows `SendInput` calls.
//!
//! Every press is recorded in a [`HeldTracker`] so [`Input::release_all`] (and `Drop`) can
//! let go of anything still down if a run is cancelled half-way.

use super::held::{Held, HeldTracker};
use super::keys::{is_extended, vk_code};
use super::{Input, InputError};
use crate::commands::{Button, Command, Direction, Point};
use crate::geometry::ScreenMetrics;
use crate::win::input as os;
use async_trait::async_trait;
use std::time::Duration;
use tokio::time::sleep;

/// Pause between small steps so applications can keep up with the injected events.
const STEP_DELAY: Duration = Duration::from_millis(15);
/// Pause between typed characters.
const TYPE_DELAY: Duration = Duration::from_millis(2);
/// Number of intermediate cursor positions during a drag.
const DRAG_STEPS: i32 = 8;
/// One mouse-wheel notch, in Windows wheel units.
const WHEEL_NOTCH: i32 = 120;
/// How many scroll pixels count as one wheel notch.
const PIXELS_PER_NOTCH: u32 = 100;

/// Sends real mouse and keyboard input to Windows.
#[derive(Debug, Default)]
pub struct SendInputDriver {
    held: HeldTracker,
}

impl SendInputDriver {
    pub fn new() -> Self {
        Self::default()
    }

    fn move_to(&self, metrics: &ScreenMetrics, point: Point) -> Result<(), InputError> {
        let (x, y) = metrics.to_pixels(point);
        os::move_cursor(x, y).map_err(InputError::Os)
    }

    fn mouse_down(&self, button: Button) -> Result<(), InputError> {
        os::mouse_button(button, false).map_err(InputError::Os)?;
        self.held.press(Held::Mouse(button));
        Ok(())
    }

    fn mouse_up(&self, button: Button) -> Result<(), InputError> {
        os::mouse_button(button, true).map_err(InputError::Os)?;
        self.held.release(Held::Mouse(button));
        Ok(())
    }

    fn key_down(&self, vk: u16) -> Result<(), InputError> {
        os::key(vk, false, is_extended(vk)).map_err(InputError::Os)?;
        self.held.press(Held::Key(vk));
        Ok(())
    }

    fn key_up(&self, vk: u16) -> Result<(), InputError> {
        os::key(vk, true, is_extended(vk)).map_err(InputError::Os)?;
        self.held.release(Held::Key(vk));
        Ok(())
    }

    async fn click(
        &self,
        metrics: &ScreenMetrics,
        at: Point,
        button: Button,
        count: u8,
    ) -> Result<(), InputError> {
        self.move_to(metrics, at)?;
        sleep(STEP_DELAY).await;
        for _ in 0..count {
            // Down and up happen back to back (no await between) so a cancel cannot land in
            // the middle of a click.
            self.mouse_down(button)?;
            self.mouse_up(button)?;
            sleep(STEP_DELAY).await;
        }
        Ok(())
    }

    async fn type_text(&self, text: &str) -> Result<(), InputError> {
        for c in text.chars() {
            match c {
                '\n' => self.tap(0x0D)?,
                '\t' => self.tap(0x09)?,
                '\r' => {}
                other => {
                    let mut buffer = [0u16; 2];
                    for unit in other.encode_utf16(&mut buffer) {
                        os::unicode_unit(*unit).map_err(InputError::Os)?;
                    }
                }
            }
            sleep(TYPE_DELAY).await;
        }
        Ok(())
    }

    /// Presses and releases one key immediately.
    fn tap(&self, vk: u16) -> Result<(), InputError> {
        self.key_down(vk)?;
        self.key_up(vk)
    }

    async fn press_chord(&self, keys: &[String]) -> Result<(), InputError> {
        let codes = keys
            .iter()
            .map(|name| vk_code(name).ok_or_else(|| InputError::UnknownKey(name.clone())))
            .collect::<Result<Vec<u16>, _>>()?;
        for vk in &codes {
            self.key_down(*vk)?;
        }
        sleep(STEP_DELAY).await;
        for vk in codes.iter().rev() {
            self.key_up(*vk)?;
        }
        Ok(())
    }

    async fn drag(
        &self,
        metrics: &ScreenMetrics,
        from: Point,
        to: Point,
    ) -> Result<(), InputError> {
        let (x0, y0) = metrics.to_pixels(from);
        let (x1, y1) = metrics.to_pixels(to);
        os::move_cursor(x0, y0).map_err(InputError::Os)?;
        sleep(STEP_DELAY).await;
        self.mouse_down(Button::Left)?;
        for step in 1..=DRAG_STEPS {
            let x = x0 + (x1 - x0) * step / DRAG_STEPS;
            let y = y0 + (y1 - y0) * step / DRAG_STEPS;
            os::move_cursor(x, y).map_err(InputError::Os)?;
            sleep(STEP_DELAY).await;
        }
        self.mouse_up(Button::Left)
    }

    fn scroll(
        &self,
        metrics: &ScreenMetrics,
        at: Point,
        direction: Direction,
        amount: u32,
    ) -> Result<(), InputError> {
        self.move_to(metrics, at)?;
        let notches =
            i32::try_from((amount / PIXELS_PER_NOTCH).max(1)).unwrap_or(i32::MAX / WHEEL_NOTCH);
        let delta = notches.saturating_mul(WHEEL_NOTCH);
        let (delta, horizontal) = match direction {
            Direction::Up => (delta, false),
            Direction::Down => (-delta, false),
            Direction::Right => (delta, true),
            Direction::Left => (-delta, true),
        };
        os::wheel(delta, horizontal).map_err(InputError::Os)
    }
}

#[async_trait]
impl Input for SendInputDriver {
    async fn perform(&self, command: &Command, metrics: &ScreenMetrics) -> Result<(), InputError> {
        match command {
            Command::Click { at, button, count } => self.click(metrics, *at, *button, *count).await,
            Command::Type { text } => self.type_text(text).await,
            Command::Press { keys } => self.press_chord(keys).await,
            Command::Drag { from, to } => self.drag(metrics, *from, *to).await,
            Command::Scroll {
                at,
                direction,
                amount,
            } => self.scroll(metrics, *at, *direction, *amount),
            Command::Wait { .. }
            | Command::Say { .. }
            | Command::Done { .. }
            | Command::Ask { .. } => Ok(()),
        }
    }

    fn release_all(&self) {
        for item in self.held.drain_reversed() {
            let result = match item {
                Held::Key(vk) => os::key(vk, true, is_extended(vk)),
                Held::Mouse(button) => os::mouse_button(button, true),
            };
            if let Err(error) = result {
                tracing::warn!(?item, %error, "could not release a held input");
            }
        }
    }
}

impl Drop for SendInputDriver {
    /// Never leave a key or button stuck down, even if the app shuts down mid-action.
    fn drop(&mut self) {
        self.release_all();
    }
}
