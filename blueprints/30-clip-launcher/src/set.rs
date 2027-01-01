//! The set: which clip is in which cell of the grid, and the clock that all of them follow.
//!
//! ```text
//!             drums   bass   chords ...      a column is a track: one clip at a time
//!  scene 1    [ A ]   [   ]  [ D ]           a row is a scene: started together
//!  scene 2    [ B ]   [ C ]  [ D ]
//! ```
//!
//! Orrery's [`TempoMap`] says on which frame a beat falls. A bar seldom lasts a whole number of frames: at 97.3 beats a
//! minute and 44 100 Hz it is 108 776.978 of them. The map rounds every beat by itself, from the beginning, so the
//! rounding never adds up.

use std::sync::Arc;

use cantrips::sampler::Source;
use orrery_time::{Frame, MeterChange, PPQ, TempoChange, TempoMap};

/// The columns of the grid.
pub const TRACKS: usize = 5;
/// The rows of the grid.
pub const SCENES: usize = 5;
/// The beats of a bar.
pub const BEATS: u64 = 4;
/// The slowest and the fastest tempo, in beats a minute.
pub const TEMPOS: std::ops::RangeInclusive<f64> = 40.0..=240.0;
/// How long a clip takes to fall silent when it is cut.
pub const FADE_MS: u32 = 5;
/// The most bars a clip can last.
pub const MOST_BARS: u32 = 8;

/// The tempo and the sample rate: on which frame each beat falls.
#[derive(Clone, Debug)]
pub struct Clock {
    map: TempoMap,
}

impl Clock {
    /// A clock for this many beats a minute. Orrery counts in thousandths of them.
    pub fn new(rate: u32, tempo: f64) -> Result<Clock, String> {
        if !TEMPOS.contains(&tempo) {
            let (least, most) = (TEMPOS.start(), TEMPOS.end());
            return Err(format!("the tempo can be from {least} to {most}"));
        }
        let tempo = TempoChange::from_bpm(0, tempo);
        let map = TempoMap::new(rate, &[tempo], &[MeterChange::new(0, BEATS as u16, 4)])
            .map_err(|e| format!("no clock at {rate} Hz: {e:?}"))?;
        Ok(Clock { map })
    }

    /// Frames a second.
    pub fn rate(&self) -> u32 {
        self.map.sample_rate()
    }

    /// Beats a minute.
    pub fn tempo(&self) -> f64 {
        f64::from(self.map.milli_bpm_at(0)) / 1_000.0
    }

    /// The frame that a beat begins on, both counted from 0.
    pub fn beat(&self, beat: u64) -> Frame {
        self.map.frame_at(beat as i64 * PPQ)
    }

    /// The frame that a bar begins on, both counted from 0.
    pub fn bar(&self, bar: u64) -> Frame {
        self.beat(bar * BEATS)
    }

    /// The frame that a sixteenth begins on.
    pub fn sixteenth(&self, step: u64) -> Frame {
        self.map.frame_at(step as i64 * PPQ / 4)
    }

    /// The frames of a cut's fade.
    pub fn fade(&self) -> usize {
        (self.rate() * FADE_MS / 1_000).max(1) as usize
    }
}

/// What is in a cell of the grid: a sound that begins again after a number of bars. It begins and ends in silence, so that
/// one round can follow the other.
#[derive(Debug)]
pub struct Loop {
    /// Its name.
    pub name: String,
    /// How many bars it lasts.
    pub bars: u32,
    /// Its samples, left and right, made for the set's clock. It is silent for as long as they are shorter than its bars.
    pub sides: [Vec<f32>; 2],
}

/// The grid with its clock.
#[derive(Debug)]
pub struct Set {
    clock: Clock,
    cells: [[Option<Loop>; SCENES]; TRACKS],
}

impl Set {
    /// These clips, by track and then by scene. Their samples are made for this clock.
    pub fn new(clock: Clock, cells: [[Option<Loop>; SCENES]; TRACKS]) -> Result<Set, String> {
        for cell in cells.iter().flatten().flatten() {
            if !(1..=MOST_BARS).contains(&cell.bars) {
                return Err(format!("{} cannot last {} bars", cell.name, cell.bars));
            }
        }
        Ok(Set { clock, cells })
    }

    /// The clock that all clips follow.
    pub fn clock(&self) -> &Clock {
        &self.clock
    }

    /// What is in a cell. Outside of the grid there is nothing.
    pub fn cell(&self, track: usize, scene: usize) -> Option<&Loop> {
        self.cells.get(track)?.get(scene)?.as_ref()
    }
}

/// The sound of one cell. It holds the whole set, so a set lives until its last sound has faded out.
#[derive(Clone, Debug)]
pub struct Cell {
    /// The set it is in.
    pub set: Arc<Set>,
    /// The column.
    pub track: usize,
    /// The row.
    pub scene: usize,
}

/// How `cantrips` reads it.
impl Source for Cell {
    fn channel_count(&self) -> usize {
        2
    }

    fn channel(&self, index: usize) -> Option<&[f32]> {
        let cell = self.set.cell(self.track, self.scene)?;
        cell.sides.get(index).map(Vec::as_slice)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_rounding_of_a_bar_never_adds_up() {
        let clock = Clock::new(44_100, 97.3).unwrap();
        // 4 beats of 60 / 97.3 seconds.
        let bar = 44_100.0 * 240.0 / 97.3;
        assert_eq!(clock.bar(1), 108_777);
        // After three hours it is still less than one frame away.
        let off = clock.bar(4_400) as f64 - 4_400.0 * bar;
        assert!((0.0..1.0).contains(&off), "{off}");
    }

    #[test]
    fn nonsense_is_refused() {
        for (rate, tempo) in [
            (0, 120.0),
            (48_000, 0.0),
            (48_000, f64::NAN),
            (48_000, 300.0),
        ] {
            assert!(Clock::new(rate, tempo).is_err(), "{rate} Hz, {tempo}");
        }
        let clock = Clock::new(48_000, 120.0).unwrap();
        let mut cells = [const { [const { None }; SCENES] }; TRACKS];
        cells[0][0] = Some(Loop {
            name: "Long".into(),
            bars: MOST_BARS + 1,
            sides: [Vec::new(), Vec::new()],
        });
        assert!(Set::new(clock, cells).is_err());
    }
}
