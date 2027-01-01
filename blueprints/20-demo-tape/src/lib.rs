//! Blueprint 20, the demo tape: record takes over a backing beat, choose one, mix it and save the result.
//!
//! - [`beat`]: the backing beat, its count-in and a melody to try it with, made once as sound.
//! - [`player`]: the audio side. The player makes the sound, the capture takes the input in.
//! - [`tape`]: the control side. It holds the takes and lays a recording down where it was heard.
//!
//! [`selftest`] runs a whole session with no device and proves where every take lies.

pub mod beat;
pub mod player;
#[cfg(not(target_family = "wasm"))]
pub mod selftest;
pub mod tape;
