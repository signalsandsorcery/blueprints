//! One dependency for building audio apps, in versions that work together.
//!
//! Each feature opens a module with whole crates in it, so `signals_and_sorcery::dsp::cantrips` is the crate
//! [`cantrips`](https://docs.rs/cantrips), with its own documentation. Only the features that you name are built.
//!
//! | Feature | What for |
//! |---|---|
//! | `dsp` (on by default) | Processors for plain buffers, and a kit for building a synthesizer |
//! | `daw` | A project, its timeline, a graph of processors, files and plug-ins |
//! | `player` | The song file, the way through its scenes, and sound output |
//! | `wasm` | Sound output in a browser |
//! | `testkit` | Checks for sound that nobody has to listen to; no dependencies |
//!
//! Plug-ins, and sound output through the system, are there on macOS, Linux and Windows only. On every other target, a
//! browser too, the rest of `daw` and `player` stays.

#![forbid(unsafe_code)]

/// Processors for plain buffers, and a kit for building a synthesizer.
#[cfg(feature = "dsp")]
pub mod dsp {
    pub use cantrips;
    pub use cantrips_synth;
}

/// The parts of an editor for music.
#[cfg(feature = "daw")]
pub mod daw {
    pub use grimoire_core;
    /// From the package `leyline-audio-graph`.
    pub use leyline;
    pub use leyline_notes;
    pub use orrery_time;
    pub use procession;
    pub use scriptorium_codec;
    pub use scriptorium_midi;
    pub use tapestry_store;

    #[cfg(any(target_os = "macos", target_os = "linux", windows))]
    pub use {summoner, summoner_plugin, summoner_proto, summoner_rt};
}

/// The parts of a player for interactive music.
#[cfg(feature = "player")]
pub mod player {
    pub use aethergate;
    #[cfg(any(target_os = "macos", target_os = "linux", windows))]
    pub use aethergate_cpal;
    pub use orrery_time;
    pub use runepact;
    pub use runepact_reader;
    pub use scriptorium_codec;
    /// From the package `wayfinder-music`.
    pub use wayfinder;
}

/// Sound output in a browser.
#[cfg(feature = "wasm")]
pub mod wasm {
    pub use aethergate;
    pub use aethergate_web;
}

#[cfg(feature = "testkit")]
pub mod testkit;
