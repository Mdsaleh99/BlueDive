//! Waiting for the screen to react to what BlueDive just did, and then to calm down.
//!
//! A fixed pause after each action is either too short (the model looks at a screen that has
//! not updated yet and concludes nothing worked) or too long (time wasted on a fast app).
//! Instead the screen is *watched* with cheap [`Capture::glance`] calls:
//!
//! 1. Wait for the first visible reaction.
//! 2. Wait until the screen has stopped changing for a couple of checks in a row.
//!
//! Both waits have ceilings, so a screen that never reacts (or never stops, like a video)
//! cannot hold the run up.

use super::limits::{
    SETTLE_POLL_INTERVAL, SETTLE_QUIET_POLLS, SETTLE_RESPONSE_TIMEOUT, SETTLE_TIMEOUT,
};
use crate::capture::{Capture, CaptureError, Thumbnail};
use std::time::Duration;
use tokio::time::Instant;

/// How the screen behaved after an action.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ScreenReaction {
    /// The screen changed and then stopped changing.
    Settled,
    /// The screen never visibly changed. The action probably had no effect.
    Unchanged,
    /// The screen kept changing until the waiting limit (a video or an animation).
    StillMoving,
}

/// How long to watch. The defaults come from [`super::limits`]; tests use [`Self::instant`].
#[derive(Debug, Clone, Copy)]
pub struct SettleTiming {
    pub poll_interval: Duration,
    pub response_timeout: Duration,
    pub settle_timeout: Duration,
    pub quiet_polls: u32,
}

impl Default for SettleTiming {
    fn default() -> Self {
        Self {
            poll_interval: SETTLE_POLL_INTERVAL,
            response_timeout: SETTLE_RESPONSE_TIMEOUT,
            settle_timeout: SETTLE_TIMEOUT,
            quiet_polls: SETTLE_QUIET_POLLS,
        }
    }
}

#[cfg(test)]
impl SettleTiming {
    /// Gives up at once, so tests that are not about settling run without waiting.
    pub fn instant() -> Self {
        Self {
            poll_interval: Duration::ZERO,
            response_timeout: Duration::ZERO,
            settle_timeout: Duration::ZERO,
            quiet_polls: 1,
        }
    }
}

/// True if even a single cell of the grid differs.
fn differs(a: &Thumbnail, b: &Thumbnail) -> bool {
    a.changed_cells(b) > 0
}

/// Watches the screen after an action. `before` is how the screen looked when the action
/// started. Cancel-safe: it only awaits sleeps and captures, so dropping it is fine.
pub async fn wait_for_settle(
    capture: &dyn Capture,
    before: &Thumbnail,
    timing: &SettleTiming,
) -> Result<ScreenReaction, CaptureError> {
    let started = Instant::now();
    let mut previous = before.clone();
    let mut reacted = false;
    let mut quiet_polls = 0;

    loop {
        tokio::time::sleep(timing.poll_interval).await;
        let current = capture.glance().await?;

        if !reacted {
            if differs(&current, before) {
                reacted = true;
                quiet_polls = 0;
            } else if started.elapsed() >= timing.response_timeout {
                return Ok(ScreenReaction::Unchanged);
            }
        } else if differs(&current, &previous) {
            quiet_polls = 0;
        } else {
            quiet_polls += 1;
            if quiet_polls >= timing.quiet_polls {
                return Ok(ScreenReaction::Settled);
            }
        }

        if started.elapsed() >= timing.settle_timeout {
            return Ok(if reacted {
                ScreenReaction::StillMoving
            } else {
                ScreenReaction::Unchanged
            });
        }
        previous = current;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::FakeCapture;

    /// Alternating screens that never calm down.
    fn flickering(count: usize) -> Vec<Thumbnail> {
        (0..count)
            .map(|index| Thumbnail::uniform(if index % 2 == 0 { 100 } else { 200 }))
            .collect()
    }

    #[tokio::test(start_paused = true)]
    async fn a_screen_that_changes_and_then_rests_is_settled() {
        let capture = FakeCapture::frozen().with_glances(vec![Thumbnail::uniform(100)]);
        let reaction = wait_for_settle(&capture, &Thumbnail::uniform(0), &SettleTiming::default())
            .await
            .unwrap();
        assert_eq!(reaction, ScreenReaction::Settled);
    }

    #[tokio::test(start_paused = true)]
    async fn settling_takes_only_a_few_checks() {
        let capture = FakeCapture::frozen().with_glances(vec![Thumbnail::uniform(100)]);
        let started = Instant::now();
        wait_for_settle(&capture, &Thumbnail::uniform(0), &SettleTiming::default())
            .await
            .unwrap();
        // One check to see the reaction and two quiet ones: well under a second.
        assert!(started.elapsed() < Duration::from_millis(500));
    }

    #[tokio::test(start_paused = true)]
    async fn a_screen_that_never_reacts_is_reported_after_the_response_limit() {
        let before = Thumbnail::uniform(0);
        let capture = FakeCapture::frozen().with_glances(vec![before.clone()]);
        let started = Instant::now();
        let reaction = wait_for_settle(&capture, &before, &SettleTiming::default())
            .await
            .unwrap();
        assert_eq!(reaction, ScreenReaction::Unchanged);
        assert!(started.elapsed() >= SETTLE_RESPONSE_TIMEOUT);
        assert!(started.elapsed() < SETTLE_TIMEOUT);
    }

    #[tokio::test(start_paused = true)]
    async fn a_screen_that_never_calms_is_given_up_on() {
        let capture = FakeCapture::frozen().with_glances(flickering(200));
        let reaction = wait_for_settle(&capture, &Thumbnail::uniform(0), &SettleTiming::default())
            .await
            .unwrap();
        assert_eq!(reaction, ScreenReaction::StillMoving);
    }

    #[tokio::test(start_paused = true)]
    async fn a_failing_capture_is_an_error_not_a_hang() {
        let capture = FakeCapture::failing();
        let result =
            wait_for_settle(&capture, &Thumbnail::uniform(0), &SettleTiming::default()).await;
        assert!(result.is_err());
    }
}
