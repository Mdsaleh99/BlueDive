//! The low-level keyboard and mouse hooks behind the Esc-twice emergency stop and the
//! "user took over" rule.
//!
//! A Windows hook must live on a thread that pumps messages, so [`InputWatcher`] owns one
//! dedicated thread that installs both hooks. Dropping the watcher posts `WM_QUIT` to that
//! thread, which removes the hooks and exits; `Drop` then joins the thread, so nothing is leaked.
//!
//! The hooks only *observe*: they always pass events on, so the user's keys and mouse keep
//! working exactly as before. Input that BlueDive sent itself is recognised and ignored:
//! keyboard events carry [`EVENT_TAG`] or the "injected" flag, and pointer moves match the
//! position BlueDive last set.

use crate::hooks::{EscDetector, TakeoverDetector, UserInput};
use crate::win::input::{EVENT_TAG, is_own_pointer_position};
use std::cell::RefCell;
use std::sync::mpsc;
use std::thread::JoinHandle;
use std::time::Instant;
use windows::Win32::Foundation::{LPARAM, LRESULT, WPARAM};
use windows::Win32::System::Threading::GetCurrentThreadId;
use windows::Win32::UI::WindowsAndMessaging::{
    CallNextHookEx, GetMessageW, KBDLLHOOKSTRUCT, LLKHF_INJECTED, LLMHF_INJECTED, MSG,
    MSLLHOOKSTRUCT, PostThreadMessageW, SetWindowsHookExW, UnhookWindowsHookEx, WH_KEYBOARD_LL,
    WH_MOUSE_LL, WM_KEYDOWN, WM_LBUTTONDOWN, WM_MBUTTONDOWN, WM_MOUSEHWHEEL, WM_MOUSEMOVE,
    WM_MOUSEWHEEL, WM_QUIT, WM_RBUTTONDOWN, WM_SYSKEYDOWN,
};

/// Virtual-key code of the Escape key.
const VK_ESCAPE: u32 = 0x1B;

/// State the hook callbacks need. A hook callback is a plain function with no user data
/// pointer, so it reaches this through a thread-local on the hook thread.
struct HookState {
    escape: EscDetector,
    takeover: TakeoverDetector,
    on_stop: Box<dyn Fn() + Send>,
    on_takeover: Box<dyn Fn() + Send>,
}

thread_local! {
    static STATE: RefCell<Option<HookState>> = const { RefCell::new(None) };
}

/// Feeds one real piece of user input to the takeover detector and fires the callback if the
/// user has taken over.
fn report_user_input(input: UserInput) {
    STATE.with(|cell| {
        if let Some(state) = cell.borrow_mut().as_mut()
            && state.takeover.on_input(input, Instant::now())
        {
            (state.on_takeover)();
        }
    });
}

/// Called by Windows for every key event on the system. It must return quickly.
unsafe extern "system" fn keyboard_hook_proc(code: i32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    // A negative code means "pass it on without looking at it".
    if code >= 0 {
        let message = wparam.0 as u32;
        if message == WM_KEYDOWN || message == WM_SYSKEYDOWN {
            // SAFETY: for WH_KEYBOARD_LL with code >= 0, Windows guarantees `lparam` points to
            // a valid KBDLLHOOKSTRUCT for the duration of this call.
            let event = unsafe { &*(lparam.0 as *const KBDLLHOOKSTRUCT) };
            let ours = event.dwExtraInfo == EVENT_TAG;
            if event.vkCode == VK_ESCAPE {
                // Escape is the emergency stop, not a takeover. Ignore BlueDive's own presses.
                if !ours {
                    STATE.with(|cell| {
                        if let Some(state) = cell.borrow_mut().as_mut()
                            && state.escape.on_escape_down(Instant::now())
                        {
                            (state.on_stop)();
                        }
                    });
                }
            } else if !ours && event.flags.0 & LLKHF_INJECTED.0 == 0 {
                report_user_input(UserInput::Key);
            }
        }
    }
    // Never swallow the key: the user's keys still reach the app they are using.
    // SAFETY: forwarding the unchanged arguments of this callback.
    unsafe { CallNextHookEx(None, code, wparam, lparam) }
}

/// Called by Windows for every mouse event on the system. It must return quickly.
unsafe extern "system" fn mouse_hook_proc(code: i32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    if code >= 0 {
        // SAFETY: for WH_MOUSE_LL with code >= 0, Windows guarantees `lparam` points to a valid
        // MSLLHOOKSTRUCT for the duration of this call.
        let event = unsafe { &*(lparam.0 as *const MSLLHOOKSTRUCT) };
        if event.flags & LLMHF_INJECTED == 0 {
            let input = match wparam.0 as u32 {
                WM_MOUSEMOVE if is_own_pointer_position(event.pt.x, event.pt.y) => None,
                WM_MOUSEMOVE => Some(UserInput::MouseMoved {
                    x: event.pt.x,
                    y: event.pt.y,
                }),
                WM_LBUTTONDOWN | WM_RBUTTONDOWN | WM_MBUTTONDOWN => Some(UserInput::MouseButton),
                WM_MOUSEWHEEL | WM_MOUSEHWHEEL => Some(UserInput::Wheel),
                _ => None,
            };
            if let Some(input) = input {
                report_user_input(input);
            }
        }
    }
    // SAFETY: forwarding the unchanged arguments of this callback.
    unsafe { CallNextHookEx(None, code, wparam, lparam) }
}

/// Owns the hook thread. Dropping it removes the hooks.
pub struct InputWatcher {
    thread_id: u32,
    handle: Option<JoinHandle<()>>,
}

impl InputWatcher {
    /// Installs the hooks on a new thread.
    ///
    /// `on_stop` runs when Escape is pressed twice quickly. `on_takeover` runs when the user
    /// presses a key, clicks, scrolls, or sweeps the mouse. Both run on the hook thread, so
    /// they must be fast and must not block (cancelling a token is ideal).
    pub fn start(
        on_stop: impl Fn() + Send + 'static,
        on_takeover: impl Fn() + Send + 'static,
    ) -> Result<Self, String> {
        let (ready_tx, ready_rx) = mpsc::channel::<Result<u32, String>>();
        let state = HookState {
            escape: EscDetector::default(),
            takeover: TakeoverDetector::default(),
            on_stop: Box::new(on_stop),
            on_takeover: Box::new(on_takeover),
        };
        let handle = std::thread::Builder::new()
            .name("bluedive-input-hook".into())
            .spawn(move || run_hook_thread(state, ready_tx))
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

impl Drop for InputWatcher {
    fn drop(&mut self) {
        // SAFETY: plain value arguments; posting to a thread that already exited just fails.
        let _ = unsafe { PostThreadMessageW(self.thread_id, WM_QUIT, WPARAM(0), LPARAM(0)) };
        if let Some(handle) = self.handle.take() {
            let _ = handle.join();
        }
    }
}

/// Body of the hook thread: install the hooks, pump messages until `WM_QUIT`, remove the hooks.
fn run_hook_thread(state: HookState, ready: mpsc::Sender<Result<u32, String>>) {
    STATE.with(|cell| *cell.borrow_mut() = Some(state));

    // SAFETY: `keyboard_hook_proc` matches the HOOKPROC signature; a global low-level hook
    // needs no module handle and a thread id of 0.
    let keyboard =
        match unsafe { SetWindowsHookExW(WH_KEYBOARD_LL, Some(keyboard_hook_proc), None, 0) } {
            Ok(hook) => hook,
            Err(e) => {
                let _ = ready.send(Err(e.to_string()));
                return;
            }
        };
    // The mouse hook only adds the "user took over" rule, so the app can live without it.
    // SAFETY: as above, for `mouse_hook_proc`.
    let mouse = unsafe { SetWindowsHookExW(WH_MOUSE_LL, Some(mouse_hook_proc), None, 0) }
        .inspect_err(|error| tracing::warn!(%error, "mouse takeover detection is unavailable"))
        .ok();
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

    // SAFETY: each hook was returned by SetWindowsHookExW on this thread and is removed once.
    let _ = unsafe { UnhookWindowsHookEx(keyboard) };
    if let Some(mouse) = mouse {
        // SAFETY: as above.
        let _ = unsafe { UnhookWindowsHookEx(mouse) };
    }
    STATE.with(|cell| *cell.borrow_mut() = None);
}
