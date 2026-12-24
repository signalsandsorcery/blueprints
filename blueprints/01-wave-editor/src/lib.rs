//! Blueprint 01: the wave editor.
//!
//! Open an audio file, cut it, fade it, make it louder, turn it round, and save it. No edit changes a sample in memory:
//! the edits are a list of pieces that says what to read, so every one of them can be taken back exactly.
//!
//! | Part | Module | Crate |
//! | --- | --- | --- |
//! | Audio that never changes, and reading it from a file | [`sound`] | `scriptorium-codec`, `cantrips` |
//! | The list of pieces | [`edit`] | `cantrips` |
//! | The commands, Undo and Redo | [`document`] | `cantrips` |
//! | Playing | [`engine`] | `aethergate`, `runecraft-core` |
//! | Saving | [`save`] | `scriptorium-codec` |
//! | A recording to begin with | [`demo`] | `scriptorium-codec` |
//! | The terminal, the device | `main.rs` | `aethergate-cpal`, `runecraft-rt` |
//!
//! [`selftest`] proves all of it with no device. Start reading at [`edit`].

#![forbid(unsafe_code)]

pub mod demo;
pub mod document;
pub mod edit;
pub mod engine;
pub mod save;
pub mod sound;
// The self-test counts allocations with `runecraft-rt`, which does not build for the browser.
#[cfg(not(target_family = "wasm"))]
pub mod selftest;
