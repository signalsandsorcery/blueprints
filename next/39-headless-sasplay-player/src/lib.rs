//! Blueprint 39: the headless song player.
//!
//! It plays the `.sasplay` songs of a folder, one after the other and round again, on a small computer with no screen.
//! When the power is cut it starts again with the same song, in the same scene.
//!
//! | Part | Module |
//! | --- | --- |
//! | Which songs there are, and which comes next | [`folder`] |
//! | What it plays, and remembering that through a power cut | [`store`] |
//! | The audio callback: one song after the other | [`deck`] |
//! | Playing without anybody watching | [`machine`] |
//! | The proof, with no sound card | [`selftest`] |
//!
//! Start reading at [`machine`].

#![forbid(unsafe_code)]

pub mod deck;
pub mod folder;
pub mod machine;
pub mod selftest;
pub mod store;
