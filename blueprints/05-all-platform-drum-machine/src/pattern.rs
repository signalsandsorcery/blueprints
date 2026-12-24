//! A drum pattern, and how it becomes notes on a timeline.
//!
//! A pattern is one bar of sixteenth-note steps for eight pads, with a meter, a tempo and a swing amount. The
//! sequencer (`procession`) knows nothing about steps or swing. It plays notes at tick positions, so this module's
//! job is the arithmetic from a step to a tick. Everything after that, from tick to output frame, belongs to the
//! tempo map (`orrery-time`) and the sequencer.

use std::fmt;

use orrery_time::{MeterChange, TempoChange, TempoMap};
use procession::{
    Lane, LaneId, LaneKind, Note, NoteId, PPQ, Region, RegionId, Source, Ticks, Timeline, Window,
};

use crate::kit::{BASE_KEY, PAD_INFO, PADS};

/// The most steps a bar can have (a bar of 4/4).
pub const MAX_STEPS: usize = 16;

/// One sixteenth note, in ticks.
pub const STEP_TICKS: Ticks = PPQ / 4;

/// How long a drum note is held on the timeline. The sounds are one-shots, so this only has to be shorter than the
/// shortest gap between two steps (a quarter of an eighth note, at the most swing).
pub const NOTE_TICKS: Ticks = PPQ / 8;

/// The slowest and fastest tempo, in thousandths of a beat per minute.
pub const TEMPO_RANGE: (u32, u32) = (30_000, 300_000);

/// The least and most swing, in percent. 50 is straight; 67 is a triplet feel.
pub const SWING_RANGE: (u8, u8) = (50, 75);

/// The lane and region the pattern lives in. Their ids never change, so an edit replaces the content in place.
const LANE: LaneId = LaneId(1);
const REGION: RegionId = RegionId(1);

/// The bar's meter.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Meter {
    /// Four quarter notes: sixteen steps.
    FourFour,
    /// Seven eighth notes: fourteen steps.
    SevenEight,
}

impl Meter {
    /// Sixteenth-note steps in a bar.
    pub fn steps(self) -> usize {
        match self {
            Meter::FourFour => 16,
            Meter::SevenEight => 14,
        }
    }

    /// The bar's length in ticks.
    pub fn bar_ticks(self) -> Ticks {
        self.steps() as Ticks * STEP_TICKS
    }

    /// The meter as (numerator, denominator).
    pub fn signature(self) -> (u16, u16) {
        match self {
            Meter::FourFour => (4, 4),
            Meter::SevenEight => (7, 8),
        }
    }

    /// Read "4/4" or "7/8".
    pub fn parse(text: &str) -> Option<Meter> {
        match text.trim() {
            "4/4" => Some(Meter::FourFour),
            "7/8" => Some(Meter::SevenEight),
            _ => None,
        }
    }
}

impl fmt::Display for Meter {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let (n, d) = self.signature();
        write!(f, "{n}/{d}")
    }
}

/// What a pad does on a step.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Step {
    /// Nothing.
    #[default]
    Off,
    /// A normal hit, at half the gain of an accent.
    On,
    /// A hit at full level.
    Accent,
}

impl Step {
    /// The sequencer velocity of the step (0 to 65 535). An accent is full velocity, which the sampler plays as an
    /// exact copy of the sound.
    pub fn velocity(self) -> u16 {
        match self {
            Step::Off => 0,
            Step::On => 46_341,
            Step::Accent => u16::MAX,
        }
    }

    /// The next state when a step is toggled: off, on, accent, off.
    pub fn next(self) -> Step {
        match self {
            Step::Off => Step::On,
            Step::On => Step::Accent,
            Step::Accent => Step::Off,
        }
    }
}

/// One bar for eight pads.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Pattern {
    /// The meter. Steps past [`Meter::steps`] are kept but not played.
    pub meter: Meter,
    /// The tempo in thousandths of a beat per minute (a beat is a quarter note).
    pub milli_bpm: u32,
    /// Swing in percent: where the second sixteenth of each eighth note falls. 50 is the middle.
    pub swing: u8,
    /// `steps[pad][step]`.
    pub steps: [[Step; MAX_STEPS]; PADS],
}

impl Default for Pattern {
    fn default() -> Pattern {
        Pattern::empty()
    }
}

/// One hit of a pattern: where in the bar, which pad, how hard.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PatternHit {
    /// Ticks from the start of the bar.
    pub tick: Ticks,
    /// The pad.
    pub pad: usize,
    /// The sequencer velocity.
    pub velocity: u16,
}

impl Pattern {
    /// Nothing on any step, 4/4, 120 beats per minute, no swing.
    pub fn empty() -> Pattern {
        Pattern {
            meter: Meter::FourFour,
            milli_bpm: 120_000,
            swing: 50,
            steps: [[Step::Off; MAX_STEPS]; PADS],
        }
    }

    /// Every pad on every step. The sequencer's capacities are sized from this, so any edit fits later.
    pub fn full() -> Pattern {
        Pattern {
            steps: [[Step::Accent; MAX_STEPS]; PADS],
            ..Pattern::empty()
        }
    }

    /// The pattern the app starts with: a rock beat with a fill at the end of the bar.
    pub fn demo() -> Pattern {
        Pattern::empty()
            .with_row("kick", "X...x.....x.x...")
            .with_row("snare", "....X.......X...")
            .with_row("hat", "x.x.x.x.x.x.x.x.")
            .with_row("rim", ".......x........")
            .with_row("hitom", ".............x..")
            .with_row("lotom", "..............xx")
    }

    /// Set a pad's row from text: `X` is an accent, `x` a hit, anything else off. Unknown pads are ignored.
    pub fn with_row(mut self, pad: &str, row: &str) -> Pattern {
        if let Some(pad) = crate::kit::pad_named(pad) {
            for (step, c) in row.chars().take(MAX_STEPS).enumerate() {
                self.steps[pad][step] = match c {
                    'X' => Step::Accent,
                    'x' => Step::On,
                    _ => Step::Off,
                };
            }
        }
        self
    }

    /// The same pattern at another tempo, brought into [`TEMPO_RANGE`].
    pub fn with_tempo(mut self, milli_bpm: u32) -> Pattern {
        self.milli_bpm = milli_bpm.clamp(TEMPO_RANGE.0, TEMPO_RANGE.1);
        self
    }

    /// The same pattern with another swing, brought into [`SWING_RANGE`].
    pub fn with_swing(mut self, percent: u8) -> Pattern {
        self.swing = percent.clamp(SWING_RANGE.0, SWING_RANGE.1);
        self
    }

    /// The same pattern in another meter.
    pub fn with_meter(mut self, meter: Meter) -> Pattern {
        self.meter = meter;
        self
    }

    /// The same pattern with one step set.
    pub fn with_step(mut self, pad: usize, step: usize, to: Step) -> Pattern {
        if pad < PADS && step < MAX_STEPS {
            self.steps[pad][step] = to;
        }
        self
    }

    /// Where a step starts, in ticks from the start of the bar.
    ///
    /// Steps come in pairs, one pair per eighth note. The first of a pair is on the eighth. The second is `swing`
    /// percent of the way to the next eighth: at 50 it is the plain sixteenth, at 67 it is close to a triplet.
    pub fn step_tick(&self, step: usize) -> Ticks {
        let eighth = 2 * STEP_TICKS;
        let pair_start = (step / 2) as Ticks * eighth;
        if step.is_multiple_of(2) {
            pair_start
        } else {
            let swing = Ticks::from(self.swing.clamp(SWING_RANGE.0, SWING_RANGE.1));
            pair_start + eighth * swing / 100
        }
    }

    /// The step a tick of the bar belongs to: the last one that starts at or before it.
    pub fn step_of(&self, tick: Ticks) -> usize {
        (0..self.meter.steps())
            .rev()
            .find(|step| self.step_tick(*step) <= tick)
            .unwrap_or(0)
    }

    /// The hits of one bar, in order of time, then pad.
    pub fn hits(&self) -> Vec<PatternHit> {
        let mut hits = Vec::new();
        for step in 0..self.meter.steps() {
            for (pad, row) in self.steps.iter().enumerate() {
                let state = row[step];
                if state != Step::Off {
                    hits.push(PatternHit {
                        tick: self.step_tick(step),
                        pad,
                        velocity: state.velocity(),
                    });
                }
            }
        }
        hits
    }

    /// The pattern as a timeline: one lane, one region a bar long, one note per hit.
    ///
    /// `version` must change whenever the content does. The region keeps its id, so the sequencer replaces the
    /// content at the edit and leaves everything before it alone.
    pub fn timeline(&self, version: u32) -> Timeline {
        let bar = self.meter.bar_ticks();
        let mut notes = Vec::new();
        for step in 0..self.meter.steps() {
            for (pad, row) in self.steps.iter().enumerate() {
                let state = row[step];
                if state != Step::Off {
                    notes.push(Note::new(
                        NoteId((pad * MAX_STEPS + step) as u32),
                        self.step_tick(step),
                        NOTE_TICKS,
                        BASE_KEY + pad as u8,
                        state.velocity(),
                    ));
                }
            }
        }
        let mut region = Region::new(
            REGION,
            0,
            bar,
            Source::Notes {
                notes,
                len: bar,
                window: Window::at(0),
            },
        );
        region.version = version;
        Timeline {
            lanes: vec![Lane::new(LANE, LaneKind::Notes).with_region(region)],
            ..Timeline::default()
        }
    }

    /// The tempo map for this pattern at a sample rate: one tempo, one meter.
    pub fn tempo_map(&self, sample_rate: u32) -> Result<TempoMap, String> {
        let (numerator, denominator) = self.meter.signature();
        TempoMap::new(
            sample_rate,
            &[TempoChange::new(0, self.milli_bpm)],
            &[MeterChange::new(0, numerator, denominator)],
        )
        .map_err(|e| format!("tempo map: {e:?}"))
    }

    /// The pattern as a grid of text, one row per pad.
    pub fn grid(&self) -> String {
        let steps = self.meter.steps();
        let mut text = format!(
            "{} at {} bpm, swing {}%\n",
            self.meter,
            f64::from(self.milli_bpm) / 1000.0,
            self.swing
        );
        text.push_str("        ");
        for step in 0..steps {
            text.push(if step.is_multiple_of(4) {
                char::from_digit((step / 4 + 1) as u32, 10).unwrap_or('+')
            } else {
                '.'
            });
            text.push(' ');
        }
        text.push('\n');
        for (pad, info) in PAD_INFO.iter().enumerate() {
            text.push_str(&format!("{:<8}", info.name));
            for step in 0..steps {
                text.push(match self.steps[pad][step] {
                    Step::Off => '.',
                    Step::On => 'x',
                    Step::Accent => 'X',
                });
                text.push(' ');
            }
            text.push('\n');
        }
        text
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_bar_of_four_four_is_sixteen_steps_and_seven_eight_is_fourteen() {
        assert_eq!(Meter::FourFour.bar_ticks(), 4 * PPQ);
        assert_eq!(Meter::SevenEight.bar_ticks(), 7 * PPQ / 2);
        assert_eq!(Meter::parse("7/8"), Some(Meter::SevenEight));
        assert_eq!(Meter::parse("3/4"), None);
        assert_eq!(Meter::SevenEight.to_string(), "7/8");
    }

    #[test]
    fn straight_steps_are_plain_sixteenths() {
        let p = Pattern::empty();
        for step in 0..MAX_STEPS {
            assert_eq!(p.step_tick(step), step as Ticks * STEP_TICKS);
        }
    }

    #[test]
    fn swing_moves_only_the_second_step_of_each_pair() {
        let p = Pattern::empty().with_swing(60);
        let eighth = 2 * STEP_TICKS;
        assert_eq!(p.step_tick(0), 0);
        assert_eq!(p.step_tick(1), eighth * 60 / 100);
        assert_eq!(p.step_tick(2), eighth);
        assert_eq!(p.step_tick(3), eighth + eighth * 60 / 100);
        // The most swing still leaves room for the note before the next step.
        let most = Pattern::empty().with_swing(99);
        assert_eq!(most.swing, 75);
        assert!(most.step_tick(1) + NOTE_TICKS <= most.step_tick(2));
    }

    #[test]
    fn a_step_lasts_until_the_next_one_starts() {
        let p = Pattern::empty().with_swing(66);
        for step in 0..MAX_STEPS {
            assert_eq!(p.step_of(p.step_tick(step)), step);
            if step > 0 {
                assert_eq!(p.step_of(p.step_tick(step) - 1), step - 1);
            }
        }
        assert_eq!(p.step_of(4 * PPQ - 1), 15);
        assert_eq!(p.with_meter(Meter::SevenEight).step_of(4 * PPQ), 13);
    }

    #[test]
    fn the_timeline_has_one_note_per_hit_with_ids_that_stay_put() {
        let p = Pattern::demo();
        let t = p.timeline(3);
        assert_eq!(t.lanes.len(), 1);
        let region = &t.lanes[0].regions[0];
        assert_eq!(
            (region.start, region.length, region.version),
            (0, 4 * PPQ, 3)
        );
        let Source::Notes { notes, len, .. } = &region.source else {
            panic!("a notes region");
        };
        assert_eq!(*len, 4 * PPQ);
        assert_eq!(notes.len(), p.hits().len());
        assert!(notes.iter().all(|n| n.start < *len && n.length > 0));
        // The kick on step 0 keeps its id when another step changes.
        let edited = p.with_step(4, 6, Step::On).timeline(4);
        let Source::Notes { notes: after, .. } = &edited.lanes[0].regions[0].source else {
            panic!("a notes region");
        };
        assert_eq!(notes[0], after[0]);
        assert_eq!(after.len(), notes.len() + 1);
    }

    #[test]
    fn seven_eight_plays_fourteen_steps() {
        let p = Pattern::full().with_meter(Meter::SevenEight);
        assert_eq!(p.hits().len(), 14 * PADS);
        assert!(
            p.hits()
                .iter()
                .all(|h| h.tick < Meter::SevenEight.bar_ticks())
        );
    }

    #[test]
    fn tempo_and_swing_are_kept_in_range() {
        let p = Pattern::empty().with_tempo(5).with_swing(10);
        assert_eq!((p.milli_bpm, p.swing), (TEMPO_RANGE.0, SWING_RANGE.0));
        assert!(p.tempo_map(48_000).is_ok());
    }

    #[test]
    fn the_grid_shows_accents_and_hits() {
        let grid = Pattern::demo().grid();
        assert!(grid.contains("kick    X . . . x"), "{grid}");
        assert!(grid.starts_with("4/4 at 120 bpm, swing 50%"), "{grid}");
    }
}
