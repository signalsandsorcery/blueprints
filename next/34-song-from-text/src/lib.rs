//! Blueprint 34: a tune written as text becomes a song that a player plays.
//!
//! - [`text`] reads the text and names a mistake with its line and column.
//! - [`band`] plays it: a clock, a sequencer, and a graph of instruments.
//! - [`voice`] is what one note sounds like.
//! - [`song`] turns the scenes and their transitions into a file.
//! - [`json`] says both to a web page.

#![forbid(unsafe_code)]

pub mod band;
pub mod json;
#[cfg(not(target_family = "wasm"))]
pub mod selftest;
pub mod song;
pub mod text;
pub mod voice;

pub use song::Problem;

/// The whole way: from the text to the bytes of a `.sasplay` file. `id` is the song's name for programs: see
/// [`song::id`].
pub fn compose(text: &str, id: &str) -> Result<Vec<u8>, Problem> {
    let tune = text::read(text)?;
    song::make(&tune)?.write(id)
}
