//! What it plays, and remembering that through a power cut.
//!
//! This is the way of [blueprint 25](https://github.com/signalsandsorcery/blueprints/tree/main/blueprints/25-the-box): two
//! files, written in turn. A cut in the middle of writing destroys at most the one being written, and the other still
//! holds what was true before. Each has a number that counts up and a checksum, and the newer whole one counts.
//!
//! It is written when a key was pressed and when a new scene begins: some hundred bytes, a few times a minute.

use std::fmt;
use std::fs::{self, File};
use std::io::Write;
use std::path::{Path, PathBuf};

/// All that it remembers.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct State {
    /// The song's file name. Empty: none was chosen yet.
    pub song: String,
    /// The step of the song's arrangement, counted from 0.
    pub place: usize,
    /// Whether it plays.
    pub playing: bool,
}

impl Default for State {
    /// At the first start: the first song, and it plays.
    fn default() -> State {
        State {
            song: String::new(),
            place: 0,
            playing: true,
        }
    }
}

impl fmt::Display for State {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let does = if self.playing { "playing" } else { "stopped" };
        match self.song.as_str() {
            "" => write!(f, "{does}: the first song"),
            song => write!(f, "{does}: {song}, step {}", self.place + 1),
        }
    }
}

/// The two files, and which is next.
#[derive(Debug)]
pub struct Store {
    files: [PathBuf; 2],
    next: usize,
    number: u64,
}

impl Store {
    /// Look into `folder`, which is made if it is not there. The state is `None` if no file is whole: the first start.
    pub fn open(folder: &Path) -> Result<(Store, Option<State>), String> {
        fs::create_dir_all(folder).map_err(|e| format!("{}: {e}", folder.display()))?;
        let files = ["player.a", "player.b"].map(|name| folder.join(name));
        // A file that cannot be read counts as one that is not whole.
        let found = files
            .each_ref()
            .map(|file| fs::read(file).ok().and_then(|bytes| read(&bytes)));
        let newest = found.into_iter().enumerate();
        let newest =
            newest.filter_map(|(i, whole)| whole.map(|(number, state)| (number, i, state)));
        let (number, next, state) = match newest.max_by_key(|(number, ..)| *number) {
            Some((number, i, state)) => (number, 1 - i, Some(state)),
            None => (0, 0, None),
        };
        let store = Store {
            files,
            next,
            number,
        };
        Ok((store, state))
    }

    /// How many times it was saved.
    pub fn number(&self) -> u64 {
        self.number
    }

    /// What the next [`Store::save`] writes, and where.
    pub fn next(&self, state: &State) -> (&Path, String) {
        (&self.files[self.next], write(self.number + 1, state))
    }

    /// Write the state. When this returns `Ok`, a power cut does not lose it.
    ///
    /// After an error the same file is tried again next time, so the whole one stays whole.
    pub fn save(&mut self, state: &State) -> Result<(), String> {
        let (path, text) = self.next(state);
        put(path, &text).map_err(|e| format!("{}: {e}", path.display()))?;
        self.number += 1;
        self.next = 1 - self.next;
        Ok(())
    }
}

/// Write a file and wait until it is on the disk, not only on its way there.
fn put(path: &Path, text: &str) -> std::io::Result<()> {
    let is_new = !path.exists();
    let mut file = File::create(path)?;
    file.write_all(text.as_bytes())?;
    file.sync_all()?;
    // The name of a new file is part of its folder, which is on its way to the disk too.
    #[cfg(unix)]
    if is_new && let Some(folder) = path.parent() {
        File::open(folder)?.sync_all()?;
    }
    let _ = is_new;
    Ok(())
}

/// The file's text. The last line is a checksum of the lines before it.
fn write(number: u64, state: &State) -> String {
    let State {
        song,
        place,
        playing,
    } = state;
    let text = format!(
        "headless-sasplay-player 1\nnumber {number}\nsong {song}\nplace {place}\nplaying {playing}\n"
    );
    let sum = checksum(text.as_bytes());
    format!("{text}sum {sum:016x}\n")
}

/// The number and the state in a file, or `None` if a single character is not as [`write`] would have it.
fn read(bytes: &[u8]) -> Option<(u64, State)> {
    let text = std::str::from_utf8(bytes).ok()?;
    let value = |name: &str| {
        let mut lines = text.lines().filter_map(|line| line.split_once(' '));
        lines.find(|(key, _)| *key == name).map(|(_, value)| value)
    };
    let number = value("number")?.parse().ok()?;
    let state = State {
        song: value("song")?.into(),
        place: value("place")?.parse().ok()?,
        playing: value("playing")?.parse().ok()?,
    };
    (write(number, &state) == text).then_some((number, state))
}

/// 64-bit FNV-1a.
fn checksum(bytes: &[u8]) -> u64 {
    bytes.iter().fold(0xcbf2_9ce4_8422_2325, |sum, byte| {
        (sum ^ u64::from(*byte)).wrapping_mul(0x0000_0100_0000_01b3)
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_is_written_is_read_and_nothing_else_is() {
        let state = State {
            song: "Nächte  am Fluß.sasplay".into(),
            place: 4,
            playing: false,
        };
        let good = write(17, &state);
        assert_eq!(read(good.as_bytes()), Some((17, state)));
        for i in 0..good.len() {
            let mut bad = good.clone().into_bytes();
            bad[i] ^= 1;
            assert_eq!(read(&bad), None, "byte {i} changed");
            assert_eq!(read(&good.as_bytes()[..i]), None, "{i} bytes of it");
        }
        let first = State::default();
        assert_eq!(read(write(1, &first).as_bytes()), Some((1, first)));
    }
}
