//! Blueprint 30: the clip launcher.
//!
//! A grid of loops. Press one while the others play, and it begins on the next bar, on exactly that frame.
//!
//! | Part | Module | Crate |
//! | --- | --- | --- |
//! | The grid, and on which frame a bar begins | [`set`] | `orrery-time` |
//! | Twenty loops, written as text | [`loops`] | |
//! | Starting and ending clips on the bar | [`engine`] | `aethergate`, `runecraft-core`, `cantrips` |
//! | What you pressed, and saving it | [`performance`] | `scriptorium-codec` |
//! | The terminal, the device | `main.rs` | `aethergate-cpal`, `runecraft-rt` |
//!
//! [`selftest`] renders with no device and proves the result. Start reading at [`engine`].

#![forbid(unsafe_code)]

pub mod engine;
pub mod loops;
pub mod performance;
pub mod set;
// The self-test counts allocations with `runecraft-rt`, which does not build for the browser.
#[cfg(not(target_family = "wasm"))]
pub mod selftest;
