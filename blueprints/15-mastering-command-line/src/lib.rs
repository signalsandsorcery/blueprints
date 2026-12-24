//! Songs in, the same songs out at one loudness and under one peak level.
//!
//! - [`sound`]: a WAV or AIFF file in memory.
//! - [`target`]: how loud, and which peak it must stay under: numbers in a text file.
//! - [`master`]: measuring a song, and finding the gain and the limiter setting that bring it to the target.
//! - [`report`]: before and after, as a table and as a web page to see and hear.
//! - [`demo`]: three songs to begin with.
//! - [`selftest`]: the headless checks.
//!
//! Reading and writing files is in `main.rs`.

#![forbid(unsafe_code)]

pub mod demo;
pub mod master;
pub mod report;
pub mod selftest;
pub mod sound;
pub mod target;
