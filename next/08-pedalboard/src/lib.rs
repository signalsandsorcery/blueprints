//! A pedalboard: four effects that can change places while they sound.
//!
//! | Part | Module | Built on |
//! | --- | --- | --- |
//! | The pedals and their knobs | [`pedal`] | `cantrips` |
//! | The board as a graph | [`board`] | `leyline-audio-graph` |
//! | The control side, the audio side and the queue between them | [`engine`] | `cantrips`, `runecraft-core`, `aethergate` |
//! | A recording from a file | [`sound`] | `scriptorium-codec` |
//! | Three riffs | [`demo`] | arithmetic |
//! | The self-test | [`selftest`] | `aethergate` with no device, `blueprint-testkit` |

pub mod board;
pub mod demo;
pub mod engine;
pub mod pedal;
#[cfg(not(target_family = "wasm"))]
pub mod selftest;
pub mod sound;
