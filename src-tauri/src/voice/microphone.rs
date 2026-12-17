//! Reading sound from a microphone.
//!
//! The microphone is opened only while a voice session needs it and closed the moment the
//! [`MicrophoneStream`] is dropped, so the Windows "microphone in use" indicator is on only when
//! BlueDive is really listening.
//!
//! The audio callback runs on a real-time thread owned by the operating system. It must never
//! wait, lock or allocate, so it only copies samples into a lock-free ring buffer; everything
//! else reads from the other end of that buffer.

use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use cpal::{ErrorKind, FromSample, Sample, SampleFormat, SizedSample};
use ringbuf::traits::{Consumer, Observer, Producer, Split};
use ringbuf::{HeapCons, HeapProd, HeapRb};
use serde::Serialize;
use std::sync::mpsc;
use std::sync::{Arc, Mutex, PoisonError};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

/// How much sound the ring buffer holds before the oldest is dropped. Far more than the session
/// loop ever lets pile up; it only protects against a stalled reader.
const RING_BUFFER_SECONDS: usize = 10;

/// How long without any sound data before the microphone counts as stalled.
pub const STALL_TIMEOUT: Duration = Duration::from_secs(3);

/// Why the microphone could not be used. Each message is a full sentence the user can act on.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum MicrophoneError {
    #[error("No microphone was found. Plug one in and try again.")]
    NoInputDevice,
    #[error(
        "Windows is blocking the microphone. Turn on Settings > Privacy > Microphone > Let desktop apps access your microphone."
    )]
    AccessDenied,
    #[error("Another program is using the microphone. Close it and try again.")]
    Busy,
    #[error("The microphone was disconnected. Plug it back in and try again.")]
    DeviceLost,
    #[error(
        "BlueDive is not receiving any sound from the microphone. Check that it is plugged in and not muted."
    )]
    NoSoundArriving,
    #[error("The microphone could not be used: {0}.")]
    Other(String),
}

/// Turns what the audio system reported into a [`MicrophoneError`].
pub fn describe_capture_error(error: &cpal::Error) -> MicrophoneError {
    match error.kind() {
        ErrorKind::PermissionDenied => MicrophoneError::AccessDenied,
        ErrorKind::DeviceNotAvailable => MicrophoneError::DeviceLost,
        ErrorKind::HostUnavailable => MicrophoneError::NoInputDevice,
        ErrorKind::DeviceBusy => MicrophoneError::Busy,
        ErrorKind::UnsupportedConfig => {
            MicrophoneError::Other("its sound format is not supported".to_string())
        }
        other => MicrophoneError::Other(other.to_string()),
    }
}

/// True for stream errors that end the recording. A glitch or a re-route to another default
/// device leaves the stream running, so those are not failures.
fn ends_the_recording(kind: ErrorKind) -> bool {
    !matches!(
        kind,
        ErrorKind::Xrun | ErrorKind::DeviceChanged | ErrorKind::RealtimeDenied
    )
}

/// One microphone the user can choose.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct InputDeviceInfo {
    pub name: String,
    pub is_default: bool,
}

/// Which device to open.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DeviceChoice {
    /// The preferred device, at this position in the list.
    Preferred(usize),
    /// The Windows default input.
    SystemDefault,
}

/// Picks the preferred device if it is still there, otherwise the system default, so a headset
/// that was unplugged since Settings was last opened does not break voice.
pub fn choose_device(preferred_name: Option<&str>, available: &[InputDeviceInfo]) -> DeviceChoice {
    preferred_name
        .and_then(|wanted| available.iter().position(|device| device.name == wanted))
        .map_or(DeviceChoice::SystemDefault, DeviceChoice::Preferred)
}

/// Watches whether sound is still arriving. Time is passed in, so tests need no waiting.
///
/// Any samples count, including pure silence: a muted-but-working microphone still delivers
/// data. Only the data stopping is a stall.
#[derive(Debug)]
pub struct StallWatch {
    timeout: Duration,
    last_samples_at: Instant,
    has_reported: bool,
}

impl StallWatch {
    /// Starts watching at `started_at`.
    pub fn new(timeout: Duration, started_at: Instant) -> Self {
        Self {
            timeout,
            last_samples_at: started_at,
            has_reported: false,
        }
    }

    /// Sound arrived. Returns true when this ends a stall that was already reported, so the
    /// caller can clear its warning.
    pub fn record_samples(&mut self, now: Instant) -> bool {
        self.last_samples_at = now;
        std::mem::take(&mut self.has_reported)
    }

    /// Returns the error once per stall, when no sound has arrived for the timeout.
    pub fn check(&mut self, now: Instant) -> Option<MicrophoneError> {
        let stalled = now.saturating_duration_since(self.last_samples_at) >= self.timeout;
        if stalled && !self.has_reported {
            self.has_reported = true;
            return Some(MicrophoneError::NoSoundArriving);
        }
        None
    }
}

/// What the capture thread hands back once the microphone is open.
struct CaptureReady {
    input_sample_rate: u32,
    input_channels: u16,
    samples: HeapCons<f32>,
}

/// An open microphone. Sound is read with [`MicrophoneStream::take_available_samples`];
/// dropping the stream closes the microphone.
pub struct MicrophoneStream {
    samples: HeapCons<f32>,
    input_sample_rate: u32,
    input_channels: u16,
    failure: Arc<Mutex<Option<MicrophoneError>>>,
    stop_signal: Option<mpsc::Sender<()>>,
    capture_thread: Option<JoinHandle<()>>,
}

impl MicrophoneStream {
    /// The device's own sample rate; sound must be converted before speech engines see it.
    pub fn input_sample_rate(&self) -> u32 {
        self.input_sample_rate
    }

    /// The device's channel count; samples are interleaved.
    pub fn input_channels(&self) -> u16 {
        self.input_channels
    }

    /// Takes everything captured since the last call.
    pub fn take_available_samples(&mut self) -> Vec<f32> {
        let mut samples = vec![0.0; self.samples.occupied_len()];
        let taken = self.samples.pop_slice(&mut samples);
        samples.truncate(taken);
        samples
    }

    /// Why the recording ended, if it did (for example the device was unplugged).
    pub fn failure(&self) -> Option<MicrophoneError> {
        self.failure
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }
}

impl Drop for MicrophoneStream {
    fn drop(&mut self) {
        // Telling the thread to stop drops the cpal stream there, which closes the microphone.
        drop(self.stop_signal.take());
        if let Some(thread) = self.capture_thread.take()
            && thread.join().is_err()
        {
            tracing::warn!("the microphone thread ended unexpectedly");
        }
    }
}

/// Opening microphones.
pub struct Microphone;

impl Microphone {
    /// Lists the microphones Windows knows about.
    pub fn list_input_devices() -> Result<Vec<InputDeviceInfo>, MicrophoneError> {
        let host = cpal::default_host();
        let default_name = host
            .default_input_device()
            .and_then(|device| device_name(&device));
        let devices = host
            .input_devices()
            .map_err(|error| describe_capture_error(&error))?;
        Ok(devices
            .filter_map(|device| device_name(&device))
            .map(|name| InputDeviceInfo {
                is_default: default_name.as_deref() == Some(name.as_str()),
                name,
            })
            .collect())
    }

    /// Opens the named microphone, or the system default when `preferred_name` is `None` or no
    /// longer exists.
    pub fn open_input(preferred_name: Option<&str>) -> Result<MicrophoneStream, MicrophoneError> {
        let failure = Arc::new(Mutex::new(None));
        let (stop_signal, stop_receiver) = mpsc::channel::<()>();
        let (ready_sender, ready_receiver) =
            mpsc::channel::<Result<CaptureReady, MicrophoneError>>();

        let preferred = preferred_name.map(str::to_owned);
        let thread_failure = Arc::clone(&failure);
        let capture_thread = std::thread::Builder::new()
            .name("bluedive-microphone".into())
            .spawn(move || {
                run_capture_thread(
                    preferred.as_deref(),
                    thread_failure,
                    ready_sender,
                    stop_receiver,
                );
            })
            .map_err(|error| MicrophoneError::Other(error.to_string()))?;

        let opened = ready_receiver
            .recv()
            .map_err(|_| MicrophoneError::Other("the microphone thread stopped".to_string()))?;
        match opened {
            Ok(ready) => Ok(MicrophoneStream {
                samples: ready.samples,
                input_sample_rate: ready.input_sample_rate,
                input_channels: ready.input_channels,
                failure,
                stop_signal: Some(stop_signal),
                capture_thread: Some(capture_thread),
            }),
            Err(error) => {
                let _ = capture_thread.join();
                Err(error)
            }
        }
    }
}

fn device_name(device: &cpal::Device) -> Option<String> {
    device
        .description()
        .ok()
        .map(|description| description.name().to_owned())
}

/// Builds the cpal stream on its own thread and keeps it alive until told to stop. The stream
/// is created here, not on the caller's thread, because on some audio back ends it cannot be
/// moved between threads.
fn run_capture_thread(
    preferred_name: Option<&str>,
    failure: Arc<Mutex<Option<MicrophoneError>>>,
    ready_sender: mpsc::Sender<Result<CaptureReady, MicrophoneError>>,
    stop_receiver: mpsc::Receiver<()>,
) {
    let opened = open_cpal_stream(preferred_name, failure);
    let _stream = match opened {
        Ok((stream, ready)) => {
            if ready_sender.send(Ok(ready)).is_err() {
                return;
            }
            stream
        }
        Err(error) => {
            let _ = ready_sender.send(Err(error));
            return;
        }
    };
    // Blocks until the owner drops its sender; then `_stream` drops and the microphone closes.
    let _ = stop_receiver.recv();
}

fn open_cpal_stream(
    preferred_name: Option<&str>,
    failure: Arc<Mutex<Option<MicrophoneError>>>,
) -> Result<(cpal::Stream, CaptureReady), MicrophoneError> {
    let host = cpal::default_host();
    let devices: Vec<cpal::Device> = host
        .input_devices()
        .map_err(|error| describe_capture_error(&error))?
        .collect();
    let listed: Vec<InputDeviceInfo> = devices
        .iter()
        .map(|device| InputDeviceInfo {
            name: device_name(device).unwrap_or_default(),
            is_default: false,
        })
        .collect();
    let device = match choose_device(preferred_name, &listed) {
        DeviceChoice::Preferred(index) => devices.into_iter().nth(index),
        DeviceChoice::SystemDefault => host.default_input_device(),
    }
    .ok_or(MicrophoneError::NoInputDevice)?;

    let supported = device
        .default_input_config()
        .map_err(|error| describe_capture_error(&error))?;
    let sample_rate = supported.sample_rate();
    let channels = supported.channels();
    let ring_capacity = sample_rate as usize * usize::from(channels) * RING_BUFFER_SECONDS;
    let (producer, consumer) = HeapRb::<f32>::new(ring_capacity).split();

    let config = supported.config();
    let stream = match supported.sample_format() {
        SampleFormat::F32 => build_stream::<f32>(&device, config, producer, failure),
        SampleFormat::I16 => build_stream::<i16>(&device, config, producer, failure),
        SampleFormat::I32 => build_stream::<i32>(&device, config, producer, failure),
        SampleFormat::U16 => build_stream::<u16>(&device, config, producer, failure),
        other => Err(MicrophoneError::Other(format!(
            "the sample format {other} is not supported"
        ))),
    }?;
    stream
        .play()
        .map_err(|error| describe_capture_error(&error))?;
    let ready = CaptureReady {
        input_sample_rate: sample_rate,
        input_channels: channels,
        samples: consumer,
    };
    Ok((stream, ready))
}

fn build_stream<Sample>(
    device: &cpal::Device,
    config: cpal::StreamConfig,
    mut producer: HeapProd<f32>,
    failure: Arc<Mutex<Option<MicrophoneError>>>,
) -> Result<cpal::Stream, MicrophoneError>
where
    Sample: SizedSample,
    f32: FromSample<Sample>,
{
    // A scratch buffer reused by every callback, so the audio thread never allocates after the
    // first block.
    let mut converted: Vec<f32> = Vec::new();
    device
        .build_input_stream(
            config,
            move |block: &[Sample], _| {
                converted.clear();
                converted.extend(block.iter().map(|&sample| f32::from_sample(sample)));
                // If the reader fell behind, the newest sound is dropped, never blocked on.
                producer.push_slice(&converted);
            },
            move |error: cpal::Error| {
                if ends_the_recording(error.kind()) {
                    let mut slot = failure.lock().unwrap_or_else(PoisonError::into_inner);
                    slot.get_or_insert_with(|| describe_capture_error(&error));
                }
            },
            None,
        )
        .map_err(|error| describe_capture_error(&error))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn error_of(kind: ErrorKind) -> cpal::Error {
        cpal::Error::from(kind)
    }

    fn device(name: &str) -> InputDeviceInfo {
        InputDeviceInfo {
            name: name.to_string(),
            is_default: false,
        }
    }

    #[test]
    fn cpal_build_errors_map_to_plain_messages() {
        assert_eq!(
            describe_capture_error(&error_of(ErrorKind::PermissionDenied)),
            MicrophoneError::AccessDenied
        );
        assert_eq!(
            describe_capture_error(&error_of(ErrorKind::DeviceNotAvailable)),
            MicrophoneError::DeviceLost
        );
        assert_eq!(
            describe_capture_error(&error_of(ErrorKind::HostUnavailable)),
            MicrophoneError::NoInputDevice
        );
        assert_eq!(
            describe_capture_error(&error_of(ErrorKind::DeviceBusy)),
            MicrophoneError::Busy
        );
        assert!(matches!(
            describe_capture_error(&error_of(ErrorKind::UnsupportedConfig)),
            MicrophoneError::Other(_)
        ));
    }

    #[test]
    fn every_microphone_error_message_is_a_full_sentence() {
        let errors = [
            MicrophoneError::NoInputDevice,
            MicrophoneError::AccessDenied,
            MicrophoneError::Busy,
            MicrophoneError::DeviceLost,
            MicrophoneError::NoSoundArriving,
            MicrophoneError::Other("its sound format is not supported".into()),
        ];
        for error in errors {
            let message = error.to_string();
            assert!(message.ends_with('.'), "no full stop: {message}");
            assert!(
                message.chars().next().is_some_and(char::is_uppercase),
                "no capital: {message}"
            );
        }
    }

    #[test]
    fn glitches_and_reroutes_do_not_end_the_recording() {
        assert!(!ends_the_recording(ErrorKind::Xrun));
        assert!(!ends_the_recording(ErrorKind::DeviceChanged));
        assert!(ends_the_recording(ErrorKind::DeviceNotAvailable));
    }

    #[test]
    fn the_stall_watch_reports_once_after_the_timeout() {
        let start = Instant::now();
        let mut watch = StallWatch::new(Duration::from_secs(3), start);
        assert_eq!(watch.check(start + Duration::from_secs(2)), None);
        assert_eq!(
            watch.check(start + Duration::from_secs(3)),
            Some(MicrophoneError::NoSoundArriving)
        );
        assert_eq!(watch.check(start + Duration::from_secs(9)), None);
    }

    #[test]
    fn silence_samples_are_not_a_stall() {
        let start = Instant::now();
        let mut watch = StallWatch::new(Duration::from_secs(3), start);
        // A muted microphone still delivers (silent) samples every few milliseconds.
        for second in 1..=10 {
            let now = start + Duration::from_secs(second);
            watch.record_samples(now);
            assert_eq!(watch.check(now), None);
        }
    }

    #[test]
    fn the_stall_watch_reports_recovery_when_samples_return() {
        let start = Instant::now();
        let mut watch = StallWatch::new(Duration::from_secs(3), start);
        assert!(watch.check(start + Duration::from_secs(4)).is_some());
        assert!(watch.record_samples(start + Duration::from_secs(5)));
        assert!(!watch.record_samples(start + Duration::from_secs(6)));
    }

    #[test]
    fn a_missing_preferred_device_falls_back_to_the_default() {
        let available = [device("Built-in"), device("Headset")];
        assert_eq!(
            choose_device(Some("Headset"), &available),
            DeviceChoice::Preferred(1)
        );
        assert_eq!(
            choose_device(Some("Unplugged"), &available),
            DeviceChoice::SystemDefault
        );
        assert_eq!(choose_device(None, &available), DeviceChoice::SystemDefault);
    }
}
