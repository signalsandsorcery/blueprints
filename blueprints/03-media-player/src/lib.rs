//! Blueprint 03: the media player.
//!
//! Open some audio files. They play one after another with no gap, a jump to any place makes no click, and any stretch can
//! be repeated.
//!
//! | Part | Module | Crate |
//! | --- | --- | --- |
//! | Reading files, their outline and loudness | [`track`] | `scriptorium-codec`, `cantrips` |
//! | Playing, jumping, repeating, the next file | [`engine`] | `cantrips`, `aethergate`, `runecraft-core` |
//! | Three files to begin with | [`demo`] | `scriptorium-codec` |
//! | The terminal, the device | `main.rs` | `aethergate-cpal`, `runecraft-rt` |
//!
//! [`selftest`] renders with no device and proves the result. Start reading at [`engine`].

#![forbid(unsafe_code)]

pub mod demo;
pub mod engine;
pub mod track;
// The self-test counts allocations with `runecraft-rt`, which does not build for the browser.
#[cfg(not(target_family = "wasm"))]
pub mod selftest;
