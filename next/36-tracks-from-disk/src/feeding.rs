//! The thread that reads the disk for all tracks, one read at a time.
//!
//! `scriptorium-stream` says how much each track needs the next read, and picks the one that needs it most. A place that is
//! prepared for a jump ranks behind all that is heard now, and of those places the emptiest comes first. So all tracks have the
//! beginning of the new place soon, and a jump waits for no single one.

use std::time::Duration;

use scriptorium_stream::{Again, Feeder, Frames, Need, Next, next_up};

/// The feeders of all tracks.
pub struct Feeding<S: Frames> {
    tracks: Vec<(String, Feeder<S>)>,
}

impl<S: Frames> Feeding<S> {
    /// These tracks, by name.
    pub fn new(tracks: Vec<(String, Feeder<S>)>) -> Feeding<S> {
        Feeding { tracks }
    }

    /// Which track needs the next read, or how long there is nothing to do.
    pub fn turn(&mut self) -> Next {
        self.turn_among(|_| true)
    }

    /// The same among some of the tracks. For a disk that takes several orders at once: who waits for bytes needs no turn.
    pub fn turn_among(&mut self, asked: impl Fn(usize) -> bool) -> Next {
        let needs = self.tracks.iter_mut().enumerate();
        next_up(needs.map(|(track, (_, feeder))| match asked(track) {
            true => feeder.need(),
            false => Need {
                again: Again::NotYet,
                ..feeder.need()
            },
        }))
    }

    /// The feeder of one track, to give its file bytes that have arrived.
    pub fn feeder(&mut self, track: usize) -> Option<&mut Feeder<S>> {
        self.tracks.get_mut(track).map(|(_, feeder)| feeder)
    }

    /// Read once for this track. An error is said once, with the track's name, and the others go on.
    pub fn serve(&mut self, track: usize) -> Result<(), String> {
        let (name, feeder) = &mut self.tracks[track];
        feeder.fill().map_err(|e| format!("{name}: {e}"))?;
        Ok(())
    }

    /// Read until nothing is missing. For a render that waits for the disk.
    pub fn catch_up(&mut self) -> Result<(), String> {
        while let Next::Serve(track) = self.turn() {
            self.serve(track)?;
        }
        Ok(())
    }

    /// Read until the player is gone. This is all that the disk's thread does. `said` gets what went wrong.
    pub fn run(mut self, mut said: impl FnMut(String)) {
        while !self.tracks.iter().all(|(_, feeder)| feeder.reader_gone()) {
            match self.turn() {
                Next::Serve(track) => {
                    if let Err(error) = self.serve(track) {
                        said(error);
                    }
                }
                // Not longer than this, so that a jump is seen soon.
                Next::Wait(time) => std::thread::sleep(time.min(Duration::from_millis(5))),
            }
        }
    }
}
