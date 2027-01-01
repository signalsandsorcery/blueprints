//! The folder: which songs there are, and which comes next.
//!
//! It is read again whenever a song is chosen, so songs can be added and taken away while it plays. Songs come in the
//! order of their names, and a name has a next one even if its own file is gone.

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Receiver, Sender};
use std::thread;

use minstrel_engine::song::{PHONE, PlayableSong, open_song_with};

/// The names of the songs in a folder, in order. No song at all is an error too: there is nothing to play.
pub fn songs(folder: &Path) -> Result<Vec<String>, String> {
    let trouble = |e: std::io::Error| format!("{}: {e}", folder.display());
    let mut names = Vec::new();
    for entry in fs::read_dir(folder).map_err(trouble)? {
        // A name that is no text, or has a line break in it, cannot be remembered in a line of text.
        let Ok(name) = entry.map_err(trouble)?.file_name().into_string() else {
            continue;
        };
        // A Mac leaves a file `._song.sasplay` beside each song that it copies.
        let hidden = name.starts_with('.') || name.contains(char::is_control);
        if name.to_lowercase().ends_with(".sasplay") && !hidden {
            names.push(name);
        }
    }
    if names.is_empty() {
        return Err(format!("no songs in {}", folder.display()));
    }
    names.sort_unstable();
    Ok(names)
}

/// The song after `name`. After the last comes the first.
pub fn after(names: &[String], name: &str) -> Option<String> {
    let next = names.iter().find(|other| other.as_str() > name);
    next.or(names.first()).cloned()
}

/// The song before `name`. Before the first comes the last.
pub fn before(names: &[String], name: &str) -> Option<String> {
    let last = names.iter().rfind(|other| other.as_str() < name);
    last.or(names.last()).cloned()
}

/// A song that was read, or why not.
pub type Read = (String, Result<PlayableSong, String>);

/// Reads songs on a thread of its own, because checking and decoding one takes seconds on a small computer.
#[derive(Debug)]
pub struct Loader {
    folder: PathBuf,
    ask: Sender<PathBuf>,
    read: Receiver<Result<PlayableSong, String>>,
    asked: Option<String>,
}

impl Loader {
    /// A loader for the songs of `folder`.
    pub fn new(folder: PathBuf) -> Loader {
        let (ask, asked) = mpsc::channel::<PathBuf>();
        let (answer, read) = mpsc::channel();
        thread::spawn(move || {
            while let Ok(path) = asked.recv() {
                if answer.send(open(&path)).is_err() {
                    return;
                }
            }
        });
        Loader {
            folder,
            ask,
            read,
            asked: None,
        }
    }

    /// Whether a song is being read.
    pub fn is_busy(&self) -> bool {
        self.asked.is_some()
    }

    /// Ask for a song. One at a time: nothing happens while another is being read.
    pub fn ask(&mut self, name: &str) {
        if self.asked.is_none() && self.ask.send(self.folder.join(name)).is_ok() {
            self.asked = Some(name.to_string());
        }
    }

    /// The song that was asked for, once it is read.
    pub fn take(&mut self) -> Option<Read> {
        let song = self.read.try_recv().ok()?;
        Some((self.asked.take()?, song))
    }
}

/// Read a whole song. The limits are those of a phone, which has as much memory as a small computer: 15 minutes of
/// sound, which take 165 MiB.
fn open(path: &Path) -> Result<PlayableSong, String> {
    // Before it is read: no memory is taken for a file that is refused anyway.
    let size = fs::metadata(path).map_err(|e| e.to_string())?.len();
    if size > PHONE.stored_bytes {
        let most = PHONE.stored_bytes;
        return Err(format!("it has {size} bytes, and the most is {most}"));
    }
    let bytes = fs::read(path).map_err(|e| e.to_string())?;
    open_song_with(&bytes, &PHONE).map_err(|refusal| refusal.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_name_has_neighbours_even_when_it_is_gone() {
        let names = ["a", "c", "e"].map(String::from);
        for (name, next, last) in [
            ("a", "c", "e"),
            ("c", "e", "a"),
            ("e", "a", "c"),
            ("d", "e", "c"),
            ("", "a", "e"),
            ("z", "a", "e"),
        ] {
            assert_eq!(after(&names, name).as_deref(), Some(next), "after {name}");
            assert_eq!(before(&names, name).as_deref(), Some(last), "before {name}");
        }
        assert_eq!(after(&[], "a"), None);
    }
}
