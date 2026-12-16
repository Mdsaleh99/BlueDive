//! The agent: the loop that ties everything together.
//!
//! One turn is: take a screenshot, ask the model what to do, run each command through the
//! safety gate, perform what is allowed, repeat. The loop is built from traits
//! ([`crate::capture::Capture`], [`crate::models::Planner`], [`crate::input::Input`],
//! [`Confirmer`]) so it can be tested completely with fakes, and it is bounded by the limits in
//! [`limits`] and by a cancellation token, so it always ends.

pub mod limits;
mod run;
mod stuck;

pub use run::{Agent, Confirmer, Event};
