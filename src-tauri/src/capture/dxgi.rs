//! Screen capture through the Windows DXGI Desktop Duplication API (via `windows-capture`).
//!
//! A fresh duplication session is created for every screenshot. That is slightly slower than
//! keeping one open, but it cannot go stale (a lost session after a resolution change or a
//! locked screen simply fails once and works on the next call) and holds no GPU resources
//! between steps.

use super::{Capture, CaptureError, Frame};
use async_trait::async_trait;
use windows_capture::dxgi_duplication_api::{
    DxgiDuplicationApi, DxgiDuplicationFormat, Error as DxgiError,
};
use windows_capture::monitor::Monitor;

/// How long to wait for the desktop to deliver a frame, per attempt.
const FRAME_TIMEOUT_MS: u32 = 250;
/// How many times to try before giving up on a screen that will not update.
const ATTEMPTS: u32 = 3;

/// Captures the primary monitor.
#[derive(Debug, Default, Clone, Copy)]
pub struct DxgiCapture;

#[async_trait]
impl Capture for DxgiCapture {
    async fn grab(&self) -> Result<Frame, CaptureError> {
        // Capture and encoding are CPU/GPU work, so keep them off the async executor.
        tokio::task::spawn_blocking(grab_blocking)
            .await
            .map_err(|e| CaptureError::Backend(format!("capture task failed: {e}")))?
    }
}

fn grab_blocking() -> Result<Frame, CaptureError> {
    let mut last_error = CaptureError::Timeout;
    for _ in 0..ATTEMPTS {
        match grab_once() {
            Ok(frame) => return Ok(frame),
            // A static screen may not deliver a frame in time; try again.
            Err(CaptureError::Timeout) => last_error = CaptureError::Timeout,
            Err(other) => return Err(other),
        }
    }
    Err(last_error)
}

fn grab_once() -> Result<Frame, CaptureError> {
    let monitor = Monitor::primary().map_err(backend)?;
    let origin = crate::win::monitor::monitor_origin(monitor.as_raw_hmonitor()).unwrap_or((0, 0));

    // Ask for 8-bit formats only, so the pixels are ready to encode without HDR conversion.
    let mut duplication = DxgiDuplicationApi::new_options(
        monitor,
        &[DxgiDuplicationFormat::Rgba8, DxgiDuplicationFormat::Bgra8],
    )
    .map_err(backend)?;

    let mut frame = duplication
        .acquire_next_frame(FRAME_TIMEOUT_MS)
        .map_err(|e| match e {
            DxgiError::Timeout => CaptureError::Timeout,
            other => backend(other),
        })?;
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
    Frame::from_rgba(rgba, width, height, origin)
}

fn backend(error: impl std::fmt::Display) -> CaptureError {
    CaptureError::Backend(error.to_string())
}
