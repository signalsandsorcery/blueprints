//! Blueprint 19: a patch bay.
//!
//! Oscillators, filters and echoes that you join with cables, while they sound. **A cable is one line of a description.
//! The graph makes the change, without a click and without a stop.**
//!
//! | Part | Module | Crate |
//! | --- | --- | --- |
//! | What stands in the bay: modules, knobs, cables, and the words for them | [`patch`] | none: this is the app's own |
//! | What a module sounds like | [`module`] | `cantrips-synth`, `cantrips` |
//! | The running graph, and every change to it | [`bay`] | `leyline-audio-graph` |
//! | The device's callback | [`bay`] | `aethergate` |
//! | The terminal, the device, the WAV file | `main.rs` | `aethergate-cpal`, `runecraft-rt`, `scriptorium-codec` |
//!
//! [`selftest`] renders with no device and proves the result. Start reading at [`patch`].

#![forbid(unsafe_code)]

pub mod bay;
pub mod module;
pub mod patch;
// The self-test counts allocations with `runecraft-rt`, which does not build for the browser.
#[cfg(not(target_family = "wasm"))]
pub mod selftest;
