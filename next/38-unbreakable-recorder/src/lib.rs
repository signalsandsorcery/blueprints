//! Blueprint 38: a recorder that survives a pulled plug.
//!
//! - [`capture`]: the audio callback, and the control side's hold on it.
//! - [`take`]: one take from its beginning to its report, and what an earlier run left behind.
//! - [`selftest`]: the headless checks.

pub mod capture;
pub mod selftest;
pub mod take;
