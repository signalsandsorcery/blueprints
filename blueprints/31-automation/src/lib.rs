//! Blueprint 31: automation.
//!
//! A loop goes on, and curves move its level, its filter, its place between left and right, and its echo.
//!
//! | Part | Module | Crate |
//! | --- | --- | --- |
//! | The curves, as points and as a timeline | [`curves`] | `procession`, `orrery-time` |
//! | The notes, the voice and what the curves move | [`sound`] | `cantrips-synth`, `cantrips` |
//! | Playing the curves, exact to the frame | [`engine`] | `procession`, `cantrips`, `aethergate`, `runecraft-core` |
//! | The terminal, the device | `main.rs` | `aethergate-cpal`, `runecraft-rt` |
//!
//! [`selftest`] renders with no device and proves the result. Start reading at [`curves`].

#![forbid(unsafe_code)]

pub mod curves;
pub mod engine;
pub mod sound;
// The self-test counts allocations with `runecraft-rt`, which does not build for the browser.
#[cfg(not(target_family = "wasm"))]
pub mod selftest;
