//! Core logic for Portfolio Console.
//!
//! Everything here is UI-free and OS-light so it can be unit tested on any
//! platform: JSON config access, watchdog schedule math, run-output scanning
//! and autostart file rendering.

pub mod autostart;
pub mod config;
pub mod holdings;
pub mod news;
pub mod python;
pub mod rules;
pub mod runs;
pub mod schedule;
pub mod secrets;
pub mod snapshots;
pub mod tempclean;
pub mod training;
pub mod update;
