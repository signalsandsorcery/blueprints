//! Blueprint 25: the box.
//!
//! A drum box for a small computer with no screen. It plays when it is switched on. Keys start and stop it and change the
//! beat. It goes on for days, and when the power is cut it starts again as it was.
//!
//! | Part | Module |
//! | --- | --- |
//! | The beats, and what a key does | [`beats`] |
//! | Remembering through a power cut | [`store`] |
//! | Playing without anybody watching | [`machine`] |
//! | The proof, with no sound card | [`selftest`] |
//!
//! The sound itself is the engine of [blueprint 05](drum_machine), unchanged. Start reading at [`machine`].

#![forbid(unsafe_code)]

pub mod beats;
pub mod machine;
pub mod selftest;
pub mod store;
