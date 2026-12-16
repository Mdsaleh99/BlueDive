//! Reads which window the user is looking at, so the safety gate can judge an action by where it
//! lands.

use crate::safety::ForegroundWindow;
use windows::Win32::UI::WindowsAndMessaging::{
    GetForegroundWindow, GetWindowTextLengthW, GetWindowTextW,
};

/// The real foreground window of the Windows desktop.
pub struct SystemForegroundWindow;

impl ForegroundWindow for SystemForegroundWindow {
    fn title(&self) -> Option<String> {
        // SAFETY: no arguments. A null handle means no window has focus, which is handled below.
        let window = unsafe { GetForegroundWindow() };
        if window.0.is_null() {
            return None;
        }
        // SAFETY: `window` is a handle Windows just gave us. If the window closes in the
        // meantime the call reports a length of 0, which becomes `None`.
        let length = usize::try_from(unsafe { GetWindowTextLengthW(window) }).ok()?;
        if length == 0 {
            return None;
        }
        // One extra slot for the terminating zero that GetWindowTextW always writes.
        let mut buffer = vec![0_u16; length + 1];
        // SAFETY: `buffer` is writable and its length is passed implicitly by the slice.
        let copied = usize::try_from(unsafe { GetWindowTextW(window, &mut buffer) }).ok()?;
        (copied > 0).then(|| String::from_utf16_lossy(&buffer[..copied]))
    }
}
