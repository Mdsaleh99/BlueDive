//! A flag that records why a run was cancelled: because the user grabbed the mouse or keyboard.
//!
//! Cancelling a run is just a [`CancellationToken`](tokio_util::sync::CancellationToken), which
//! cannot say *why*. The input hook sets this flag first and then cancels, so the agent can
//! report "you took over" instead of a plain "stopped".

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

/// Shared between the input hook (which sets it) and the agent (which reads it).
#[derive(Debug, Clone, Default)]
pub struct Takeover {
    happened: Arc<AtomicBool>,
}

impl Takeover {
    /// Records that the user took over.
    pub fn signal(&self) {
        self.happened.store(true, Ordering::SeqCst);
    }

    /// True if the user took over.
    pub fn happened(&self) -> bool {
        self.happened.load(Ordering::SeqCst)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn clones_share_one_flag() {
        let takeover = Takeover::default();
        let hook_side = takeover.clone();
        assert!(!takeover.happened());
        hook_side.signal();
        assert!(takeover.happened());
    }
}
