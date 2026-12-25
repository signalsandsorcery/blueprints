//! The phrase: the notes as they were played, how much they are tightened, and Undo.
//!
//! The played notes are kept as they came. Tighten is a view of them: [`view`] works out the notes that sound, every
//! time anew, from the played ones, the lines and the amount. Nothing is written over.
//!
//! Where a line is, and a place part of the way to it, is arithmetic of time: Orrery does it
//! ([`TempoMap::nearest_line`] and [`toward`]). What that means for whole notes is in [`crate::rules`].

use orrery_time::{Lines, MeterChange, PPQ, TempoChange, TempoMap, toward};

pub use crate::rules::{Ends, Note, Ticks};
use crate::rules::{Rules, tighten};

/// Bars in the round, each of four quarter notes.
pub const BARS: u32 = 4;
/// Quarter notes in the round.
pub const BEATS: u32 = 4 * BARS;
/// Ticks in the round.
pub const ROUND: Ticks = BEATS as Ticks * PPQ;
/// The shortest note: a 128th.
pub const SHORTEST: Ticks = PPQ / 32;
/// The most notes.
pub const MOST_NOTES: usize = 1024;
/// How many changes can be taken back.
pub const STEPS: usize = 64;
/// All of the way to the line, in thousandths.
pub const ALL: u16 = 1_000;

/// The lines that notes are moved towards.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Grid {
    /// The note between two lines: 4 for quarters, 8, 16 or 32.
    pub note: u16,
    /// Three lines in the place of two.
    pub triplets: bool,
    /// Where the second of every two lines lies between its neighbours, in thousandths: 500 is the middle, which is no
    /// swing, and 667 is a triplet's swing. Up to 750.
    pub swing: u16,
}

impl Grid {
    /// Sixteenths, straight.
    pub const SIXTEENTHS: Grid = Grid {
        note: 16,
        triplets: false,
        swing: 500,
    };

    /// The same as Orrery's lines, or `None` if there is no such note.
    pub fn lines(self) -> Option<Lines> {
        let known = [4, 8, 16, 32].contains(&self.note);
        let lines = Lines::of(self.note).filter(|_| known)?;
        let lines = if self.triplets {
            lines.triplets()
        } else {
            lines
        };
        Some(lines.swing(self.swing))
    }
}

/// All that Undo keeps.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Phrase {
    /// The notes as they were played, in the order of playing. No part of the app changes one.
    pub played: Vec<Note>,
    /// How far every note is moved to its line, in thousandths: 0 is the hand, 1000 is on the line.
    pub tighten: u16,
    /// The lines.
    pub grid: Grid,
    /// What becomes of a moved note's end.
    pub ends: Ends,
}

/// The notes that sound: the played ones, each moved its part of the way to the nearest line.
pub fn view(phrase: &Phrase) -> Vec<Note> {
    let rules = Rules {
        round: ROUND,
        shortest: SHORTEST,
        ends: phrase.ends,
    };
    // Only the meter matters here: the lines are counted from each bar line.
    let lines = phrase.grid.lines().zip(bars());
    tighten(&phrase.played, rules, |tick| match &lines {
        Some((lines, bars)) => toward(tick, bars.nearest_line(tick, *lines), phrase.tighten),
        None => tick,
    })
}

/// Four quarters in a bar. The tempo and the rate say nothing about where a line is.
fn bars() -> Option<TempoMap> {
    TempoMap::new(
        48_000,
        &[TempoChange::new(0, 120_000)],
        &[MeterChange::new(0, 4, 4)],
    )
    .ok()
}

/// The phrase and its past.
#[derive(Clone, Debug)]
pub struct Document {
    now: Phrase,
    done: Vec<Phrase>,
    undone: Vec<Phrase>,
    /// Whether the last step was a turn of Tighten: the next turn is the same step.
    turning: bool,
    last_id: u32,
}

impl Default for Document {
    fn default() -> Self {
        Document::new()
    }
}

impl Document {
    /// Nothing played yet, and nothing tightened.
    pub fn new() -> Document {
        Document {
            now: Phrase {
                played: Vec::new(),
                tighten: 0,
                grid: Grid::SIXTEENTHS,
                ends: Ends::Length,
            },
            done: Vec::new(),
            undone: Vec::new(),
            turning: false,
            last_id: 0,
        }
    }

    /// The phrase as it is.
    pub fn phrase(&self) -> &Phrase {
        &self.now
    }

    /// The notes that sound.
    pub fn view(&self) -> Vec<Note> {
        view(&self.now)
    }

    fn step(&mut self, turning: bool) {
        // A knob that is turned on and on is one step.
        if !(turning && self.turning) {
            if self.done.len() == STEPS {
                self.done.remove(0);
            }
            self.done.push(self.now.clone());
        }
        self.undone.clear();
        self.turning = turning;
    }

    /// A note was played. Returns its number, or `None` if it is no note of the round or there are too many.
    pub fn played(&mut self, start: Ticks, length: Ticks, key: u8, velocity: u8) -> Option<u32> {
        let is_note = (0..ROUND).contains(&start) && (1..=ROUND).contains(&length) && key < 128;
        if !is_note || self.now.played.len() >= MOST_NOTES {
            return None;
        }
        self.step(false);
        self.last_id += 1;
        self.now.played.push(Note {
            id: self.last_id,
            start,
            length,
            key,
            velocity: velocity.clamp(1, 127),
        });
        Some(self.last_id)
    }

    /// Turn Tighten, in thousandths. More than all is all.
    pub fn tighten(&mut self, per_mille: u16) {
        let per_mille = per_mille.min(ALL);
        if per_mille != self.now.tighten {
            self.step(true);
            self.now.tighten = per_mille;
        }
    }

    /// Other lines. False if there are no such lines.
    pub fn grid(&mut self, grid: Grid) -> bool {
        let grid = Grid {
            swing: grid.swing.clamp(500, 750),
            ..grid
        };
        if grid.lines().is_none() {
            return false;
        }
        if grid != self.now.grid {
            self.step(false);
            self.now.grid = grid;
        }
        true
    }

    /// What becomes of a moved note's end.
    pub fn ends(&mut self, ends: Ends) {
        if ends != self.now.ends {
            self.step(false);
            self.now.ends = ends;
        }
    }

    /// Take all notes away.
    pub fn clear(&mut self) {
        if !self.now.played.is_empty() {
            self.step(false);
            self.now.played.clear();
        }
    }

    /// Take the last change back. False if there is none.
    pub fn undo(&mut self) -> bool {
        let Some(before) = self.done.pop() else {
            return false;
        };
        self.undone.push(std::mem::replace(&mut self.now, before));
        self.turning = false;
        true
    }

    /// Do again what was taken back. False if there is nothing.
    pub fn redo(&mut self) -> bool {
        let Some(after) = self.undone.pop() else {
            return false;
        };
        self.done.push(std::mem::replace(&mut self.now, after));
        self.turning = false;
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SIXTEENTH: Ticks = PPQ / 4;

    /// Three notes: 100 ticks late on the one, 201 early on the second sixteenth, and a little before the round's end.
    fn played() -> Document {
        let mut document = Document::new();
        assert_eq!(document.played(100, 3_000, 60, 90), Some(1));
        assert_eq!(document.played(SIXTEENTH - 201, 3_000, 62, 90), Some(2));
        assert_eq!(document.played(ROUND - 300, 3_000, 64, 90), Some(3));
        document
    }

    fn starts(notes: &[Note]) -> Vec<(u32, Ticks)> {
        notes.iter().map(|n| (n.id, n.start)).collect()
    }

    #[test]
    fn tighten_moves_every_note_its_part_of_the_way_in_whole_ticks() {
        let mut document = played();
        assert_eq!(document.view(), document.phrase().played);
        document.tighten(ALL);
        // The note before the end is meant for the one, and lies there.
        assert_eq!(starts(&document.view()), [(1, 0), (3, 0), (2, SIXTEENTH)]);
        document.tighten(500);
        // Half of 201 is 100.5: to the nearer whole tick towards the line.
        assert_eq!(
            starts(&document.view()),
            [(1, 50), (2, SIXTEENTH - 100), (3, ROUND - 150)]
        );
        document.tighten(2_000);
        assert_eq!(document.phrase().tighten, ALL);
        // The played notes are as they were.
        assert_eq!(document.phrase().played, played().phrase().played);
    }

    #[test]
    fn other_lines() {
        let mut document = played();
        document.tighten(ALL);
        let quarters = Grid {
            note: 4,
            ..Grid::SIXTEENTHS
        };
        assert!(document.grid(quarters));
        assert_eq!(starts(&document.view()), [(1, 0), (2, 0), (3, 0)]);
        // Triplets of eighths: three lines in a quarter note.
        let triplets = Grid {
            note: 8,
            triplets: true,
            swing: 500,
        };
        assert!(document.grid(triplets));
        assert_eq!(starts(&document.view()), [(1, 0), (3, 0), (2, PPQ / 3)]);
        // Swung sixteenths: the second of every two lies two thirds of the way to the next.
        let swung = Grid {
            swing: 667,
            ..Grid::SIXTEENTHS
        };
        assert!(document.grid(swung));
        let second = Lines::of(16).unwrap().swing(667);
        let line = bars().unwrap().nearest_line(SIXTEENTH, second);
        assert_eq!(starts(&document.view())[2], (2, line));
        assert!(line > SIXTEENTH);
        // No such lines: a note that is none, and half notes and 64ths, which this app does not offer.
        for note in [5, 2, 64] {
            let none = Grid {
                note,
                ..Grid::SIXTEENTHS
            };
            assert!(none.lines().is_none() && !document.grid(none));
        }
        assert_eq!(document.phrase().grid, swung);
    }

    #[test]
    fn undo_gives_back_what_was_there_to_the_tick() {
        let mut document = played();
        let before = document.view();
        document.tighten(300);
        document.tighten(500);
        let half = document.view();
        // The knob turned on and on is one step.
        assert!(document.undo());
        assert_eq!(document.view(), before);
        document.tighten(ALL);
        let all = document.view();
        // The same as all at once, with no half before it.
        let mut at_once = played();
        at_once.tighten(ALL);
        assert_eq!(all, at_once.view());
        assert_ne!(all, half);
        // Back and forth.
        assert!(document.undo() && document.redo());
        assert_eq!(document.view(), all);
        document.clear();
        assert!(document.view().is_empty());
        assert!(document.undo());
        assert_eq!(document.view(), all);
        // A note taken back, and with it the turn that came before it.
        assert!(document.undo() && document.undo());
        assert_eq!(starts(&document.view()), [(1, 100), (2, SIXTEENTH - 201)]);
        assert!(document.undo() && document.undo() && !document.undo());
        assert!(document.view().is_empty());
    }

    #[test]
    fn what_is_no_note_is_refused() {
        let mut document = Document::new();
        assert_eq!(document.played(ROUND, 10, 60, 90), None);
        assert_eq!(document.played(0, 0, 60, 90), None);
        assert_eq!(document.played(0, ROUND + 1, 60, 90), None);
        assert_eq!(document.played(0, 10, 128, 90), None);
        assert!(!document.undo());
        for _ in 0..MOST_NOTES {
            assert!(document.played(0, ROUND, 60, 0).is_some());
        }
        assert_eq!(document.played(0, ROUND, 60, 90), None);
        assert_eq!(document.phrase().played[0].velocity, 1);
    }
}
