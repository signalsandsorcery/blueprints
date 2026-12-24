//! A progression: up to eight bars, each with a chord and a meter of its own, as notes on a timeline.

use orrery_time::{MeterChange, TempoChange, TempoMap};
use procession::{
    Lane, LaneId, LaneKind, Note, NoteId, PPQ, Region, RegionId, Source, Ticks, Timeline, Window,
};

use crate::sound::Click;
use crate::theory::{DEGREES, Key, Scale};

/// The most bars.
pub const MAX_BARS: usize = 8;

/// The slowest and fastest tempo, in quarter notes a minute.
pub const TEMPO_RANGE: (u32, u32) = (40, 240);

/// The lane of the chords.
pub const CHORDS: LaneId = LaneId(1);
/// The lane of the click.
pub const CLICKS: LaneId = LaneId(2);

/// Every region's id is below this: a region for each bar in each of the two lanes.
pub const REGIONS: usize = 2 * MAX_BARS;
/// Every note's id is below this: a root and at most three strikes of four notes.
pub const NOTES: usize = 16;

/// A bar's length, and how its beats are felt.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Meter {
    /// Beats, the upper number.
    pub beats: u16,
    /// What a beat is, the lower number: 4 for a quarter note, 8 for an eighth.
    pub unit: u16,
    /// How the beats fall into groups. The first beat of each is felt.
    pub groups: &'static [u16],
}

/// The meters to choose from.
pub const METERS: [Meter; 5] = [
    meter(4, 4, &[2, 2]),
    meter(3, 4, &[3]),
    meter(5, 4, &[3, 2]),
    meter(6, 8, &[3, 3]),
    meter(7, 8, &[2, 2, 3]),
];

const fn meter(beats: u16, unit: u16, groups: &'static [u16]) -> Meter {
    Meter {
        beats,
        unit,
        groups,
    }
}

impl Meter {
    /// A beat's length.
    pub fn beat_ticks(&self) -> Ticks {
        4 * PPQ / Ticks::from(self.unit)
    }

    /// The bar's length.
    pub fn ticks(&self) -> Ticks {
        Ticks::from(self.beats) * self.beat_ticks()
    }

    /// The beats groups begin on, with each group's length in beats.
    pub fn strikes(&self) -> impl Iterator<Item = (u16, u16)> {
        self.groups.iter().scan(0, |beat, length| {
            let at = *beat;
            *beat += length;
            Some((at, *length))
        })
    }
}

/// One bar.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Bar {
    /// The chord: a degree of the key, counted from 0.
    pub degree: usize,
    /// Which of [`METERS`].
    pub meter: usize,
}

impl Bar {
    /// The bar's meter.
    pub fn meter(&self) -> Meter {
        METERS[self.meter.min(METERS.len() - 1)]
    }
}

/// A progression, all of it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Song {
    /// The key its chords are of.
    pub key: Key,
    /// Chords of four notes instead of three.
    pub sevenths: bool,
    /// Quarter notes a minute.
    pub tempo: u32,
    /// Play the chords.
    pub chords: bool,
    /// Play the click.
    pub clicks: bool,
    /// Bars in use, 1 to [`MAX_BARS`].
    pub count: usize,
    /// The bars. Those past `count` are kept and not played.
    pub bars: [Bar; MAX_BARS],
}

impl Song {
    /// Four bars of the commonest progression there is, in C.
    pub fn demo() -> Song {
        Song::of(&[(0, 0), (4, 0), (5, 0), (3, 0)])
    }

    /// Bars given as (degree, meter), in C major at 100.
    pub fn of(bars: &[(usize, usize)]) -> Song {
        let mut song = Song {
            key: Key::on(0, Scale::Major),
            sevenths: false,
            tempo: 100,
            chords: true,
            clicks: true,
            count: bars.len().clamp(1, MAX_BARS),
            bars: [Bar {
                degree: 0,
                meter: 0,
            }; MAX_BARS],
        };
        for (bar, (degree, meter)) in song.bars.iter_mut().zip(bars) {
            *bar = Bar {
                degree: *degree,
                meter: *meter,
            };
        }
        song
    }

    /// The same song with every number brought into its range.
    pub fn in_range(mut self) -> Song {
        self.tempo = self.tempo.clamp(TEMPO_RANGE.0, TEMPO_RANGE.1);
        self.count = self.count.clamp(1, MAX_BARS);
        for bar in &mut self.bars {
            bar.degree %= DEGREES;
            bar.meter = bar.meter.min(METERS.len() - 1);
        }
        self
    }

    /// The bars that are played, each with the tick it starts on.
    pub fn bars(&self) -> impl Iterator<Item = (Ticks, &Bar)> {
        self.bars[..self.count].iter().scan(0, |at, bar| {
            let start = *at;
            *at += bar.meter().ticks();
            Some((start, bar))
        })
    }

    /// The length of all bars.
    pub fn ticks(&self) -> Ticks {
        self.bars().map(|(_, bar)| bar.meter().ticks()).sum()
    }

    /// Which beat a tick is in, counted through all bars from 0.
    pub fn beat_of(&self, tick: Ticks) -> usize {
        let mut before = 0;
        for (start, bar) in self.bars() {
            let meter = bar.meter();
            if tick < start + meter.ticks() {
                return before + ((tick - start).max(0) / meter.beat_ticks()) as usize;
            }
            before += usize::from(meter.beats);
        }
        before - 1
    }

    /// The tempo and the meter of every bar.
    pub fn tempo_map(&self, rate: u32) -> Result<TempoMap, String> {
        let mut meters: Vec<MeterChange> = Vec::new();
        for (start, bar) in self.bars() {
            let Meter { beats, unit, .. } = bar.meter();
            let same = meters
                .last()
                .is_some_and(|m| (m.numerator, m.denominator) == (beats, unit));
            if !same {
                meters.push(MeterChange::new(start, beats, unit));
            }
        }
        TempoMap::new(rate, &[TempoChange::new(0, self.tempo * 1000)], &meters)
            .map_err(|e| format!("tempo map: {e:?}"))
    }

    /// The song as a timeline: a lane of chords and a lane of clicks, with one region for each bar in each.
    ///
    /// A region's version is a number made from its notes. So a change of one bar leaves the regions of all others as
    /// they were, and the sequencer lets the chord that sounds go on.
    pub fn timeline(&self) -> Timeline {
        let mut chords = Lane::new(CHORDS, LaneKind::Notes);
        let mut clicks = Lane::new(CLICKS, LaneKind::Notes);
        for (n, (start, bar)) in self.bars().enumerate() {
            let notes = if self.chords {
                self.chord_notes(bar)
            } else {
                Vec::new()
            };
            chords = chords.with_region(region(n, start, bar, notes));
            let notes = if self.clicks {
                click_notes(&bar.meter())
            } else {
                Vec::new()
            };
            clicks = clicks.with_region(region(MAX_BARS + n, start, bar, notes));
        }
        Timeline {
            lanes: vec![chords, clicks],
            ..Timeline::default()
        }
    }

    /// The root holds through the bar. The hand strikes at the start of each group of beats: that is what makes one meter
    /// feel unlike another.
    fn chord_notes(&self, bar: &Bar) -> Vec<Note> {
        let meter = bar.meter();
        let beat = meter.beat_ticks();
        let keys = self.key.chord(bar.degree, self.sevenths).keys();
        let mut notes = vec![note(0, 0, meter.ticks() * 15 / 16, keys[0], STRONG)];
        for (at, length) in meter.strikes() {
            for key in &keys[1..] {
                let from = Ticks::from(at) * beat;
                let holds = Ticks::from(length) * beat * 7 / 8;
                let velocity = if at == 0 { STRONG } else { WEAK };
                notes.push(note(notes.len(), from, holds, *key, velocity));
            }
        }
        notes
    }

    /// As many notes as a song can have. The sequencer's capacities are sized from this, so any change fits later.
    pub fn fullest() -> Song {
        Song {
            sevenths: true,
            ..Song::of(&[(0, 4); MAX_BARS])
        }
    }
}

/// How hard the first strike of a bar is, and a chord pressed by hand.
pub const STRONG: u16 = 58_000;
/// How hard the other strikes of a bar are.
const WEAK: u16 = 46_000;

fn note(id: usize, at: Ticks, holds: Ticks, key: u8, velocity: u16) -> Note {
    Note::new(NoteId(id as u32), at, holds, key, velocity)
}

fn click_notes(meter: &Meter) -> Vec<Note> {
    let beat = meter.beat_ticks();
    let click = |at: u16| {
        if at == 0 {
            Click::Bar
        } else if meter.strikes().any(|(strike, _)| strike == at) {
            Click::Group
        } else {
            Click::Beat
        }
    };
    (0..meter.beats)
        .map(|at| {
            let from = Ticks::from(at) * beat;
            note(at.into(), from, beat / 4, click(at) as u8, u16::MAX)
        })
        .collect()
}

fn region(id: usize, start: Ticks, bar: &Bar, notes: Vec<Note>) -> Region {
    let len = bar.meter().ticks();
    // FNV-1a over all that the notes are.
    let version = notes.iter().fold(0x811c_9dc5u32, |hash, n| {
        [
            n.start as u32,
            n.length as u32,
            n.key.into(),
            n.velocity.into(),
        ]
        .iter()
        .fold(hash, |hash, x| (hash ^ x).wrapping_mul(0x0100_0193))
    });
    let source = Source::Notes {
        notes,
        len,
        window: Window::at(0),
    };
    let mut region = Region::new(RegionId(id as u32), start, len, source);
    region.version = version;
    region
}

#[cfg(test)]
mod tests {
    use super::*;
    use orrery_time::Grid;

    #[test]
    fn the_groups_of_a_meter_fill_it() {
        for m in METERS {
            assert_eq!(m.groups.iter().sum::<u16>(), m.beats);
        }
        assert_eq!(METERS[4].ticks(), 7 * PPQ / 2);
        let strikes: Vec<_> = METERS[4].strikes().collect();
        assert_eq!(strikes, [(0, 2), (2, 2), (4, 3)]);
    }

    #[test]
    fn beats_and_bars_are_where_the_tempo_map_has_them() {
        let song = Song::of(&[(0, 4), (1, 0), (2, 3), (3, 3), (4, 2), (5, 1)]);
        let map = song.tempo_map(48_000).unwrap();
        let mut tick = 0;
        let mut beat = 0;
        while tick < song.ticks() {
            assert_eq!(song.beat_of(tick), beat);
            assert!(beat == 0 || song.beat_of(tick - 1) == beat - 1);
            tick = map.next_grid(tick, Grid::Beat);
            beat += 1;
        }
        assert_eq!((tick, beat), (song.ticks(), 7 + 4 + 6 + 6 + 5 + 3));
        assert_eq!(song.beat_of(song.ticks() + 5), beat - 1);
        let bars: Vec<_> = song.bars().map(|(start, _)| start).collect();
        let mut from_map = vec![0];
        while let Some(last) = from_map.last().copied()
            && map.next_grid(last, Grid::Bar) < song.ticks()
        {
            from_map.push(map.next_grid(last, Grid::Bar));
        }
        assert_eq!(bars, from_map);
    }

    #[test]
    fn a_change_of_one_bar_leaves_the_others_as_they_were() {
        let song = Song::demo();
        let mut other = song;
        other.bars[2].degree = 1;
        let (a, b) = (song.timeline(), other.timeline());
        for (lane, (a, b)) in a.lanes.iter().zip(&b.lanes).enumerate() {
            for (bar, (a, b)) in a.regions.iter().zip(&b.regions).enumerate() {
                assert_eq!(a.version == b.version, (lane, bar) != (0, 2));
            }
        }
    }

    #[test]
    fn no_song_has_more_notes_than_the_fullest() {
        let notes = |song: Song| -> usize {
            let timeline = song.timeline();
            let regions = timeline.lanes.iter().flat_map(|lane| &lane.regions);
            regions
                .map(|region| match &region.source {
                    Source::Notes { notes, .. } => {
                        assert!((region.id.0 as usize) < REGIONS);
                        assert!(notes.iter().all(|n| (n.id.0 as usize) < NOTES));
                        notes.len()
                    }
                    _ => 0,
                })
                .sum()
        };
        let most = notes(Song::fullest());
        for meter in 0..METERS.len() {
            let mut song = Song::of(&[(6, meter); MAX_BARS]);
            song.sevenths = true;
            assert!(notes(song) <= most);
        }
    }
}
