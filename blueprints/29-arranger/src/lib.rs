//! Blueprint 29: the arranger.
//!
//! Place clips on a timeline, move them, cut them and let them fade into each other, while it plays.
//!
//! | Part | Module | Crate |
//! | --- | --- | --- |
//! | A sound in memory, read from a file | [`sound`] | `scriptorium-codec` |
//! | The clips on their tracks, and how they sound together | [`arrangement`] | `cantrips` |
//! | Every change, and the way back | [`document`] | |
//! | Playing it while it is changed | [`engine`] | `aethergate`, `runecraft-core`, `cantrips` |
//! | Saving what is heard | [`save`] | `scriptorium-codec` |
//! | Seven sounds and a song made of them | [`demo`] | |
//! | The terminal, the device | `main.rs` | `aethergate-cpal`, `runecraft-rt` |
//!
//! [`selftest`] renders with no device and proves the result. Start reading at [`arrangement`].

#![forbid(unsafe_code)]

pub mod arrangement;
pub mod demo;
pub mod document;
pub mod engine;
pub mod save;
pub mod sound;
// The self-test counts allocations with `runecraft-rt`, which does not build for the browser.
#[cfg(not(target_family = "wasm"))]
pub mod selftest;
