//! Blueprint 22: the plug-in clinic. It opens every plug-in in the folders you name and says of each how it does. Each one
//! runs in a process of its own, so a plug-in that crashes or hangs is one line in the report.
//!
//! - [`files`]: which plug-in files are in a folder.
//! - [`exam`]: the examination of one plug-in, and the verdict.
//! - [`selftest`]: the checks, with sick plug-ins.
//!
//! How a plug-in is opened, played and given its sound is blueprint 09's library.
#![forbid(unsafe_code)]

pub mod exam;
pub mod files;
pub mod selftest;
