//! Blueprint 28: the mixer.
//!
//! Eight tracks that belong together, and everything one needs to make a song of them: faders, pan, an insert,
//! two sends, mute, solo and meters.
//!
//! | Part | Module | Crate |
//! | --- | --- | --- |
//! | The settings of the mixer | [`settings`] | |
//! | Its parts as a graph | [`graph`] | `leyline-audio-graph`, `cantrips` |
//! | Playing it | [`engine`] | `aethergate`, `leyline-audio-graph` |
//! | The eight tracks | [`music`] | |
//! | The terminal, the device | `main.rs` | `aethergate-cpal`, `runecraft-rt`, `scriptorium-codec` |
//!
//! [`selftest`] renders with no device and proves the result. Start reading at [`graph`].

#![forbid(unsafe_code)]

pub mod engine;
pub mod graph;
pub mod music;
pub mod settings;
// The self-test counts allocations with `runecraft-rt`, which does not build for the browser.
#[cfg(not(target_family = "wasm"))]
pub mod selftest;
