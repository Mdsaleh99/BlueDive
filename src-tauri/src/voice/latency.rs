//! A stopwatch for how long speech takes, so speed claims can be measured, not guessed.
//!
//! The numbers say where the time went between letting go of the key and the Dock showing what was
//! heard. The record holds only numbers and a flag: never audio, never words.

use std::sync::Arc;
use std::time::{Duration, Instant};

/// Where the current time comes from. A trait so tests can move time by hand.
pub trait Clock: Send + Sync {
    fn now(&self) -> Instant;
}

/// The real clock.
#[derive(Debug, Clone, Copy, Default)]
pub struct SystemClock;

impl Clock for SystemClock {
    fn now(&self) -> Instant {
        Instant::now()
    }
}

/// How long one spoken request took to reach the Dock.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SpeechLatency {
    /// From letting go of the key (or the end of the request) until the words were ready.
    pub release_to_transcript_ms: u64,
    /// From the words being ready until the Dock showed them.
    pub transcript_to_first_feedback_ms: u64,
    /// True if the goal will need the planning model; false if a quick action or a keyboard
    /// shortcut can finish it alone.
    pub used_model: bool,
}

impl SpeechLatency {
    /// Writes the numbers to the debug log. Nothing else is in the record to leak.
    pub fn log(&self) {
        tracing::debug!(
            release_to_transcript_ms = self.release_to_transcript_ms,
            transcript_to_first_feedback_ms = self.transcript_to_first_feedback_ms,
            used_model = self.used_model,
            "speech latency"
        );
    }
}

/// Measures one request. Start it when speaking ends, then mark each stage as it is reached.
pub struct LatencyClock {
    clock: Arc<dyn Clock>,
    released_at: Instant,
    transcript_at: Option<Instant>,
}

impl LatencyClock {
    /// Starts the stopwatch: the user has just stopped speaking.
    pub fn start(clock: Arc<dyn Clock>) -> Self {
        Self {
            released_at: clock.now(),
            clock,
            transcript_at: None,
        }
    }

    /// The words are ready.
    pub fn mark_transcript(&mut self) {
        self.transcript_at = Some(self.clock.now());
    }

    /// The Dock has shown the words. Returns the finished record.
    pub fn finish(&self, used_model: bool) -> SpeechLatency {
        let feedback_at = self.clock.now();
        let transcript_at = self.transcript_at.unwrap_or(feedback_at);
        SpeechLatency {
            release_to_transcript_ms: millis(
                transcript_at.saturating_duration_since(self.released_at),
            ),
            transcript_to_first_feedback_ms: millis(
                feedback_at.saturating_duration_since(transcript_at),
            ),
            used_model,
        }
    }
}

fn millis(duration: Duration) -> u64 {
    u64::try_from(duration.as_millis()).unwrap_or(u64::MAX)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Mutex;

    /// A clock that only moves when the test says so.
    struct ManualClock(Mutex<Instant>);

    impl ManualClock {
        fn new() -> Self {
            Self(Mutex::new(Instant::now()))
        }
        fn advance(&self, by: Duration) {
            *self.0.lock().unwrap() += by;
        }
    }

    impl Clock for ManualClock {
        fn now(&self) -> Instant {
            *self.0.lock().unwrap()
        }
    }

    #[test]
    fn the_latency_clock_measures_between_release_and_transcript() {
        let clock = Arc::new(ManualClock::new());
        let mut stopwatch = LatencyClock::start(clock.clone());
        clock.advance(Duration::from_millis(850));
        stopwatch.mark_transcript();
        clock.advance(Duration::from_millis(30));
        let latency = stopwatch.finish(true);

        assert_eq!(latency.release_to_transcript_ms, 850);
        assert_eq!(latency.transcript_to_first_feedback_ms, 30);
        assert!(latency.used_model);
    }

    #[test]
    fn a_request_that_never_got_words_reports_zero_feedback_time() {
        let clock = Arc::new(ManualClock::new());
        let stopwatch = LatencyClock::start(clock.clone());
        clock.advance(Duration::from_millis(200));
        let latency = stopwatch.finish(false);

        assert_eq!(latency.release_to_transcript_ms, 200);
        assert_eq!(latency.transcript_to_first_feedback_ms, 0);
    }

    #[test]
    fn the_latency_record_has_only_numbers_and_a_flag() {
        // The record's Debug text is what could reach a log. It must contain nothing else.
        let latency = SpeechLatency {
            release_to_transcript_ms: 1,
            transcript_to_first_feedback_ms: 2,
            used_model: false,
        };
        assert_eq!(
            format!("{latency:?}"),
            "SpeechLatency { release_to_transcript_ms: 1, transcript_to_first_feedback_ms: 2, used_model: false }"
        );
    }
}
