//! Blueprint 04: the slow-downer.
//!
//! Open a song, slow it down without changing its pitch, or move its pitch without changing the speed, and repeat the hard
//! part. It can get a little faster each time.
//!
//! | Part | Module | Crate |
//! | --- | --- | --- |
//! | Reading a file, and its outline | [`song`] | `scriptorium-codec` |
//! | Playing at another speed or pitch, repeating, getting faster | [`engine`] | `cantrips`, `aethergate`, `runecraft-core` |
//! | A solo to practise | [`demo`] | `scriptorium-codec` |
//! | The terminal, the device | `main.rs` | `aethergate-cpal`, `runecraft-rt` |
//!
//! [`selftest`] renders with no device and proves the result. Start reading at [`engine`].

#![forbid(unsafe_code)]

pub mod demo;
pub mod engine;
pub mod song;
// The self-test counts allocations with `runecraft-rt`, which does not build for the browser.
#[cfg(not(target_family = "wasm"))]
pub mod selftest;
