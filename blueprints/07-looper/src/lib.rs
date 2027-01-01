//! Blueprint 07: the looper.
//!
//! Play a few notes, and they come round again. Play over them, layer on layer, and take the last one off, while the sound
//! never stops.
//!
//! | Part | Module | Crate |
//! | --- | --- | --- |
//! | On which frame a bar begins | [`clock`] | `orrery-time` |
//! | The loop: tapes, rounds and their joins | [`looper`] | `cantrips-synth` (a value that glides) |
//! | The pads and their four sounds | [`voice`] | `cantrips-synth` |
//! | The control side, the audio side and the rings between | [`engine`] | `aethergate`, `runecraft-core`, `cantrips` |
//! | A performance written down, and the WAV file | [`demo`] | `scriptorium-codec` |
//! | The terminal, the device | `main.rs` | `aethergate-cpal`, `runecraft-rt` |
//!
//! [`selftest`] renders with no device and proves the result. Start reading at [`looper`].

#![forbid(unsafe_code)]

pub mod clock;
pub mod demo;
pub mod engine;
pub mod looper;
pub mod voice;
// The self-test counts allocations with `runecraft-rt`, which does not build for the browser.
#[cfg(not(target_family = "wasm"))]
pub mod selftest;
