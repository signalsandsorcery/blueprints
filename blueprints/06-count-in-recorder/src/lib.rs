//! Blueprint 06: the count-in recorder.
//!
//! A metronome counts in, the input is recorded from the downbeat, and the take is lined up with what was heard: its
//! first sample is the moment the downbeat left the speaker, as well as the device lets anyone tell.
//!
//! The parts, and the published crate behind each:
//!
//! | Part | Module | Crate |
//! | --- | --- | --- |
//! | The click, and where each beat falls | [`click`] | `orrery-time` |
//! | The output and input callbacks | [`engine`] | `aethergate`, `runecraft-core` |
//! | Lining the input up with the output, gaps, levels | [`recorder`] | `cantrips` (the meter) |
//! | The audio devices, and rendering with none | `main.rs` | `aethergate-cpal`, `aethergate` |
//! | Proof that the callbacks never allocate | `main.rs`, [`selftest`] | `runecraft-rt` |
//! | Writing a WAV file | `main.rs` | `scriptorium-codec` |
//!
//! [`selftest`] runs both callbacks against a simulated pair of devices wired output to input, and proves the take.
//! Start reading at [`engine`], then [`recorder`].

#![forbid(unsafe_code)]

pub mod click;
pub mod engine;
pub mod recorder;
pub mod selftest;
