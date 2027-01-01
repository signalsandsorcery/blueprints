//! Blueprint 32: build your own synth.
//!
//! A classic synthesizer: one oscillator and noise, a filter, an envelope and an LFO, seventeen controls, sixteen
//! notes. **You write one voice, the kit makes it an instrument.** The voice is fifty lines in [`voice`]. Change them
//! and you have a synth of your own.
//!
//! | Part | Module | Crate |
//! | --- | --- | --- |
//! | What one note sounds like, and the controls | [`voice`] | `cantrips-synth` |
//! | Chords, stealing, exact frames, smoothing, the ceiling | [`engine`] | `cantrips-synth` |
//! | Notes and knobs from another thread | [`engine`] | `runecraft-core`, `aethergate` |
//! | A few bars to play | [`tune`] | none: this is the app's own |
//! | The wave and the filter's curve, for a drawing | [`picture`] | `cantrips-synth` |
//! | The terminal, the device, the WAV file | `main.rs` | `aethergate-cpal`, `runecraft-rt`, `scriptorium-codec` |
//!
//! [`selftest`] renders with no device and proves the result. Start reading at [`voice`].

#![forbid(unsafe_code)]

pub mod engine;
pub mod picture;
pub mod tune;
pub mod voice;
// The self-test counts allocations with `runecraft-rt`, which does not build for the browser.
#[cfg(not(target_family = "wasm"))]
pub mod selftest;
