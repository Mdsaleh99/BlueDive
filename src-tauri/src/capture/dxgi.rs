//! Screen capture through the Windows DXGI Desktop Duplication API (via `windows-capture`).
//!
//! One long-lived worker thread owns the duplication session and keeps it open between
//! requests. Opening a session for every screenshot (the first version of this file) cost
//! seconds on a screen that was not changing, because Windows only hands out a frame when
//! something on screen changes.
//!
//! How a request is served:
//! - The worker asks Windows for a newer frame, waiting only a few milliseconds.
//! - If nothing changed since last time, it reuses the pixels it already holds: the screen has
//!   not changed, so those pixels are still accurate.
//! - Any DXGI error (resolution change, locked screen, lost access) drops the session and
//!   retries once with a fresh one.
//! - After a long idle period the session and its pixels are released, so nothing is held
//!   between runs.
//!
//! Everything that touches COM objects stays on the worker thread. The rest of the app sends a
//! request and awaits the answer, so capturing and JPEG encoding never block the async executor.

use super::{Capture, CaptureError, Frame, Thumbnail};
use async_trait::async_trait;
use std::sync::mpsc::{self, RecvTimeoutError};
use std::time::Duration;
use tokio::sync::oneshot;
use windows_capture::dxgi_duplication_api::{
    DxgiDuplicationApi, DxgiDuplicationFormat, Error as DxgiError,
};
use windows_capture::monitor::Monitor;

/// How long to wait for a newer frame when we already hold pixels. Short, because "nothing
/// changed" is a normal answer.
const NEWER_FRAME_WAIT_MS: u32 = 15;
/// How long to wait for the very first frame of a session, when there is nothing to fall back on.
const FIRST_FRAME_WAIT_MS: u32 = 1_000;
/// Release the session after this long without a request.
const IDLE_RELEASE: Duration = Duration::from_secs(60);
/// Tries per request. The second try uses a fresh session after an error.
const ATTEMPTS: u32 = 2;

/// Captures the primary monitor.
#[derive(Debug)]
pub struct DxgiCapture {
    jobs: mpsc::Sender<Job>,
}

/// One request for the worker thread, carrying the channel to answer on.
enum Job {
    Screenshot(oneshot::Sender<Result<Frame, CaptureError>>),
    Glance(oneshot::Sender<Result<Thumbnail, CaptureError>>),
}

impl DxgiCapture {
    /// Starts the capture worker. The thread ends by itself when this value is dropped.
    pub fn new() -> Result<Self, CaptureError> {
        let (jobs, inbox) = mpsc::channel();
        std::thread::Builder::new()
            .name("bluedive-capture".into())
            .spawn(move || worker(&inbox))
            .map_err(|e| {
                CaptureError::Backend(format!("could not start the capture thread: {e}"))
            })?;
        Ok(Self { jobs })
    }

    /// Sends `job` to the worker and waits for its answer.
    async fn ask<T>(
        &self,
        job: impl FnOnce(oneshot::Sender<Result<T, CaptureError>>) -> Job,
    ) -> Result<T, CaptureError> {
        let (reply, answer) = oneshot::channel();
        let stopped = || CaptureError::Backend("the capture thread stopped".into());
        self.jobs.send(job(reply)).map_err(|_| stopped())?;
        answer.await.map_err(|_| stopped())?
    }
}

#[async_trait]
impl Capture for DxgiCapture {
    async fn grab(&self) -> Result<Frame, CaptureError> {
        self.ask(Job::Screenshot).await
    }

    async fn glance(&self) -> Result<Thumbnail, CaptureError> {
        self.ask(Job::Glance).await
    }
}

/// The worker loop: serve requests until the app drops the [`DxgiCapture`].
fn worker(inbox: &mpsc::Receiver<Job>) {
    let mut session: Option<Session> = None;
    loop {
        match inbox.recv_timeout(IDLE_RELEASE) {
            // A requester that was cancelled has stopped listening; a failed `send` is fine.
            Ok(Job::Screenshot(reply)) => {
                let _ = reply.send(serve(&mut session, Session::screenshot));
            }
            Ok(Job::Glance(reply)) => {
                let _ = reply.send(serve(&mut session, Session::glance));
            }
            // Idle for a while: give the GPU resources and the held pixels back.
            Err(RecvTimeoutError::Timeout) => session = None,
            Err(RecvTimeoutError::Disconnected) => return,
        }
    }
}

/// Runs `work` on the open session, opening one if needed and reopening it once after an error.
fn serve<T>(
    session: &mut Option<Session>,
    work: impl Fn(&mut Session) -> Result<T, CaptureError>,
) -> Result<T, CaptureError> {
    let mut last_error = CaptureError::Timeout;
    for _ in 0..ATTEMPTS {
        let open = match session {
            Some(open) => open,
            None => session.insert(Session::open()?),
        };
        match work(open) {
            Ok(value) => return Ok(value),
            Err(error) => {
                // Never trust a session that just failed.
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
    /// Top-left corner of the monitor on the virtual desktop.
    origin: (i32, i32),
    latest: Option<Pixels>,
}

/// A copy of the whole screen as RGBA bytes, with its thumbnail.
struct Pixels {
    rgba: Vec<u8>,
    width: u32,
    height: u32,
    thumbnail: Thumbnail,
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

    /// Replaces the held pixels with a newer frame if Windows has one, and returns the pixels
    /// that are current either way.
    fn refresh(&mut self) -> Result<&Pixels, CaptureError> {
        let wait = if self.latest.is_some() {
            NEWER_FRAME_WAIT_MS
        } else {
            FIRST_FRAME_WAIT_MS
        };
        match self.duplication.acquire_next_frame(wait) {
            Ok(mut frame) => {
                let buffer = frame.buffer().map_err(backend)?;
                let (width, height, format) = (buffer.width(), buffer.height(), buffer.format());
                // Reuse the previous frame's allocation: this runs on every settle poll, and a
                // fresh multi-megabyte buffer each time would only churn memory.
                let mut rgba = self.latest.take().map(|old| old.rgba).unwrap_or_default();
                let mut scratch = Vec::new();
                rgba.clear();
                rgba.extend_from_slice(buffer.as_nopadding_buffer(&mut scratch));
                if format == DxgiDuplicationFormat::Bgra8 {
                    // Swap blue and red so the bytes are RGBA.
                    for pixel in rgba.as_chunks_mut::<4>().0.iter_mut() {
                        pixel.swap(0, 2);
                    }
                }
                let thumbnail =
                    Thumbnail::from_rgba(&rgba, width, height).ok_or(CaptureError::BadBuffer)?;
                self.latest = Some(Pixels {
                    rgba,
                    width,
                    height,
                    thumbnail,
                });
            }
            // No change since the last frame: the pixels we hold are still the current screen.
            Err(DxgiError::Timeout) if self.latest.is_some() => {}
            Err(DxgiError::Timeout) => return Err(CaptureError::Timeout),
            Err(other) => return Err(backend(other)),
        }
        self.latest.as_ref().ok_or(CaptureError::Timeout)
    }

    fn screenshot(&mut self) -> Result<Frame, CaptureError> {
        let origin = self.origin;
        let pixels = self.refresh()?;
        Frame::from_rgba(&pixels.rgba, pixels.width, pixels.height, origin)
    }

    fn glance(&mut self) -> Result<Thumbnail, CaptureError> {
        Ok(self.refresh()?.thumbnail.clone())
    }
}

fn backend(error: impl std::fmt::Display) -> CaptureError {
    CaptureError::Backend(error.to_string())
}
