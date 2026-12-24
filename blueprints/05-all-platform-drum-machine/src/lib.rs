//! Blueprint 05: the all-platform drum machine.
//!
//! Eight pads, a bar of sixteenth-note steps, swing, 4/4 or 7/8, and tempo and pattern changes while it plays. Every
//! hit lands on its exact output frame.
//!
//! The parts, and the published crate behind each:
//!
//! | Part | Module | Crate |
//! | --- | --- | --- |
//! | The eight sounds | [`kit`] | none: synthesized with plain arithmetic |
//! | Steps, swing and meter as notes on a timeline | [`pattern`] | `procession`, `orrery-time` |
//! | Musical time to output frames, the loop, live edits | [`engine`] (control side) | `procession` |
//! | Control thread to audio thread, with no lock | [`engine`] | `runecraft-core` |
//! | Playing the sounds, choke groups | [`engine`] (audio side) | `cantrips` sampler |
//! | The ceiling on the output | [`engine`] (audio side) | `cantrips` limiter |
//! | The audio device, and rendering with none | [`engine`], `main.rs` | `aethergate`, `aethergate-cpal` |
//! | Proof that the audio callback never allocates | `main.rs` | `runecraft-rt` |
//! | Writing a WAV file | `main.rs` | `scriptorium-codec` |
//!
//! [`selftest`] renders with no device and proves the result. Start reading at [`engine`].

#![forbid(unsafe_code)]

pub mod engine;
pub mod kit;
pub mod pattern;
// The self-test counts allocations with `runecraft-rt`, which does not build for the browser.
#[cfg(not(target_family = "wasm"))]
pub mod selftest;
