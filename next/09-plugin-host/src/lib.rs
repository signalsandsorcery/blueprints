//! Blueprint 09: the plug-in host. It opens **one** audio plug-in, plays it, shows its window, and saves and loads its
//! sound. The plug-in runs in a program of its own, so when it crashes, this program says so and goes on.
//!
//! - [`find`]: what is in a plug-in file, asked in a separate process with a time limit.
//! - [`phrase`]: notes: the built-in phrase, and the computer keyboard as a piano.
//! - [`player`]: the audio callback: the notes, the plug-in's sound, the level.
//! - [`host`]: the control side: open, watch, window, save and load.
//! - [`render`](mod@render): the same plug-in without a sound card, into memory.
//! - [`selftest`]: the checks, without a sound card.
//! - [`stand_in`]: what the checks open in the place of a plug-in.
//! - [`sound_file`]: a saved sound as a file that knows its plug-in.
//! - [`trouble`]: what can go wrong with a plug-in.
//!
//! The library knows no terminal, no device and no operating system.
#![forbid(unsafe_code)]

pub mod find;
pub mod host;
pub mod phrase;
pub mod player;
pub mod render;
pub mod selftest;
pub mod sound_file;
pub mod stand_in;
pub mod trouble;
