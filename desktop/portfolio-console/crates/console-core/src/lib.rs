//! Core logic for Portfolio Console.
//!
//! Everything here is UI-free and OS-light so it can be unit tested on any
//! platform: JSON config access, watchdog schedule math, run-output scanning
//! and autostart file rendering.

pub mod autostart;
pub mod config;
pub mod python;
pub mod runs;
pub mod schedule;
