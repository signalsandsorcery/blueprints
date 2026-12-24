//! Blueprint 13: the adaptive soundtrack.
//!
//! Walk across a small map. Every place has its own music, and it changes on the bar, over a bridge written for it. When
//! the wolf comes near, a layer of danger fades in.
//!
//! | Part | Module | Crate |
//! | --- | --- | --- |
//! | The map, walking, the wolf | [`world`] | the app's own |
//! | The song: places, layers, bridges | [`song`] | `runepact`, `scriptorium-codec`, `orrery-time` |
//! | What plays when | [`score`] | `wayfinder-music`, `orrery-time` |
//! | A layer, a filter and echo, the way out | [`mix`] | `cantrips` |
//! | The mixer as a graph | [`graph`] | `leyline-audio-graph` |
//! | The same mixer by hand | [`plain`] | `runecraft-core` |
//! | Both sides of the engine | [`engine`] | `aethergate` |
//! | The music itself | [`music`], [`sound`] | `scriptorium-codec` |
//! | The terminal, the device | `main.rs` | `aethergate-cpal`, `runecraft-rt` |
//!
//! [`selftest`] renders with no device and proves the result. Start reading at [`score`].

#![forbid(unsafe_code)]

pub mod engine;
pub mod graph;
pub mod mix;
pub mod music;
pub mod plain;
pub mod plan;
pub mod score;
pub mod song;
pub mod sound;
pub mod world;
// The self-test counts allocations with `runecraft-rt`, which does not build for the browser.
#[cfg(not(target_family = "wasm"))]
pub mod selftest;
