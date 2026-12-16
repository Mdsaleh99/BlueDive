//! Taking pictures of the screen.
//!
//! The agent only knows the [`Capture`] trait. It offers two ways to look:
//!
//! - [`Capture::grab`] returns a full [`Frame`] (JPEG for the model, plus a [`Thumbnail`]).
//! - [`Capture::glance`] returns only a [`Thumbnail`]. It is far cheaper, so the agent can
//!   poll it many times a second to notice when the screen reacts or settles.
//!
//! The real implementation ([`DxgiCapture`]) uses the Windows desktop duplication API through
//! the `windows-capture` crate; tests use a fake.

mod dxgi;
mod thumbnail;

use crate::geometry::ScreenMetrics;
use async_trait::async_trait;
use image::buffer::ConvertBuffer;
use image::imageops::{self, FilterType};
use image::{ExtendedColorType, ImageBuffer, ImageEncoder, Rgb, Rgba, codecs::jpeg::JpegEncoder};
use std::sync::Arc;

pub use dxgi::DxgiCapture;
pub use thumbnail::Thumbnail;

/// Longest side, in pixels, of the image sent to the model. Bigger screens are scaled down:
/// models read text fine at this size and cost far less per request.
pub const MAX_LONG_EDGE: u32 = 1280;
/// JPEG quality of the image sent to the model (1-100). 70 keeps UI text sharp while making the
/// upload several times smaller than a PNG.
pub const JPEG_QUALITY: u8 = 70;
/// The media type of [`Frame::jpeg`], as models expect to be told.
pub const MIME_TYPE: &str = "image/jpeg";

/// Why a capture failed.
#[derive(Debug, thiserror::Error)]
pub enum CaptureError {
    #[error("the screen did not update in time")]
    Timeout,
    #[error("the pixel buffer had an unexpected size")]
    BadBuffer,
    #[error("could not encode the screenshot: {0}")]
    Encode(String),
    #[error("{0}")]
    Backend(String),
}

/// One screenshot, ready to send to a model.
#[derive(Debug, Clone)]
pub struct Frame {
    /// JPEG bytes of the (possibly downscaled) image.
    pub jpeg: Arc<[u8]>,
    /// Where the real monitor is and how big it is, for converting model coordinates.
    pub metrics: ScreenMetrics,
    /// A tiny grey picture of the screen at the moment of capture, for detecting changes.
    pub thumbnail: Thumbnail,
}

/// Something that can look at the screen.
#[async_trait]
pub trait Capture: Send + Sync {
    /// Captures the primary monitor in full.
    async fn grab(&self) -> Result<Frame, CaptureError>;

    /// Takes a quick, cheap look at the primary monitor: only the grey [`Thumbnail`], with no
    /// JPEG encoding. Meant for polling.
    async fn glance(&self) -> Result<Thumbnail, CaptureError>;
}

impl Frame {
    /// Builds a frame from raw RGBA pixels of a monitor whose top-left corner is at `origin`.
    /// The pixels are only borrowed: nothing is copied unless the image must be resized.
    pub fn from_rgba(
        rgba: &[u8],
        width: u32,
        height: u32,
        origin: (i32, i32),
    ) -> Result<Self, CaptureError> {
        let thumbnail = Thumbnail::from_rgba(rgba, width, height).ok_or(CaptureError::BadBuffer)?;
        let image = ImageBuffer::<Rgba<u8>, &[u8]>::from_raw(width, height, rgba)
            .ok_or(CaptureError::BadBuffer)?;

        // JPEG has no transparency, so the (always opaque) alpha channel is dropped on the way.
        let (target_width, target_height) = fit_within(width, height, MAX_LONG_EDGE);
        let rgb: ImageBuffer<Rgb<u8>, Vec<u8>> = if (target_width, target_height) == (width, height)
        {
            image.convert()
        } else {
            imageops::resize(&image, target_width, target_height, FilterType::Triangle).convert()
        };

        let mut jpeg = Vec::new();
        JpegEncoder::new_with_quality(&mut jpeg, JPEG_QUALITY)
            .write_image(
                rgb.as_raw(),
                rgb.width(),
                rgb.height(),
                ExtendedColorType::Rgb8,
            )
            .map_err(|e| CaptureError::Encode(e.to_string()))?;

        Ok(Self {
            jpeg: jpeg.into(),
            metrics: ScreenMetrics {
                origin_x: origin.0,
                origin_y: origin.1,
                width,
                height,
            },
            thumbnail,
        })
    }
}

/// Scales `(width, height)` down so the longer side is at most `max_edge`, keeping the aspect
/// ratio. Never scales up and never returns a zero side.
fn fit_within(width: u32, height: u32, max_edge: u32) -> (u32, u32) {
    let longest = width.max(height);
    if longest <= max_edge {
        return (width, height);
    }
    let scale =
        |side: u32| ((u64::from(side) * u64::from(max_edge)) / u64::from(longest)).max(1) as u32;
    (scale(width), scale(height))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn solid(width: u32, height: u32, value: u8) -> Vec<u8> {
        vec![value; (width * height * 4) as usize]
    }

    #[test]
    fn small_images_are_not_resized() {
        assert_eq!(fit_within(800, 600, MAX_LONG_EDGE), (800, 600));
    }

    #[test]
    fn long_edge_is_capped_keeping_aspect_ratio() {
        let (w, h) = fit_within(3136, 1568, MAX_LONG_EDGE);
        assert_eq!((w, h), (1280, 640));
    }

    #[test]
    fn extreme_aspect_ratio_never_yields_a_zero_side() {
        let (_, h) = fit_within(100_000, 1, MAX_LONG_EDGE);
        assert_eq!(h, 1);
    }

    #[test]
    fn identical_images_look_the_same_and_different_ones_do_not() {
        let a = Frame::from_rgba(&solid(200, 120, 10), 200, 120, (0, 0)).unwrap();
        let b = Frame::from_rgba(&solid(200, 120, 10), 200, 120, (0, 0)).unwrap();
        let c = Frame::from_rgba(&solid(200, 120, 200), 200, 120, (0, 0)).unwrap();
        assert_eq!(a.thumbnail.changed_cells(&b.thumbnail), 0);
        assert!(a.thumbnail.changed_cells(&c.thumbnail) > 0);
    }

    #[test]
    fn frame_is_a_jpeg_and_keeps_real_monitor_metrics() {
        let frame = Frame::from_rgba(&solid(3200, 1600, 0), 3200, 1600, (-3200, 0)).unwrap();
        assert_eq!(
            &frame.jpeg[..3],
            &[0xFF, 0xD8, 0xFF],
            "JPEG start-of-image marker"
        );
        let decoded = image::load_from_memory(&frame.jpeg).unwrap();
        assert_eq!((decoded.width(), decoded.height()), (1280, 640));
        assert_eq!(frame.metrics.width, 3200);
        assert_eq!(frame.metrics.origin_x, -3200);
    }

    #[test]
    fn wrong_buffer_size_is_an_error_not_a_panic() {
        assert!(matches!(
            Frame::from_rgba(&[0; 10], 200, 120, (0, 0)),
            Err(CaptureError::BadBuffer)
        ));
        assert!(matches!(
            Frame::from_rgba(&[], 0, 0, (0, 0)),
            Err(CaptureError::BadBuffer)
        ));
    }
}
