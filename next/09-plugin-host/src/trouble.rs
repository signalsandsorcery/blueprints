//! Why a plug-in gave no answer: the three cases a person wants told apart.

use std::fmt;

/// What went wrong with a plug-in.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Trouble {
    /// Its program ended by itself.
    Crashed,
    /// It did not answer in time and was ended.
    Hung,
    /// Anything else, in words.
    Other(String),
}

impl fmt::Display for Trouble {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Trouble::Crashed => "it crashed",
            Trouble::Hung => "it did not answer in time",
            Trouble::Other(why) => why,
        })
    }
}
