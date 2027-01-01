//! Blueprint 27: the sampler.
//!
//! Take any sound and play it over the keys. Set where it starts, which part repeats while a key is held, and how it
//! fades.
//!
//! | Part | Module | Crate |
//! | --- | --- | --- |
//! | A sound in memory, read from a file | [`sound`] | `scriptorium-codec` |
//! | How the sound is played, and finding a loop that nobody hears | [`patch`] | `cantrips` |
//! | A tune to try it with | [`tune`] | |
//! | Playing keys and the tune | [`engine`] | `cantrips`, `aethergate`, `runecraft-core` |
//! | Three sounds | [`demo`] | |
//! | The terminal, the device | `main.rs` | `aethergate-cpal`, `runecraft-rt` |
//!
//! [`selftest`] renders with no device and proves the result. Start reading at [`patch`].

#![forbid(unsafe_code)]

pub mod demo;
pub mod engine;
pub mod patch;
pub mod sound;
pub mod tune;
// The self-test counts allocations with `runecraft-rt`, which does not build for the browser.
#[cfg(not(target_family = "wasm"))]
pub mod selftest;
