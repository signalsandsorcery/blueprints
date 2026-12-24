//! A few bars to play: a list of notes with their beats. The self-test, `--render` and the page use it.
//!
//! A real app would put a sequencer here. This list is enough to hear a synth.

use crate::engine::Frame;

/// One note of a tune.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Note {
    /// The beat it starts on, counted from 0. A beat is a quarter note.
    pub beat: f32,
    /// How many beats the key is held.
    pub beats: f32,
    /// The key: 60.0 is middle C.
    pub key: f32,
    /// How hard, above 0 and up to 1.
    pub velocity: f32,
}

/// Notes and a tempo.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Tune {
    /// Quarter notes a minute.
    pub tempo: f32,
    /// The length in beats: where the tune would start again.
    pub beats: f32,
    /// The notes, in any order.
    pub notes: &'static [Note],
}

const fn note(beat: f32, beats: f32, key: f32, velocity: f32) -> Note {
    Note {
        beat,
        beats,
        key,
        velocity,
    }
}

/// Four bars: A minor, F, C, G. A bass note and a chord in each bar, and eight notes on top.
pub const DEMO: Tune = Tune {
    tempo: 104.0,
    beats: 16.0,
    notes: &[
        // A minor
        note(0.0, 3.5, 33.0, 0.5),
        note(0.0, 3.5, 57.0, 0.25),
        note(0.0, 3.5, 60.0, 0.25),
        note(0.0, 3.5, 64.0, 0.25),
        note(0.0, 0.4, 69.0, 0.4),
        note(0.5, 0.4, 72.0, 0.3),
        note(1.0, 0.4, 76.0, 0.35),
        note(1.5, 0.4, 72.0, 0.3),
        note(2.0, 0.4, 69.0, 0.4),
        note(2.5, 0.4, 72.0, 0.3),
        note(3.0, 0.4, 76.0, 0.35),
        note(3.5, 0.4, 81.0, 0.3),
        // F
        note(4.0, 3.5, 29.0, 0.5),
        note(4.0, 3.5, 57.0, 0.25),
        note(4.0, 3.5, 60.0, 0.25),
        note(4.0, 3.5, 65.0, 0.25),
        note(4.0, 0.4, 69.0, 0.4),
        note(4.5, 0.4, 72.0, 0.3),
        note(5.0, 0.4, 77.0, 0.35),
        note(5.5, 0.4, 72.0, 0.3),
        note(6.0, 0.4, 69.0, 0.4),
        note(6.5, 0.4, 72.0, 0.3),
        note(7.0, 0.4, 77.0, 0.35),
        note(7.5, 0.4, 81.0, 0.3),
        // C
        note(8.0, 3.5, 36.0, 0.5),
        note(8.0, 3.5, 55.0, 0.25),
        note(8.0, 3.5, 60.0, 0.25),
        note(8.0, 3.5, 64.0, 0.25),
        note(8.0, 0.4, 67.0, 0.4),
        note(8.5, 0.4, 72.0, 0.3),
        note(9.0, 0.4, 76.0, 0.35),
        note(9.5, 0.4, 72.0, 0.3),
        note(10.0, 0.4, 67.0, 0.4),
        note(10.5, 0.4, 72.0, 0.3),
        note(11.0, 0.4, 76.0, 0.35),
        note(11.5, 0.4, 79.0, 0.3),
        // G
        note(12.0, 3.5, 31.0, 0.5),
        note(12.0, 3.5, 55.0, 0.25),
        note(12.0, 3.5, 59.0, 0.25),
        note(12.0, 3.5, 62.0, 0.25),
        note(12.0, 0.4, 67.0, 0.4),
        note(12.5, 0.4, 71.0, 0.3),
        note(13.0, 0.4, 74.0, 0.35),
        note(13.5, 0.4, 71.0, 0.3),
        note(14.0, 0.4, 67.0, 0.4),
        note(14.5, 0.4, 71.0, 0.3),
        note(15.0, 0.4, 74.0, 0.35),
        note(15.5, 0.4, 79.0, 0.3),
    ],
};

impl Tune {
    /// The frames a note's key goes down and up on, counted from the tune's first beat.
    pub fn frames(&self, note: &Note, rate: u32) -> (Frame, Frame) {
        let frame = |beat: f32| self.frame_of(f64::from(beat), rate);
        (frame(note.beat), frame(note.beat + note.beats))
    }

    /// The frame a beat falls on, counted from the tune's first beat.
    pub fn frame_of(&self, beat: f64, rate: u32) -> Frame {
        (beat * 60.0 / f64::from(self.tempo) * f64::from(rate)).round() as Frame
    }

    /// The tune's length in frames.
    pub fn length(&self, rate: u32) -> Frame {
        self.frame_of(f64::from(self.beats), rate)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_demo_fits_the_engine() {
        // Every note is inside the tune, and no more keys are down at once than there are voices.
        for note in DEMO.notes {
            assert!(note.beat >= 0.0 && note.beat + note.beats <= DEMO.beats);
            assert!(note.velocity > 0.0 && note.velocity <= 1.0);
        }
        let down_at = |beat: f32| {
            let held = |n: &&Note| n.beat <= beat && beat < n.beat + n.beats;
            DEMO.notes.iter().filter(held).count()
        };
        let most = (0..160).map(|n| down_at(n as f32 / 10.0)).max();
        assert!(most.is_some_and(|most| most <= crate::engine::NOTES));
        // Twice the notes are messages, and the instrument lets 256 wait.
        assert!(2 * DEMO.notes.len() <= 256);
    }

    #[test]
    fn beats_fall_on_whole_frames() {
        let tune = Tune {
            tempo: 120.0,
            ..DEMO
        };
        assert_eq!(tune.frame_of(1.0, 48_000), 24_000);
        assert_eq!(tune.length(48_000), 16 * 24_000);
        let (on, off) = tune.frames(&tune.notes[5], 48_000);
        assert_eq!((on, off), (12_000, 21_600));
    }
}
