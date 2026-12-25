//! Blueprint 33, play it in: play notes over a beat, hear them come round, and tighten their timing afterwards.
//!
//! | Part | Module | Crate |
//! | --- | --- | --- |
//! | The rules for whole notes | [`rules`] | |
//! | The played notes, Tighten as a view of them, Undo | [`phrase`] | `orrery-time` |
//! | Which frame was heard as a key went down | [`hand`] | `aethergate` |
//! | The offset, found by tapping along | [`along`] | `orrery-time` |
//! | The round, the beat and the keys while they sound | [`engine`] | `procession`, `orrery-time`, `aethergate`, `runecraft-core` |
//! | The instrument | [`sound`] | `cantrips-synth` |
//! | The notes as a MIDI file | [`midi`] | `scriptorium-midi` |
//! | The terminal | `main.rs` | `scriptorium-codec`, `runecraft-rt` |
//! | The web page | `web/` | `aethergate-web` |
//!
//! [`selftest`] plays with a made-up hand against a made-up clock and proves where every note lies. Start reading at
//! [`rules`].

#![forbid(unsafe_code)]

pub mod along;
pub mod engine;
pub mod hand;
pub mod midi;
pub mod phrase;
pub mod rules;
// The self-test counts allocations with `runecraft-rt`, which does not build for the browser.
#[cfg(not(target_family = "wasm"))]
pub mod selftest;
pub mod sound;
