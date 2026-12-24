//! Blueprint 12: the music theory explorer.
//!
//! Choose a key. It has seven chords, each with a job. Press one and hear it, and see which chords it leads to and why.
//! Put up to eight of them in a row, each bar in a meter of its own, and play them in a loop.
//!
//! | Part | Module | Crate |
//! | --- | --- | --- |
//! | Scales, chords, and why one leads to another | [`theory`] | none: this is the app's own |
//! | Bars and beats as notes on a timeline | [`song`] | `orrery-time`, `procession` |
//! | The loop, changes while it plays, chords by hand | [`engine`] | `procession`, `runecraft-core`, `aethergate` |
//! | Playing the tones, the ceiling on the output | [`engine`] | `cantrips` |
//! | The tones | [`sound`] | none: plain arithmetic |
//! | The terminal, the device, the WAV file | `main.rs` | `aethergate-cpal`, `runecraft-rt`, `scriptorium-codec` |
//!
//! [`selftest`] renders with no device and proves the result. Start reading at [`theory`].

#![forbid(unsafe_code)]

pub mod engine;
pub mod song;
pub mod sound;
pub mod theory;
// The self-test counts allocations with `runecraft-rt`, which does not build for the browser.
#[cfg(not(target_family = "wasm"))]
pub mod selftest;
