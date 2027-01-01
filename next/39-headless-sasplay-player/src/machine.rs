//! Playing without anybody watching.
//!
//! [`Machine`] keeps what should be playing ([`State`]) apart from what plays it. The sound card can be missing or go away,
//! and so can the folder, when it is on a stick. Neither ends the program. It waits, looks again, and goes on from the
//! state, which is also what is written down for a power cut.
//!
//! A song that is already playing needs its file no more. While it plays, the next one is read, so that it is ready.
//!
//! Everything happens in [`Machine::turn`], which the program calls a hundred times a second with the time. The self-test
//! calls it with a time of its own, so that hours pass in a minute.

use std::collections::BTreeSet;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use aethergate::{Direction, Host, OpenRequest, Process, Stream, Want};
use minstrel_engine::MinstrelControls;
use minstrel_engine::song::{Ending, PlayableSong, RATE};

use crate::deck::{Playing, Remote, deck};
use crate::folder::{Loader, Read, after, before, songs};
use crate::store::State;

/// How often to call [`Machine::turn`].
pub const TURN: Duration = Duration::from_millis(10);
/// How long to wait before the device or the folder is tried again.
const TRY_AGAIN: Duration = Duration::from_secs(1);
/// A device that has asked for no sound for this long has stopped, whatever it says.
const STUCK: Duration = Duration::from_secs(3);
/// After this much sound a trouble is over, and the same one is news again.
const WELL: Duration = Duration::from_secs(60);
/// The most lines about one trouble.
const LINES: usize = 8;

/// What the keys do.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Key {
    /// Stop if it plays, go on if it does not.
    StartStop,
    /// The next song. After the last comes the first.
    Next,
    /// The song before.
    Back,
    /// To this scene of the song, counted from 0, as soon as the one that sounds is over.
    Scene(usize),
    /// Once more the passage that the artist marked for it.
    Stay,
}

impl Key {
    /// Read a line. An empty one, which is Enter alone, starts and stops.
    pub fn read(line: &str) -> Option<Key> {
        match line.trim() {
            "" | "p" => Some(Key::StartStop),
            "n" | "+" => Some(Key::Next),
            "b" | "-" => Some(Key::Back),
            "s" | "*" => Some(Key::Stay),
            number => match number.parse::<usize>() {
                Ok(n @ 1..=99) => Some(Key::Scene(n - 1)),
                _ => None,
            },
        }
    }
}

/// An open device.
struct Sound {
    remote: Remote,
    stream: Stream,
    /// The controls of the song that was handed over last.
    controls: Option<Arc<MinstrelControls>>,
    since: Duration,
    /// The last count of frames, and when it last grew.
    frames: u64,
    grew: Duration,
}

/// The song that should be playing.
struct Cue {
    song: PlayableSong,
    /// Whether it was handed over to the sound that is open.
    started: bool,
}

/// The player: what it should play, and the sound and the song if there are any.
pub struct Machine<H> {
    host: H,
    folder: PathBuf,
    state: State,
    sound: Option<Sound>,
    sound_at: Duration,
    cue: Option<Cue>,
    /// Another song was asked for, or the last one is over.
    step: Option<Key>,
    /// The song that comes next, or why it cannot.
    ahead: Option<Read>,
    loader: Loader,
    folder_at: Duration,
    folder_bad: Duration,
    /// What the log has been told: about the sound and about the folder since each was last well, about songs for ever.
    said: Vec<String>,
    folder_said: Vec<String>,
    named: BTreeSet<String>,
    news: Vec<String>,
    /// Songs handed to the deck, and songs that came back.
    played: [u64; 2],
}

impl<H> std::fmt::Debug for Machine<H> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Machine")
            .field("state", &self.state)
            .field("sounds", &self.sound.is_some())
            .finish_non_exhaustive()
    }
}

impl<H: Host> Machine<H> {
    /// A player of the songs in `folder` that goes on from `state`. It opens the device at its first [`Machine::turn`].
    pub fn new(host: H, folder: PathBuf, state: State) -> Machine<H> {
        Machine {
            host,
            loader: Loader::new(folder.clone()),
            folder,
            state,
            sound: None,
            sound_at: Duration::ZERO,
            cue: None,
            step: None,
            ahead: None,
            folder_at: Duration::ZERO,
            folder_bad: Duration::ZERO,
            said: Vec::new(),
            folder_said: Vec::new(),
            named: BTreeSet::new(),
            news: Vec::new(),
            played: [0; 2],
        }
    }

    /// What it plays, or would play if it could.
    pub fn state(&self) -> &State {
        &self.state
    }

    /// Whether to write the state down, if `kept` is what was written last. A song that could not be read yet is no news:
    /// with a folder full of broken files the memory card would be written to all day.
    pub fn is_news(&self, kept: &State) -> bool {
        self.state.playing != kept.playing || (self.cue.is_some() && self.state != *kept)
    }

    /// Whether a song is being read.
    pub fn is_reading(&self) -> bool {
        self.loader.is_busy()
    }

    /// How many songs were handed to the audio callback, and how many it has given back.
    pub fn played(&self) -> [u64; 2] {
        self.played
    }

    /// A key was pressed. Stopping, and choosing a song, count without a device too.
    pub fn press(&mut self, key: Key) {
        let controls = self
            .sound
            .as_ref()
            .and_then(|sound| sound.controls.as_ref());
        let cue = self.cue.as_ref().filter(|cue| cue.started);
        match key {
            Key::StartStop => {
                self.state.playing = !self.state.playing;
                if let Some(controls) = controls {
                    controls.set_paused(!self.state.playing);
                }
            }
            // The song that plays goes on until the other one is ready.
            Key::Next | Key::Back => self.step = Some(key),
            Key::Scene(scene) => {
                // Between two songs there is no scene to go to.
                let (Some(cue), Some(controls)) = (cue, controls) else {
                    return;
                };
                match cue.song.theme_of_scene(scene) {
                    Some(theme) => controls.request_theme(theme),
                    None => self.news.push(format!("no scene {}", scene + 1)),
                }
            }
            Key::Stay => {
                if let (Some(_), Some(controls)) = (cue, controls) {
                    controls.request_stay();
                }
            }
        }
    }

    /// Do what is due at `now`, a time that only grows. Returns lines for the log, and never the same trouble again and
    /// again: a player that waits a week for its sound card must not fill its memory card with it.
    pub fn turn(&mut self, now: Duration) -> Vec<String> {
        self.keep_sound(now);
        self.follow();
        self.choose(now);
        self.start();
        std::mem::take(&mut self.news)
    }

    // The sound card.

    fn keep_sound(&mut self, now: Duration) {
        if let Some(sound) = &mut self.sound {
            self.played[1] += sound.remote.clear();
            let Err(error) = sound.check(now) else {
                if now.saturating_sub(sound.since) >= WELL {
                    self.said.clear();
                }
                return;
            };
            // With the stream goes the song on it. It begins again on the next one, in the scene it was in.
            self.sound = None;
            self.sound_at = now + TRY_AGAIN;
            self.played[1] = self.played[0];
            if let Some(cue) = &mut self.cue {
                cue.started = false;
            }
            self.trouble(format!("no sound: {error}"));
        } else if now >= self.sound_at {
            self.sound_at = now + TRY_AGAIN;
            match self.open(now) {
                Ok(sound) => {
                    let granted = sound.stream.granted();
                    let line = format!("sound on {} at {} Hz", granted.device.0, granted.rate);
                    self.sound = Some(sound);
                    self.trouble(line);
                }
                Err(error) => self.trouble(format!("no sound: {error}")),
            }
        }
    }

    fn open(&self, now: Duration) -> Result<Sound, String> {
        let (deck, remote) = deck();
        let mut request = OpenRequest::new(Direction::Output);
        request.rate = Want::Require(RATE);
        let stream = self
            .host
            .open(&request, Box::new(deck))
            .map_err(|e| e.to_string())?;
        Ok(Sound {
            remote,
            stream,
            controls: None,
            since: now,
            frames: 0,
            grew: now,
        })
    }

    /// A line about the sound, if the log does not have it yet.
    fn trouble(&mut self, line: String) {
        once(&mut self.said, &mut self.news, line);
    }

    // The songs.

    /// See where the song is. When it is over, the next one is due.
    fn follow(&mut self) {
        let controls = self.sound.as_ref().and_then(|s| s.controls.as_ref());
        let (Some(Cue { started: true, .. }), Some(controls)) = (&self.cue, controls) else {
            return;
        };
        if let Some(theme) = controls.current_theme() {
            self.state.place = theme.0 as usize;
        }
        if controls.is_finished() && self.step.is_none() {
            self.step = Some(Key::Next);
        }
    }

    /// Find the song that should play, and then the one after it.
    fn choose(&mut self, now: Duration) {
        if let Some(read) = self.loader.take() {
            self.ahead = Some(read);
        }
        if self.step.is_none() && self.cue.is_some() && self.ahead.is_some() {
            return;
        }
        if now < self.folder_at || self.loader.is_busy() && self.step.is_none() {
            return;
        }
        // Without its folder nothing moves on: when the stick is back, it goes on with the song it was at.
        let names = match songs(&self.folder) {
            Ok(names) => names,
            Err(error) => {
                (self.folder_at, self.folder_bad) = (now + TRY_AGAIN, now);
                self.ahead = None;
                return once(&mut self.folder_said, &mut self.news, error);
            }
        };
        if now.saturating_sub(self.folder_bad) >= WELL {
            self.folder_said.clear();
        }
        if let Some(step) = self.step.take() {
            // It could not be read before. Perhaps it can now.
            self.ahead.take_if(|(_, song)| song.is_err());
            self.go(step, &names);
        } else if self.state.song.is_empty() {
            self.go(Key::Next, &names);
        }
        if self.cue.is_some() {
            if let Some(next) = after(&names, &self.state.song) {
                self.loader.ask(&next);
            }
            return;
        }
        match self.ahead.take() {
            Some((name, song)) if name == self.state.song => match song {
                Ok(song) => {
                    self.cue = Some(Cue {
                        song,
                        started: false,
                    });
                }
                Err(error) => {
                    let line = format!("{name} is left out: {error}");
                    if self.named.insert(line.clone()) {
                        self.news.push(line);
                    }
                    self.go(Key::Next, &names);
                    // If no song can be played, this goes round and round. Not too fast.
                    self.folder_at = now + TRY_AGAIN / 10;
                }
            },
            _ => self.loader.ask(&self.state.song),
        }
    }

    /// To the song after this one, or before it.
    fn go(&mut self, step: Key, names: &[String]) {
        let song = match step {
            Key::Back => before(names, &self.state.song),
            _ => after(names, &self.state.song),
        };
        self.cue = None;
        self.state.song = song.unwrap_or_default();
        self.state.place = 0;
    }

    /// Put the song on the deck, if both are there and it is not on it yet.
    fn start(&mut self) {
        let (Some(sound), Some(cue)) = (&mut self.sound, &mut self.cue) else {
            return;
        };
        if cue.started {
            return;
        }
        // `None`: the song may be another one by now, with fewer scenes. Then it starts at its beginning.
        let song = cue.song.starting_at(self.state.place);
        let controls = Arc::new(MinstrelControls::default());
        controls.set_paused(!self.state.playing);
        let song = song.as_ref().unwrap_or(&cue.song);
        let mut process = song.start(Ending::Stop, Arc::clone(&controls));
        process.prepare(sound.stream.granted());
        let playing = Playing {
            process,
            controls: Arc::clone(&controls),
        };
        if sound.remote.play(playing) {
            cue.started = true;
            sound.controls = Some(controls);
            self.played[0] += 1;
        }
    }
}

/// A line for the log, if it was not said yet and not too much was.
fn once(said: &mut Vec<String>, news: &mut Vec<String>, line: String) {
    if !said.contains(&line) && said.len() < LINES {
        said.push(line.clone());
        news.push(line);
    }
}

impl Sound {
    /// An error means that this device is done.
    fn check(&mut self, now: Duration) -> Result<(), String> {
        if self.stream.is_stopped() || self.stream.is_poisoned() {
            return Err(match self.stream.ended_by() {
                Some(event) => format!("the device stopped ({event:?})"),
                None => "the device stopped".into(),
            });
        }
        let frames = self.remote.frames();
        if frames != self.frames {
            (self.frames, self.grew) = (frames, now);
        } else if now.saturating_sub(self.grew) >= STUCK {
            return Err("the device asks for no more sound".into());
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_line_is_a_key() {
        for (line, key) in [
            ("", Some(Key::StartStop)),
            ("p\r", Some(Key::StartStop)),
            ("+", Some(Key::Next)),
            (" b ", Some(Key::Back)),
            ("*", Some(Key::Stay)),
            ("1", Some(Key::Scene(0))),
            ("12", Some(Key::Scene(11))),
            ("0", None),
            ("100", None),
            ("-1", None),
            ("x", None),
        ] {
            assert_eq!(Key::read(line), key, "{line:?}");
        }
    }
}
