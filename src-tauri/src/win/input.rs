//! Sending synthetic mouse and keyboard input with `SendInput`.
//!
//! Every event carries [`EVENT_TAG`] in its `dwExtraInfo` field. The Esc-twice hook uses it to
//! ignore BlueDive's own key presses, so the agent can never trigger its own emergency stop.

use crate::commands::Button;
use std::sync::atomic::{AtomicU64, Ordering};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    INPUT, INPUT_0, INPUT_KEYBOARD, INPUT_MOUSE, KEYBD_EVENT_FLAGS, KEYBDINPUT,
    KEYEVENTF_EXTENDEDKEY, KEYEVENTF_KEYUP, KEYEVENTF_UNICODE, MOUSE_EVENT_FLAGS,
    MOUSEEVENTF_HWHEEL, MOUSEEVENTF_LEFTDOWN, MOUSEEVENTF_LEFTUP, MOUSEEVENTF_MIDDLEDOWN,
    MOUSEEVENTF_MIDDLEUP, MOUSEEVENTF_RIGHTDOWN, MOUSEEVENTF_RIGHTUP, MOUSEEVENTF_WHEEL,
    MOUSEINPUT, SendInput, VIRTUAL_KEY,
};
use windows::Win32::UI::WindowsAndMessaging::SetCursorPos;

/// Marks input as coming from BlueDive ("BLUE" in ASCII).
pub const EVENT_TAG: usize = 0x424C_5545;

/// Where BlueDive last put the pointer, packed as `x << 32 | y`. The takeover hook compares real
/// pointer positions with it so BlueDive's own pointer moves are never mistaken for the user's.
/// `u64::MAX` means "never moved it".
static OWN_POINTER_POSITION: AtomicU64 = AtomicU64::new(u64::MAX);

/// Packs a screen position into one value. Negative coordinates (monitors left of or above the
/// primary one) round-trip because the bits are kept as they are.
fn pack_position(x: i32, y: i32) -> u64 {
    (u64::from(x as u32) << 32) | u64::from(y as u32)
}

/// True if the pointer is exactly where BlueDive last moved it.
pub fn is_own_pointer_position(x: i32, y: i32) -> bool {
    OWN_POINTER_POSITION.load(Ordering::Relaxed) == pack_position(x, y)
}

/// Injects a batch of events. Fails if Windows accepted fewer than requested, which happens
/// when the foreground window runs with higher privileges than BlueDive.
fn send(events: &[INPUT]) -> Result<(), String> {
    // SAFETY: `events` is a valid slice of fully initialised INPUT structs, and the size
    // argument is the real size of one INPUT.
    let sent = unsafe { SendInput(events, size_of::<INPUT>() as i32) };
    if sent as usize == events.len() {
        Ok(())
    } else {
        Err(format!(
            "Windows accepted {sent} of {} input events (an administrator window may be blocking input)",
            events.len()
        ))
    }
}

fn keyboard_event(vk: u16, scan: u16, flags: KEYBD_EVENT_FLAGS) -> INPUT {
    INPUT {
        r#type: INPUT_KEYBOARD,
        Anonymous: INPUT_0 {
            ki: KEYBDINPUT {
                wVk: VIRTUAL_KEY(vk),
                wScan: scan,
                dwFlags: flags,
                time: 0,
                dwExtraInfo: EVENT_TAG,
            },
        },
    }
}

fn mouse_event(flags: MOUSE_EVENT_FLAGS, data: u32) -> INPUT {
    INPUT {
        r#type: INPUT_MOUSE,
        Anonymous: INPUT_0 {
            mi: MOUSEINPUT {
                dx: 0,
                dy: 0,
                mouseData: data,
                dwFlags: flags,
                time: 0,
                dwExtraInfo: EVENT_TAG,
            },
        },
    }
}

/// Presses (`up = false`) or releases (`up = true`) a virtual key. `extended` must be true for
/// the arrow, navigation and Delete keys so Windows tells them apart from the numeric keypad.
pub fn key(vk: u16, up: bool, extended: bool) -> Result<(), String> {
    let mut flags = KEYBD_EVENT_FLAGS(0);
    if extended {
        flags |= KEYEVENTF_EXTENDEDKEY;
    }
    if up {
        flags |= KEYEVENTF_KEYUP;
    }
    send(&[keyboard_event(vk, 0, flags)])
}

/// Types one UTF-16 code unit as Unicode text (works for any character, any keyboard layout).
pub fn unicode_unit(unit: u16) -> Result<(), String> {
    send(&[
        keyboard_event(0, unit, KEYEVENTF_UNICODE),
        keyboard_event(0, unit, KEYEVENTF_UNICODE | KEYEVENTF_KEYUP),
    ])
}

/// Presses (`up = false`) or releases (`up = true`) a mouse button at the current cursor.
pub fn mouse_button(button: Button, up: bool) -> Result<(), String> {
    let flags = match (button, up) {
        (Button::Left, false) => MOUSEEVENTF_LEFTDOWN,
        (Button::Left, true) => MOUSEEVENTF_LEFTUP,
        (Button::Right, false) => MOUSEEVENTF_RIGHTDOWN,
        (Button::Right, true) => MOUSEEVENTF_RIGHTUP,
        (Button::Middle, false) => MOUSEEVENTF_MIDDLEDOWN,
        (Button::Middle, true) => MOUSEEVENTF_MIDDLEUP,
    };
    send(&[mouse_event(flags, 0)])
}

/// Turns the mouse wheel. `delta` is in wheel units (120 = one notch); positive scrolls up or
/// right.
pub fn wheel(delta: i32, horizontal: bool) -> Result<(), String> {
    let flags = if horizontal {
        MOUSEEVENTF_HWHEEL
    } else {
        MOUSEEVENTF_WHEEL
    };
    // `mouseData` is declared unsigned but carries a signed value for the wheel.
    send(&[mouse_event(flags, delta as u32)])
}

/// Moves the cursor to an absolute position on the virtual desktop (physical pixels).
pub fn move_cursor(x: i32, y: i32) -> Result<(), String> {
    // Recorded before the move, so the hook that sees the resulting event already knows it is ours.
    OWN_POINTER_POSITION.store(pack_position(x, y), Ordering::Relaxed);
    // `SetCursorPos` can fail without setting a fresh error code, so the text Windows attaches
    // to it may be an unrelated leftover (for example a network message). Say what we know.
    // SAFETY: plain value arguments, no pointers.
    unsafe { SetCursorPos(x, y) }.map_err(|e| {
        format!(
            "Windows would not move the pointer (code {:#010x}). A window that runs as \
             administrator, such as Task Manager, may be in front and blocking input.",
            e.code().0
        )
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn positions_pack_without_colliding() {
        assert_ne!(pack_position(1, 2), pack_position(2, 1));
        assert_ne!(pack_position(-1, 0), pack_position(0, -1));
        assert_eq!(pack_position(-5, 7), pack_position(-5, 7));
    }
}
