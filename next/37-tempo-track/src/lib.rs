//! Blueprint 37: a tempo track.
//!
//! The tempo is a line over eight bars. Notes are played where the line puts them, and a drum loop, which is a
//! recording, is made slower and faster to keep up, at the pitch it has.
//!
//! | Part | Module | Crate |
//! | --- | --- | --- |
//! | The tempo line, the notes, and both as a timeline | [`song`] | `orrery-time`, `procession` |
//! | The drum loop: one that is made here, or a file | [`loops`] | `scriptorium-codec`, `cantrips-synth` |
//! | Playing both to the line | [`engine`] | `procession`, `cantrips`, `aethergate`, `runecraft-core` |
//!
//! [`selftest`] renders with no device and proves the result. Start reading at [`song`].

#![forbid(unsafe_code)]

pub mod engine;
pub mod loops;
pub mod song;
// The self-test counts allocations with `runecraft-rt`, which does not build for the browser.
#[cfg(not(target_family = "wasm"))]
pub mod selftest;
