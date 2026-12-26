//! Blueprint 26: the piano roll.
//!
//! Draw notes, hear them, and change them while they sound.
//!
//! | Part | Module | Crate |
//! | --- | --- | --- |
//! | The notes, every change, Undo | [`document`] | |
//! | The notes as a timeline and a tempo | [`clip`] | `procession`, `orrery-time` |
//! | The notes as a MIDI file, and a file as notes | [`midi`] | `scriptorium-midi` |
//! | Playing them while they change | [`engine`] | `procession`, `cantrips`, `aethergate`, `runecraft-core` |
//! | The piano | [`sound`] | |
//! | The terminal, the device | `main.rs` | `aethergate-cpal`, `runecraft-rt` |
//!
//! [`selftest`] renders with no device and proves the result. Start reading at [`document`].

#![forbid(unsafe_code)]

pub mod clip;
pub mod document;
pub mod engine;
pub mod midi;
pub mod sound;
// The self-test counts allocations with `runecraft-rt`, which does not build for the browser.
#[cfg(not(target_family = "wasm"))]
pub mod selftest;
