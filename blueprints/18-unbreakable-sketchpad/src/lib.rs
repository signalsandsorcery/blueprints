//! Blueprint 18: the unbreakable sketchpad.
//!
//! Tap in a tune, pull the plug, open it again: the tune is there, and so is Undo. **What the screen calls safe is never
//! lost, whatever happens next.**
//!
//! | Part | Module | Crate |
//! | --- | --- | --- |
//! | The tune, every change to it, Undo | [`tune`] | none: this is the app's own |
//! | Keeping it, on a thread of its own | [`keep`] | `tapestry-store` |
//! | Pulling the plug at a chosen step of a save | [`plug`] | `tapestry-store` (its door to the disk) |
//! | Playing it | [`play`] | `aethergate`, `cantrips`, `runecraft-core` |
//! | The terminal, the device, the WAV file | `main.rs` | `aethergate-cpal`, `runecraft-rt`, `scriptorium-codec` |
//!
//! [`selftest`] cuts a session at every step on a simulated disk, kills a second copy of the program on the real one, and
//! proves what is left. Start reading at [`tune`].

#![forbid(unsafe_code)]

pub mod keep;
pub mod play;
pub mod plug;
// The self-test starts a second program and counts allocations, which a browser cannot do.
#[cfg(not(target_family = "wasm"))]
pub mod selftest;
pub mod tune;
