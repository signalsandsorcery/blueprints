//! The audio callback: it plays one song and then the one it is handed.
//!
//! A song that is ready to play arrives through a queue, and the one it takes the place of goes back through another. So
//! the callback never asks for memory, and never gives any back. The thread that made the song also throws it away.

use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

use aethergate::{Granted, Io, Process};
use minstrel_engine::{MinstrelControls, MinstrelProcess};
use runecraft_core::handoff::{Consumer, Producer, ring};

/// A song that is ready to play.
pub struct Playing {
    /// The player of the song, prepared for the device.
    pub process: MinstrelProcess,
    /// The player's controls.
    pub controls: Arc<MinstrelControls>,
}

/// The callback's side.
pub struct Deck {
    now: Option<Box<Playing>>,
    next: Option<Box<Playing>>,
    /// How many frames the song that has to go was hushed for.
    hushed: usize,
    songs: Consumer<Box<Playing>>,
    done: Producer<Box<Playing>>,
    frames: Arc<AtomicU64>,
}

/// The other side: it hands songs over and takes them back.
pub struct Remote {
    songs: Producer<Box<Playing>>,
    done: Consumer<Box<Playing>>,
    frames: Arc<AtomicU64>,
}

/// A song that has to go is silent after 5 ms. It is given twice that.
const HUSH: usize = minstrel_engine::song::RATE as usize / 100;

/// A deck with no song on it, and its remote.
pub fn deck() -> (Deck, Remote) {
    let (songs_in, songs) = ring(4);
    let (done, done_out) = ring(4);
    let frames = Arc::new(AtomicU64::new(0));
    let deck = Deck {
        now: None,
        next: None,
        hushed: 0,
        songs,
        done,
        frames: Arc::clone(&frames),
    };
    let remote = Remote {
        songs: songs_in,
        done: done_out,
        frames,
    };
    (deck, remote)
}

impl Remote {
    /// Hand a song over. It begins at once, and a song that still plays is turned down first. `false`: there is no room,
    /// because the callback does not run. Try again later.
    pub fn play(&mut self, song: Playing) -> bool {
        self.songs.push(Box::new(song)).is_ok()
    }

    /// Throw the songs away that are done, and say how many.
    pub fn clear(&mut self) -> u64 {
        std::iter::from_fn(|| self.done.pop()).count() as u64
    }

    /// How many frames the device has asked for.
    pub fn frames(&self) -> u64 {
        self.frames.load(Ordering::Relaxed)
    }
}

impl Deck {
    /// Put the next song on, if there is one and the old one is silent.
    fn change(&mut self, frames: usize) {
        if self.next.is_none() {
            self.next = self.songs.pop();
        }
        if self.next.is_none() {
            return;
        }
        if let Some(old) = self.now.take() {
            if !old.controls.is_finished() && self.hushed < HUSH {
                // A song that is paused fades out by itself, so there is no click.
                old.controls.set_paused(true);
                self.hushed += frames;
                self.now = Some(old);
                return;
            }
            if let Err(old) = self.done.push(old) {
                self.now = Some(old);
                return;
            }
        }
        self.now = self.next.take();
        self.hushed = 0;
    }
}

impl Process for Deck {
    fn prepare(&mut self, _: &Granted) {}

    fn process(&mut self, io: &mut Io<'_>) {
        self.change(io.frames);
        self.frames.fetch_add(io.frames as u64, Ordering::Relaxed);
        match &mut self.now {
            Some(song) => song.process.process(io),
            None => io.output.fill(0.0),
        }
    }
}
