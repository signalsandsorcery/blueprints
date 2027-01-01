//! Blueprint 17: the sound check.
//!
//! How steady is the audio of this phone, browser or computer? A quiet tone plays for half a minute while `aethergate`
//! counts what goes wrong, and the result is a text to copy.
//!
//! | Part | Module | Crate |
//! | --- | --- | --- |
//! | The tone | [`tone`] | `cantrips`, `aethergate` |
//! | Counting calls that come late | [`watch`] | `aethergate` |
//! | What was measured, in words | [`result`] | `aethergate` |
//! | The terminal, the device | `main.rs` | `aethergate-cpal`, `runecraft-rt` |
//!
//! [`selftest`] checks all of it with no device. Start reading at [`result`].

#![forbid(unsafe_code)]

pub mod result;
pub mod tone;
pub mod watch;
// The self-test counts allocations with `runecraft-rt`, which does not build for the browser.
#[cfg(not(target_family = "wasm"))]
pub mod selftest;
