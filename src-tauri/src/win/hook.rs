//! The low-level keyboard hook behind the Esc-twice emergency stop.
//!
//! A Windows hook must live on a thread that pumps messages, so [`EscWatcher`] owns one
//! dedicated thread. Dropping the watcher posts `WM_QUIT` to that thread, which removes the
//! hook and exits; `Drop` then joins the thread, so nothing is leaked.

use crate::hooks::EscDetector;
use crate::win::input::EVENT_TAG;
use std::cell::RefCell;
use std::sync::mpsc;
use std::thread::JoinHandle;
use std::time::Instant;
use windows::Win32::Foundation::{LPARAM, LRESULT, WPARAM};
use windows::Win32::System::Threading::GetCurrentThreadId;
use windows::Win32::UI::WindowsAndMessaging::{
    CallNextHookEx, GetMessageW, KBDLLHOOKSTRUCT, MSG, PostThreadMessageW, SetWindowsHookExW,
    UnhookWindowsHookEx, WH_KEYBOARD_LL, WM_KEYDOWN, WM_QUIT, WM_SYSKEYDOWN,
};

/// Virtual-key code of the Escape key.
const VK_ESCAPE: u32 = 0x1B;

/// State the hook callback needs. A hook callback is a plain function with no user data
/// pointer, so it reaches this through a thread-local on the hook thread.
struct HookState {
    detector: EscDetector,
    on_stop: Box<dyn Fn() + Send>,
}

thread_local! {
    static STATE: RefCell<Option<HookState>> = const { RefCell::new(None) };
}

/// Called by Windows for every key event on the system. It must return quickly.
unsafe extern "system" fn hook_proc(code: i32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    // A negative code means "pass it on without looking at it".
    if code >= 0 {
        let message = wparam.0 as u32;
        if message == WM_KEYDOWN || message == WM_SYSKEYDOWN {
            // SAFETY: for WH_KEYBOARD_LL with code >= 0, Windows guarantees `lparam` points to
            // a valid KBDLLHOOKSTRUCT for the duration of this call.
            let event = unsafe { &*(lparam.0 as *const KBDLLHOOKSTRUCT) };
            // Ignore Escape presses that BlueDive itself injected.
            if event.vkCode == VK_ESCAPE && event.dwExtraInfo != EVENT_TAG {
                STATE.with(|cell| {
                    if let Some(state) = cell.borrow_mut().as_mut()
                        && state.detector.on_escape_down(Instant::now())
                    {
                        (state.on_stop)();
                    }
                });
            }
        }
    }
    // Never swallow the key: the user's Escape still reaches the app they are using.
    // SAFETY: forwarding the unchanged arguments of this callback.
    unsafe { CallNextHookEx(None, code, wparam, lparam) }
}

/// Owns the hook thread. Dropping it removes the hook.
pub struct EscWatcher {
    thread_id: u32,
    handle: Option<JoinHandle<()>>,
}

impl EscWatcher {
    /// Installs the hook on a new thread. `on_stop` runs on that thread when Escape is pressed
    /// twice quickly, so it must be fast and must not block (cancelling a token is ideal).
    pub fn start(on_stop: impl Fn() + Send + 'static) -> Result<Self, String> {
        let (ready_tx, ready_rx) = mpsc::channel::<Result<u32, String>>();
        let handle = std::thread::Builder::new()
            .name("bluedive-esc-hook".into())
            .spawn(move || run_hook_thread(Box::new(on_stop), ready_tx))
            .map_err(|e| e.to_string())?;

        match ready_rx.recv() {
            Ok(Ok(thread_id)) => Ok(Self {
                thread_id,
                handle: Some(handle),
            }),
            Ok(Err(message)) => {
                let _ = handle.join();
                Err(message)
            }
            Err(_) => Err("the hook thread exited before it was ready".into()),
        }
    }
}

impl Drop for EscWatcher {
    fn drop(&mut self) {
        // SAFETY: plain value arguments; posting to a thread that already exited just fails.
        let _ = unsafe { PostThreadMessageW(self.thread_id, WM_QUIT, WPARAM(0), LPARAM(0)) };
        if let Some(handle) = self.handle.take() {
            let _ = handle.join();
        }
    }
}

/// Body of the hook thread: install the hook, pump messages until `WM_QUIT`, remove the hook.
fn run_hook_thread(on_stop: Box<dyn Fn() + Send>, ready: mpsc::Sender<Result<u32, String>>) {
    STATE.with(|cell| {
        *cell.borrow_mut() = Some(HookState {
            detector: EscDetector::default(),
            on_stop,
        });
    });

    // SAFETY: `hook_proc` matches the HOOKPROC signature; a global low-level hook needs no
    // module handle and a thread id of 0.
    let hook = match unsafe { SetWindowsHookExW(WH_KEYBOARD_LL, Some(hook_proc), None, 0) } {
        Ok(hook) => hook,
        Err(e) => {
            let _ = ready.send(Err(e.to_string()));
            return;
        }
    };
    // SAFETY: no arguments.
    let _ = ready.send(Ok(unsafe { GetCurrentThreadId() }));

    let mut message = MSG::default();
    loop {
        // SAFETY: `message` is a valid MSG. GetMessageW returns 0 for WM_QUIT and -1 on error;
        // both must end the loop, otherwise an error would spin forever.
        let status = unsafe { GetMessageW(&mut message, None, 0, 0) };
        if status.0 <= 0 {
            break;
        }
    }

    // SAFETY: `hook` was returned by SetWindowsHookExW on this thread and is removed once.
    let _ = unsafe { UnhookWindowsHookEx(hook) };
    STATE.with(|cell| *cell.borrow_mut() = None);
}
