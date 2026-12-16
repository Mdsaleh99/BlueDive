//! Screen capture through the Windows DXGI Desktop Duplication API (via `windows-capture`).
//!
//! One long-lived worker thread owns the duplication session and keeps it open between
//! screenshots. Setting a session up for every screenshot (the first version of this file) cost
//! seconds on a screen that was not changing, because Windows only hands out a frame when
//! something on screen changes.
//!
//! How a screenshot is served:
//! - The worker asks Windows for the newest frame with a very short wait.
//! - If nothing changed since last time, it reuses the copy it already holds: the screen has not
//!   changed, so that copy is still accurate.
//! - Any DXGI error (resolution change, locked screen, lost access) drops the session and
//!   retries once with a fresh one.
//! - After a long idle period the session and its copy are released, so nothing is held between
//!   runs.
//!
//! Everything that touches COM objects stays on the worker thread. The rest of the app only
//! sends a request and awaits the answer, so encoding never blocks the async executor.

use super::{Capture, CaptureError, Frame};
use async_trait::async_trait;
use std::sync::mpsc::{self, RecvTimeoutError};
use std::time::Duration;
use tokio::sync::oneshot;
use windows_capture::dxgi_duplication_api::{
    DxgiDuplicationApi, DxgiDuplicationFormat, Error as DxgiError,
};
use windows_capture::monitor::Monitor;

/// How long to wait for a changed frame when we already hold a copy. Short, because "no change"
/// is a normal answer.
const FRESH_FRAME_WAIT_MS: u32 = 20;
/// How long to wait for the very first frame of a session, when we have nothing to fall back on.
const FIRST_FRAME_WAIT_MS: u32 = 1_000;
/// Release the session after this long without a request.
const IDLE_RELEASE: Duration = Duration::from_secs(60);
/// Tries per screenshot: the second one uses a fresh session after an error.
const ATTEMPTS: u32 = 2;

/// Captures the primary monitor.
#[derive(Debug)]
pub struct DxgiCapture {
    requests: mpsc::Sender<Request>,
}

/// A screenshot request: where to send the answer.
struct Request {
    reply: oneshot::Sender<Result<Frame, CaptureError>>,
}

impl DxgiCapture {
    /// Starts the capture worker. The thread stops by itself when this value is dropped.
    pub fn new() -> Result<Self, CaptureError> {
        let (requests, inbox) = mpsc::channel();
        std::thread::Builder::new()
            .name("bluedive-capture".into())
            .spawn(move || worker(&inbox))
            .map_err(|e| {
                CaptureError::Backend(format!("could not start the capture thread: {e}"))
            })?;
        Ok(Self { requests })
    }
}

#[async_trait]
impl Capture for DxgiCapture {
    async fn grab(&self) -> Result<Frame, CaptureError> {
        let (reply, answer) = oneshot::channel();
        let stopped = || CaptureError::Backend("the capture thread stopped".into());
        self.requests
            .send(Request { reply })
            .map_err(|_| stopped())?;
        answer.await.map_err(|_| stopped())?
    }
}

/// The worker loop: serve requests until the app drops the [`DxgiCapture`].
fn worker(inbox: &mpsc::Receiver<Request>) {
    let mut session: Option<Session> = None;
    loop {
        match inbox.recv_timeout(IDLE_RELEASE) {
            Ok(request) => {
                let result = serve(&mut session);
                // The requester may have been cancelled and stopped listening; that is fine.
                let _ = request.reply.send(result);
            }
            // Idle for a while: give the GPU resources and the screen copy back.
            Err(RecvTimeoutError::Timeout) => session = None,
            Err(RecvTimeoutError::Disconnected) => return,
        }
    }
}

/// Produces one screenshot, reopening the session once if the old one has gone bad.
fn serve(session: &mut Option<Session>) -> Result<Frame, CaptureError> {
    let mut last_error = CaptureError::Timeout;
    for _ in 0..ATTEMPTS {
        if session.is_none() {
            *session = Some(Session::open()?);
        }
        let Some(open) = session.as_mut() else {
            continue;
        };
        match open.screenshot() {
            Ok(frame) => return Ok(frame),
            Err(error) => {
                // Do not trust a session that just failed.
                *session = None;
                last_error = error;
            }
        }
    }
    Err(last_error)
}

/// An open duplication session plus the newest pixels it delivered.
struct Session {
    duplication: DxgiDuplicationApi,
    origin: (i32, i32),
    latest: Option<Pixels>,
}

/// A copy of the whole screen as RGBA bytes.
struct Pixels {
    rgba: Vec<u8>,
    width: u32,
    height: u32,
}

impl Session {
    fn open() -> Result<Self, CaptureError> {
        let monitor = Monitor::primary().map_err(backend)?;
        let origin =
            crate::win::monitor::monitor_origin(monitor.as_raw_hmonitor()).unwrap_or((0, 0));
        // Ask for 8-bit formats only, so the pixels are ready to encode without HDR conversion.
        let duplication = DxgiDuplicationApi::new_options(
            monitor,
            &[DxgiDuplicationFormat::Rgba8, DxgiDuplicationFormat::Bgra8],
        )
        .map_err(backend)?;
        Ok(Self {
            duplication,
            origin,
            latest: None,
        })
    }

    /// Refreshes the held copy if the screen changed, then encodes it.
    fn screenshot(&mut self) -> Result<Frame, CaptureError> {
        let wait = if self.latest.is_some() {
            FRESH_FRAME_WAIT_MS
        } else {
            FIRST_FRAME_WAIT_MS
        };
        match self.duplication.acquire_next_frame(wait) {
            Ok(mut frame) => {
                let buffer = frame.buffer().map_err(backend)?;
                let (width, height, format) = (buffer.width(), buffer.height(), buffer.format());
                let mut scratch = Vec::new();
                let mut rgba = buffer.as_nopadding_buffer(&mut scratch).to_vec();
                if format == DxgiDuplicationFormat::Bgra8 {
                    // Swap blue and red so the bytes are RGBA.
                    for pixel in rgba.as_chunks_mut::<4>().0.iter_mut() {
                        pixel.swap(0, 2);
                    }
                }
                self.latest = Some(Pixels {
                    rgba,
                    width,
                    height,
                });
            }
            // No change since the last frame: the copy we hold is still the current screen.
            Err(DxgiError::Timeout) if self.latest.is_some() => {}
            Err(DxgiError::Timeout) => return Err(CaptureError::Timeout),
            Err(other) => return Err(backend(other)),
        }
        let pixels = self.latest.as_ref().ok_or(CaptureError::Timeout)?;
        Frame::from_rgba(
            pixels.rgba.clone(),
            pixels.width,
            pixels.height,
            self.origin,
        )
    }
}

fn backend(error: impl std::fmt::Display) -> CaptureError {
    CaptureError::Backend(error.to_string())
}
