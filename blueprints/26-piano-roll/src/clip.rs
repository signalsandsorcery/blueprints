//! A clip: some bars, a tempo, and notes. And the same as a timeline that a sequencer plays.

use orrery_time::{MeterChange, TempoChange, TempoMap};
use procession::{
    Lane, LaneId, LaneKind, NoteId, PPQ, Region, RegionId, Source, Ticks, Timeline, Window,
};

/// The most notes.
pub const MOST_NOTES: usize = 1024;
/// The most bars.
pub const MOST_BARS: u32 = 16;
/// The slowest and the fastest tempo, in quarter notes a minute.
pub const TEMPOS: (u32, u32) = (30, 300);
/// Ticks in a quarter note.
pub const QUARTER: Ticks = PPQ;
/// The shortest note: a 128th.
pub const SHORTEST: Ticks = PPQ / 32;
/// The most beats in a bar.
pub const MOST_BEATS: u16 = 12;

/// A note.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Note {
    /// It keeps this number through every change.
    pub id: u32,
    /// Where it starts, in ticks.
    pub start: Ticks,
    /// How long it lasts.
    pub length: Ticks,
    /// 0 to 127. Middle C is 60.
    pub key: u8,
    /// 1 to 127.
    pub velocity: u8,
}

impl Note {
    /// The tick after its last one.
    pub fn end(&self) -> Ticks {
        self.start + self.length
    }
}

/// Notes in some bars.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Clip {
    /// 1 to [`MOST_BARS`].
    pub bars: u32,
    /// Beats in a bar, the upper number of the meter.
    pub beats: u16,
    /// What a beat is, the lower number: 2, 4, 8 or 16.
    pub unit: u16,
    /// Quarter notes a minute.
    pub tempo: u32,
    /// The notes, by start and then by key.
    pub notes: Vec<Note>,
}

impl Clip {
    /// Four empty bars.
    pub fn empty() -> Clip {
        Clip {
            bars: 4,
            beats: 4,
            unit: 4,
            tempo: 100,
            notes: Vec::new(),
        }
    }

    /// Two bars to begin with.
    pub fn demo() -> Clip {
        // Start and length in sixteenths, key, velocity.
        const NOTES: [(i64, i64, u8, u8); 20] = [
            (0, 7, 45, 92),
            (0, 3, 64, 96),
            (3, 3, 67, 84),
            (6, 2, 69, 90),
            (8, 7, 41, 88),
            (8, 4, 72, 100),
            (12, 4, 69, 82),
            (16, 7, 48, 92),
            (16, 3, 67, 96),
            (19, 3, 64, 84),
            (22, 2, 62, 86),
            (24, 8, 43, 88),
            (24, 6, 62, 98),
            (30, 2, 59, 78),
            (0, 7, 60, 60),
            (8, 7, 57, 60),
            (16, 7, 60, 60),
            (24, 8, 55, 60),
            (4, 3, 52, 58),
            (20, 3, 55, 58),
        ];
        let sixteenth = PPQ / 4;
        let mut clip = Clip {
            bars: 2,
            notes: (1..)
                .zip(NOTES)
                .map(|(id, (start, length, key, velocity))| Note {
                    id,
                    start: start * sixteenth,
                    length: length * sixteenth,
                    key,
                    velocity,
                })
                .collect(),
            ..Clip::empty()
        };
        clip.tidy(&[]);
        clip
    }

    /// Ticks in a bar.
    pub fn bar(&self) -> Ticks {
        Ticks::from(self.beats) * 4 * PPQ / Ticks::from(self.unit)
    }

    /// Ticks in all bars.
    pub fn length(&self) -> Ticks {
        self.bar() * Ticks::from(self.bars)
    }

    /// Whether it is one that can be played.
    pub fn is_sound(&self) -> bool {
        // The unit first: a bar of nothing has no length.
        [2, 4, 8, 16].contains(&self.unit) && self.is_sound_in(self.length())
    }

    fn is_sound_in(&self, length: Ticks) -> bool {
        (1..=MOST_BARS).contains(&self.bars)
            && (1..=MOST_BEATS).contains(&self.beats)
            && (TEMPOS.0..=TEMPOS.1).contains(&self.tempo)
            && self.notes.len() <= MOST_NOTES
            && self.notes.iter().all(|n| {
                (0..length).contains(&n.start)
                    && n.length > 0
                    && n.length <= length - n.start
                    && n.key < 128
                    && (1..128).contains(&n.velocity)
            })
    }

    /// Bring it in order. Notes behind the end go and those across it are cut. A key can sound only once at a time, so a
    /// note ends where the next one on its key begins. Of two that begin together, one in `first` stays, or else the newer.
    pub fn tidy(&mut self, first: &[u32]) {
        let length = self.length();
        self.notes.retain(|n| (0..length).contains(&n.start));
        // Among those that begin together, the one that stays comes last.
        self.notes
            .sort_by_key(|n| (n.key, n.start, first.contains(&n.id), n.id));
        for at in 0..self.notes.len() {
            let next = self.notes.get(at + 1).copied();
            let note = &mut self.notes[at];
            let until = next
                .filter(|next| next.key == note.key)
                .map_or(length, |next| next.start);
            note.length = note.length.min(until - note.start);
        }
        self.notes.retain(|n| n.length > 0);
        self.notes.sort_by_key(|n| (n.start, n.key));
    }

    /// The tempo and the meter as a map between ticks and frames.
    pub fn tempo_map(&self, rate: u32) -> Result<TempoMap, String> {
        TempoMap::new(
            rate,
            &[TempoChange::new(0, self.tempo * 1_000)],
            &[MeterChange::new(0, self.beats, self.unit)],
        )
        .map_err(|e| format!("tempo map: {e:?}"))
    }

    /// The notes as a timeline: a lane for each key, and a region for each note.
    ///
    /// The obvious way is one region with all notes in it. But a region whose content changed begins again, and with it
    /// every note that sounds. With a region for each note, only the note that was changed is touched.
    pub fn timeline(&self) -> Timeline {
        let mut lanes: Vec<Lane> = (0..128)
            .map(|key| Lane::new(LaneId(key), LaneKind::Notes))
            .collect();
        for note in &self.notes {
            let inside =
                procession::Note::new(NoteId(0), 0, note.length, note.key, strength(note.velocity));
            lanes[usize::from(note.key)].regions.push(Region::new(
                RegionId(note.id),
                note.start,
                note.length,
                Source::Notes {
                    notes: vec![inside],
                    len: note.length,
                    window: Window::at(0),
                },
            ));
        }
        Timeline {
            lanes,
            ..Timeline::default()
        }
    }

    /// As numbers, to hand it to the audio thread of a browser: five for the clip and five for each note.
    pub fn pack(&self, out: &mut Vec<f64>) {
        out.clear();
        out.extend(
            [
                self.bars,
                u32::from(self.beats),
                u32::from(self.unit),
                self.tempo,
            ]
            .map(f64::from),
        );
        out.push(self.notes.len() as f64);
        for n in &self.notes {
            out.extend([f64::from(n.id), n.start as f64, n.length as f64]);
            out.extend([n.key, n.velocity].map(f64::from));
        }
    }

    /// The clip of these numbers. `None` if they are not one.
    pub fn unpack(numbers: &[f64]) -> Option<Clip> {
        let ([bars, beats, unit, tempo, count], notes) = numbers.split_first_chunk::<5>()?;
        let (notes, rest) = notes.as_chunks::<5>();
        let clip = Clip {
            bars: *bars as u32,
            beats: *beats as u16,
            unit: *unit as u16,
            tempo: *tempo as u32,
            notes: notes
                .iter()
                .map(|[id, start, length, key, velocity]| Note {
                    id: *id as u32,
                    start: *start as Ticks,
                    length: *length as Ticks,
                    key: *key as u8,
                    velocity: *velocity as u8,
                })
                .collect(),
        };
        (rest.is_empty() && notes.len() as f64 == *count && clip.is_sound()).then_some(clip)
    }
}

/// A velocity from 1 to 127 on the sequencer's scale, which ends at 65,535.
pub fn strength(velocity: u8) -> u16 {
    u16::from(velocity.min(127)) * 516
}

#[cfg(test)]
mod tests {
    use super::*;

    fn note(id: u32, start: Ticks, length: Ticks, key: u8) -> Note {
        Note {
            id,
            start,
            length,
            key,
            velocity: 100,
        }
    }

    #[test]
    fn a_key_sounds_once_at_a_time() {
        let mut clip = Clip::empty();
        let end = clip.length();
        clip.notes = vec![
            note(1, 0, 1_000, 60),
            note(2, 500, 1_000, 60),
            note(3, 500, 1_000, 61),
            note(4, 700, 300, 61),
            note(5, 700, 200, 61),
            note(6, end - 10, 500, 62),
            note(7, end, 500, 62),
        ];
        let mut other = clip.clone();
        clip.tidy(&[]);
        let got: Vec<_> = clip.notes.iter().map(|n| (n.id, n.length)).collect();
        assert_eq!(got, [(1, 500), (2, 1_000), (3, 200), (5, 200), (6, 10)]);
        assert!(clip.is_sound());
        // The one that was moved there stays.
        other.tidy(&[4]);
        assert!(other.notes.iter().any(|n| n.id == 4));
        assert!(other.notes.iter().all(|n| n.id != 5));
    }

    #[test]
    fn it_comes_back_from_its_numbers_and_nonsense_does_not() {
        let clip = Clip::demo();
        let mut numbers = Vec::new();
        clip.pack(&mut numbers);
        assert_eq!(Clip::unpack(&numbers), Some(clip));
        assert_eq!(Clip::unpack(&numbers[..numbers.len() - 1]), None);
        for at in 0..10 {
            for wrong in [f64::NAN, -1.0, 1e300, 0.0] {
                let mut numbers = numbers.clone();
                numbers[at] = wrong;
                // Some are still clips. None may be one that cannot be played.
                assert!(Clip::unpack(&numbers).is_none_or(|clip| clip.is_sound()));
            }
        }
        assert_eq!(Clip::unpack(&[]), None);
    }

    #[test]
    fn each_note_is_a_region_on_the_lane_of_its_key() {
        let clip = Clip::demo();
        let timeline = clip.timeline();
        let regions: usize = timeline.lanes.iter().map(|lane| lane.regions.len()).sum();
        assert_eq!((timeline.lanes.len(), regions), (128, clip.notes.len()));
    }
}
