//! Blueprint 35: best take.
//!
//! Three takes of the same few bars lie under each other. Say which stretch is heard from which take, and the best of the
//! three becomes one.
//!
//! | Part | Module | Crate |
//! | --- | --- | --- |
//! | Three takes from files, ready to be cut | [`takes`] | `scriptorium-codec`, `cantrips` |
//! | Which take is heard from where, and undo | [`plan`] | none |
//! | The sound of a plan, and the player that goes round | [`engine`] | `cantrips`, `aethergate`, `runecraft-core` |
//! | Three takes to try it with | [`demo`] | none |
//! | The terminal, the device | `main.rs` | `aethergate-cpal`, `runecraft-rt` |
//!
//! [`selftest`] renders with no device and proves the result. Start reading at [`plan`].

#![forbid(unsafe_code)]

pub mod demo;
pub mod engine;
pub mod plan;
pub mod takes;
// The self-test counts allocations with `runecraft-rt`, which does not build for the browser.
#[cfg(not(target_family = "wasm"))]
pub mod selftest;
