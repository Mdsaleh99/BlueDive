//! Thin, safe wrappers around the raw Windows API.
//!
//! This is the **only** place in BlueDive where `unsafe` is allowed. Keeping every operating
//! system call here means a reviewer can audit all of them in one sitting. Each function
//! documents what it needs and never lets a raw pointer escape.
#![allow(unsafe_code)]

pub mod hook;
pub mod input;
pub mod monitor;
pub mod window;
