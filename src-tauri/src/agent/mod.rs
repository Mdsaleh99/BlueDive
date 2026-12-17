//! The agent: the loop that ties everything together.
//!
//! One turn is: take a screenshot, ask the model what to do, run each command through the
//! safety gate, perform what is allowed, watch the screen until it settles, repeat. The loop
//! is built from traits ([`crate::capture::Capture`], [`crate::models::Planner`],
//! [`crate::models::ProgressJudge`], [`crate::input::Input`], [`crate::quick::AppLauncher`],
//! [`Confirmer`]) so it can be tested completely with fakes, and it is bounded by the limits in
//! [`limits`] and by a cancellation token, so it always ends.
//!
//! Files:
//! - `run.rs`: the run loop, quick actions, and the notes passed to the model between turns.
//! - `turn.rs`: one turn: streaming steps, the safety gate, the progress check.
//! - `settle.rs`: waiting for the screen to react and calm down after acting.
//! - `repeat_guard.rs`: refusing to repeat a command that already changed nothing.
//! - `preview.rs`: describing each action so the user can watch it before and while it happens.
//! - `takeover.rs`: remembering that the user grabbed the mouse or keyboard.
//! - `events.rs`: the types the interface sees.

mod events;
pub mod limits;
pub mod preview;
mod repeat_guard;
mod run;
mod settle;
mod takeover;
mod turn;

pub use events::{Confirmer, Event, StopReason};
pub use preview::NoPreview;
pub use run::{Agent, AgentParts};
pub use takeover::Takeover;
