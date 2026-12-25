//! Blueprint 36: tracks from disk.
//!
//! Two dozen tracks, each an hour long, play together. Two seconds of each are in memory and the rest is on the disk. Jump
//! anywhere, and all of them come in on the same frame.
//!
//! | Part | Module | Crate |
//! | --- | --- | --- |
//! | A file becomes a track: a reader and a feeder | [`track`] | `scriptorium-stream`, `scriptorium-codec` |
//! | The thread that reads the disk, and whose turn it is | [`feeding`] | `scriptorium-stream` |
//! | The audio side: together, and together after a jump | [`engine`] | `aethergate`, `cantrips`, `runecraft-core` |
//! | A file that is made up while it is read, and a song of them | [`paper`], [`demo`] | `scriptorium-codec` |
//! | The terminal, the device | `main.rs` | `aethergate-cpal`, `runecraft-rt` |
//!
//! [`selftest`] renders with no device, from a disk whose slowness it chooses. Start reading at [`track`].

#![forbid(unsafe_code)]

pub mod demo;
pub mod engine;
pub mod feeding;
pub mod paper;
pub mod track;
// The self-test counts allocations with `runecraft-rt`, which does not build for the browser.
#[cfg(not(target_family = "wasm"))]
pub mod selftest;
