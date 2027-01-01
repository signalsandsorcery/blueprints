//! The curves: a row of points for each parameter, and what `procession` needs to play them.
//!
//! A [`Song`] is plain data. It holds the tempo, where each parameter rests while it has no curve, and the points.
//! A point has a place in musical time (a tick), a value, and the line that leads from it to the next point:
//!
//! | Line | `procession` calls it | The value on the way |
//! | --- | --- | --- |
//! | a step | [`Curve::Hold`] | stays, and jumps at the next point |
//! | straight | [`Curve::Linear`] | equal steps in equal time |
//! | bent | [`Curve::Exponential`] | equal ratios in equal time: for the cutoff, equal steps in pitch |
//!
//! Before the first point the curve has the first point's value, and after the last one the last point's.
//!
//! **The level is drawn in dB.** A straight line in dB is the fade a musician expects: it sounds even from top to
//! bottom. The gain that the sound is multiplied by is made from the dB value on every frame. A straight line drawn
//! in gain would be heard as a fade that does nothing for a long time and then falls away at the end. That is also why
//! the level has no bent line: a straight line in dB is the bent line of the gain already.

use orrery_time::{MeterChange, TempoChange, TempoMap};
pub use procession::{Curve, Point, Ticks};
use procession::{
    Lane, LaneId, LaneKind, PPQ, ParamId, Ramp, Region, RegionId, Source, Timeline, Window,
};

use crate::sound;

/// The level in dB.
pub const LEVEL: usize = 0;
/// The cutoff of the low-pass filter in Hz.
pub const CUTOFF: usize = 1;
/// The place between left (−1) and right (1).
pub const PAN: usize = 2;
/// How much of the sound is sent into the echo.
pub const ECHO: usize = 3;
/// How many parameters there are.
pub const PARAMETERS: usize = 4;

/// What one parameter is.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Parameter {
    /// The word for the command line and for a page's code.
    pub id: &'static str,
    /// The word a person reads.
    pub name: &'static str,
    /// The unit of its values, or nothing.
    pub unit: &'static str,
    /// The lowest value.
    pub low: f32,
    /// The highest value.
    pub high: f32,
    /// Where it rests while it has no curve.
    pub rest: f32,
    /// Whether its points may have a bent line. A bent line keeps a ratio, so both of its ends must lie above zero.
    pub bends: bool,
}

/// The four parameters. A parameter's number is its place here.
pub const TABLE: [Parameter; PARAMETERS] = [
    Parameter {
        id: "level",
        name: "Level",
        unit: "dB",
        low: -60.0,
        high: 6.0,
        rest: 0.0,
        bends: false,
    },
    Parameter {
        id: "cutoff",
        name: "Cutoff",
        unit: "Hz",
        low: 40.0,
        high: 16_000.0,
        rest: 16_000.0,
        bends: true,
    },
    Parameter {
        id: "pan",
        name: "Pan",
        unit: "",
        low: -1.0,
        high: 1.0,
        rest: 0.0,
        bends: false,
    },
    Parameter {
        id: "echo",
        name: "Echo",
        unit: "",
        low: 0.0,
        high: 1.0,
        rest: 0.0,
        bends: false,
    },
];

/// The number of the parameter with this id.
pub fn parameter(id: &str) -> Option<usize> {
    TABLE.iter().position(|row| row.id.eq_ignore_ascii_case(id))
}

/// Ticks in a beat.
pub const BEAT: Ticks = PPQ;
/// Bars in the loop.
pub const BARS: Ticks = 4;
/// Beats in a bar.
pub const BEATS: Ticks = 4;
/// The loop's length in ticks.
pub const LENGTH: Ticks = BARS * BEATS * PPQ;
/// The most points one curve holds.
pub const MOST_POINTS: usize = 128;
/// The most tempos a song holds.
pub const MOST_TEMPOS: usize = 8;
/// The slowest and the fastest tempo, in beats a minute.
pub const TEMPOS: (f32, f32) = (40.0, 240.0);

/// A tempo and the tick it begins on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Tempo {
    /// The tick it begins on. The first tempo begins on tick 0.
    pub at: Ticks,
    /// Beats a minute, times 1000.
    pub milli_bpm: u32,
}

/// The tempo, the resting values and the curves.
#[derive(Clone, Debug, PartialEq)]
pub struct Song {
    tempos: Vec<Tempo>,
    rest: [f32; PARAMETERS],
    curves: [Vec<Point>; PARAMETERS],
}

fn row(parameter: usize) -> Result<&'static Parameter, String> {
    TABLE
        .get(parameter)
        .ok_or_else(|| format!("there is no parameter {parameter}"))
}

/// A value that a parameter can have, or the sentence that says what it can have.
fn within(row: &Parameter, value: f32) -> Result<f32, String> {
    if (row.low..=row.high).contains(&value) {
        return Ok(value);
    }
    let unit = if row.unit.is_empty() {
        String::new()
    } else {
        format!(" {}", row.unit)
    };
    Err(format!(
        "the {} goes from {} to {}{unit}",
        row.id, row.low, row.high
    ))
}

fn milli(bpm: f32) -> Result<u32, String> {
    if bpm >= TEMPOS.0 && bpm <= TEMPOS.1 {
        Ok((f64::from(bpm) * 1000.0).round() as u32)
    } else {
        Err(format!(
            "a tempo is from {} to {} beats a minute",
            TEMPOS.0, TEMPOS.1
        ))
    }
}

impl Song {
    /// 120 beats a minute, and no curve: every parameter rests.
    pub fn flat() -> Song {
        Song {
            tempos: vec![Tempo {
                at: 0,
                milli_bpm: 120_000,
            }],
            rest: TABLE.map(|row| row.rest),
            curves: Default::default(),
        }
    }

    /// The curves this blueprint comes with. The numbers are new and have not been judged by ear yet.
    ///
    /// - The cutoff opens with a bent line until the last beat, and falls back where the loop begins again.
    /// - The level comes up over the first bar and stays.
    /// - The pan goes from left to right and back, and is where it began by the last eighth.
    /// - The echo is a step: nothing for three bars, then half of the sound.
    pub fn demo() -> Song {
        let bar = BEATS * PPQ;
        let mut song = Song::flat();
        let points = [
            (CUTOFF, 0, 220.0, Curve::Exponential),
            (CUTOFF, LENGTH - PPQ, 7_000.0, Curve::Hold),
            (LEVEL, 0, -18.0, Curve::Linear),
            (LEVEL, bar, 0.0, Curve::Hold),
            (PAN, 0, -0.7, Curve::Linear),
            (PAN, 2 * bar, 0.7, Curve::Linear),
            (PAN, LENGTH - PPQ / 2, -0.7, Curve::Hold),
            (ECHO, 0, 0.0, Curve::Hold),
            (ECHO, 3 * bar, 0.5, Curve::Hold),
        ];
        for (parameter, at, value, curve) in points {
            song.set_point(parameter, at, value, curve)
                .expect("the demo's points are sound");
        }
        song
    }

    /// The tempos, in order. There is always one, and the first begins on tick 0.
    pub fn tempos(&self) -> &[Tempo] {
        &self.tempos
    }

    /// One tempo for the whole loop, in beats a minute.
    pub fn set_tempo(&mut self, bpm: f32) -> Result<(), String> {
        let milli_bpm = milli(bpm)?;
        self.tempos.clear();
        self.tempos.push(Tempo { at: 0, milli_bpm });
        Ok(())
    }

    /// Another tempo from tick `at` on, in place of the one that begins there if there is one.
    pub fn add_tempo(&mut self, at: Ticks, bpm: f32) -> Result<(), String> {
        let milli_bpm = milli(bpm)?;
        if !(0..LENGTH).contains(&at) {
            return Err("a tempo begins inside the loop".into());
        }
        let place = self.tempos.partition_point(|tempo| tempo.at < at);
        if self.tempos.get(place).is_some_and(|tempo| tempo.at == at) {
            self.tempos[place].milli_bpm = milli_bpm;
        } else if self.tempos.len() < MOST_TEMPOS {
            self.tempos.insert(place, Tempo { at, milli_bpm });
        } else {
            return Err(format!("a song holds {MOST_TEMPOS} tempos"));
        }
        Ok(())
    }

    /// Where a parameter rests while it has no curve.
    pub fn rest(&self, parameter: usize) -> f32 {
        self.rest[parameter]
    }

    /// Set where a parameter rests: a value in the parameter's range.
    pub fn set_rest(&mut self, parameter: usize, value: f32) -> Result<(), String> {
        self.rest[parameter] = within(row(parameter)?, value)?;
        Ok(())
    }

    /// A parameter's points, in order.
    pub fn points(&self, parameter: usize) -> &[Point] {
        &self.curves[parameter]
    }

    /// Put a point on a curve, in place of the one on the same tick if there is one. Returns the point's number.
    ///
    /// `curve` is the line from this point to the next one. A point on the loop's end is where a line ends: its own
    /// value is never heard, because the loop begins again there.
    pub fn set_point(
        &mut self,
        parameter: usize,
        at: Ticks,
        value: f32,
        curve: Curve,
    ) -> Result<usize, String> {
        let row = row(parameter)?;
        if !(0..=LENGTH).contains(&at) {
            return Err("a point lies inside the loop".into());
        }
        let value = within(row, value)?;
        if curve == Curve::Exponential && !row.bends {
            return Err(format!("the {} has straight lines and steps", row.id));
        }
        let point = Point::new(at, value, curve);
        let points = &mut self.curves[parameter];
        let place = points.partition_point(|other| other.at < at);
        if points.get(place).is_some_and(|other| other.at == at) {
            points[place] = point;
        } else if points.len() < MOST_POINTS {
            points.insert(place, point);
        } else {
            return Err(format!("a curve holds {MOST_POINTS} points"));
        }
        Ok(place)
    }

    /// Take a point out. Returns it.
    pub fn remove_point(&mut self, parameter: usize, number: usize) -> Result<Point, String> {
        row(parameter)?;
        if number < self.curves[parameter].len() {
            Ok(self.curves[parameter].remove(number))
        } else {
            Err("there is no such point".into())
        }
    }

    /// Move a point to another tick and value. Its line stays. Returns its number, which is another one if it has
    /// passed a neighbour. A point that is moved onto another one takes its place.
    pub fn move_point(
        &mut self,
        parameter: usize,
        number: usize,
        at: Ticks,
        value: f32,
    ) -> Result<usize, String> {
        let before = self.clone();
        let point = self.remove_point(parameter, number)?;
        let moved = self.set_point(parameter, at, value, point.curve);
        if moved.is_err() {
            *self = before;
        }
        moved
    }

    /// The curve's value on a tick, for drawing it. With no points it is where the parameter rests.
    ///
    /// The arithmetic is `procession`'s own, the one that the audio side uses frame by frame.
    pub fn value_at(&self, parameter: usize, tick: Ticks) -> f32 {
        let points = &self.curves[parameter];
        let after = points.partition_point(|point| point.at <= tick);
        let Some(from) = after.checked_sub(1).map(|before| points[before]) else {
            return points
                .first()
                .map_or(self.rest[parameter], |first| first.value);
        };
        let ramp = match (from.curve, points.get(after)) {
            (Curve::Linear, Some(next)) => Ramp::Linear {
                until: next.at as u64,
                to: next.value,
            },
            (Curve::Exponential, Some(next)) => Ramp::Exponential {
                until: next.at as u64,
                to: next.value,
            },
            _ => Ramp::Step,
        };
        ramp.value_at(from.at as u64, from.value, tick as u64)
    }

    /// The tempos as `orrery-time`'s map, which says on which frame a tick falls.
    pub fn tempo_map(&self, rate: u32) -> Result<TempoMap, String> {
        let tempos: Vec<TempoChange> = self
            .tempos
            .iter()
            .map(|tempo| TempoChange::new(tempo.at, tempo.milli_bpm))
            .collect();
        TempoMap::new(rate, &tempos, &[MeterChange::new(0, BEATS as u16, 4)])
            .map_err(|error| format!("tempo map: {error:?}"))
    }

    /// The song as `procession`'s timeline: a lane with the notes, and a lane for each parameter.
    ///
    /// A parameter's lane holds one region as long as the loop, with the points in it. A lane without a region stays
    /// at its `default`, which is where the parameter rests. `versions` holds a number for each curve that is another
    /// one whenever the curve has changed: a region with a new version begins again, and so the new curve is heard
    /// from the frame of the change.
    pub fn timeline(&self, versions: &[u32; PARAMETERS]) -> Timeline {
        let notes = Source::Notes {
            notes: sound::pattern(),
            len: LENGTH,
            window: Window::at(0),
        };
        let played = Region::new(RegionId(0), 0, LENGTH, notes);
        let mut lanes = vec![Lane::new(LaneId(0), LaneKind::Notes).with_region(played)];
        for (parameter, points) in self.curves.iter().enumerate() {
            let number = parameter as u32;
            let kind = LaneKind::Automation {
                param: ParamId(number),
                default: self.rest[parameter],
            };
            let mut lane = Lane::new(LaneId(1 + number), kind);
            if !points.is_empty() {
                let curve = Source::Automation {
                    points: points.clone(),
                    len: LENGTH,
                    window: Window::at(0),
                };
                let mut region = Region::new(RegionId(1 + number), 0, LENGTH, curve);
                region.version = versions[parameter];
                lane = lane.with_region(region);
            }
            lanes.push(lane);
        }
        Timeline {
            lanes,
            ..Timeline::default()
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn points_stay_in_order_and_in_range() {
        let mut song = Song::flat();
        assert_eq!(song.set_point(CUTOFF, PPQ, 500.0, Curve::Linear), Ok(0));
        assert_eq!(song.set_point(CUTOFF, 0, 40.0, Curve::Exponential), Ok(0));
        assert_eq!(song.set_point(CUTOFF, PPQ, 16_000.0, Curve::Hold), Ok(1));
        let values: Vec<f32> = song
            .points(CUTOFF)
            .iter()
            .map(|point| point.value)
            .collect();
        assert_eq!(values, [40.0, 16_000.0]);
        assert_eq!(song.move_point(CUTOFF, 0, 2 * PPQ, 800.0), Ok(1));
        assert_eq!(song.points(CUTOFF)[1].curve, Curve::Exponential);
        assert_eq!(song.remove_point(CUTOFF, 0).map(|point| point.at), Ok(PPQ));
        assert_eq!(song.points(CUTOFF).len(), 1);
    }

    #[test]
    fn what_cannot_be_is_refused_and_changes_nothing() {
        let mut song = Song::demo();
        let before = song.clone();
        assert!(song.set_point(LEVEL, 0, -6.0, Curve::Exponential).is_err());
        assert!(song.set_point(PAN, LENGTH + 1, 0.0, Curve::Hold).is_err());
        assert!(song.set_point(PAN, -1, 0.0, Curve::Hold).is_err());
        assert!(song.set_point(ECHO, 0, f32::NAN, Curve::Hold).is_err());
        assert_eq!(
            song.set_point(CUTOFF, 0, 16_000.5, Curve::Hold),
            Err("the cutoff goes from 40 to 16000 Hz".into())
        );
        assert_eq!(
            song.set_point(PAN, 0, -1.5, Curve::Hold),
            Err("the pan goes from -1 to 1".into())
        );
        assert!(song.set_point(PARAMETERS, 0, 0.0, Curve::Hold).is_err());
        assert!(song.remove_point(PAN, 3).is_err());
        assert!(song.move_point(PAN, 0, LENGTH + 1, 0.0).is_err());
        assert!(song.move_point(PAN, 9, 0, 0.0).is_err());
        assert!(song.set_rest(LEVEL, f32::NAN).is_err());
        assert_eq!(
            song.set_rest(LEVEL, 6.5),
            Err("the level goes from -60 to 6 dB".into())
        );
        assert!(song.set_tempo(300.0).is_err());
        assert!(song.set_tempo(f32::NAN).is_err());
        assert!(song.add_tempo(LENGTH, 100.0).is_err());
        assert_eq!(song, before);
        let mut full = Song::flat();
        for at in 0..MOST_POINTS as Ticks {
            full.set_point(PAN, at, 0.0, Curve::Hold).unwrap();
        }
        assert!(full.set_point(PAN, LENGTH, 0.0, Curve::Hold).is_err());
        assert!(full.set_point(PAN, 5, 0.5, Curve::Hold).is_ok());
    }

    #[test]
    fn the_curve_between_points() {
        let mut song = Song::flat();
        assert_eq!(song.value_at(CUTOFF, PPQ), 16_000.0);
        song.set_point(CUTOFF, PPQ, 100.0, Curve::Exponential)
            .unwrap();
        song.set_point(CUTOFF, 3 * PPQ, 1_600.0, Curve::Linear)
            .unwrap();
        song.set_point(CUTOFF, 5 * PPQ, 600.0, Curve::Hold).unwrap();
        song.set_point(CUTOFF, 6 * PPQ, 900.0, Curve::Hold).unwrap();
        let values = [0, 1, 2, 3, 4, 5, 6, 7].map(|beat| song.value_at(CUTOFF, beat * PPQ));
        // Half the way of a bent line from 100 to 1600 is 400: two octaves up, then two more.
        assert_eq!(
            values,
            [100.0, 100.0, 400.0, 1_600.0, 1_100.0, 600.0, 900.0, 900.0]
        );
        assert_eq!(song.value_at(CUTOFF, 6 * PPQ - 1), 600.0);
    }

    #[test]
    fn tempos_stay_in_order() {
        let mut song = Song::flat();
        song.add_tempo(8 * PPQ, 90.0).unwrap();
        song.add_tempo(4 * PPQ, 97.3).unwrap();
        song.add_tempo(8 * PPQ, 60.0).unwrap();
        let tempos: Vec<(Ticks, u32)> = song.tempos().iter().map(|t| (t.at, t.milli_bpm)).collect();
        assert_eq!(tempos, [(0, 120_000), (4 * PPQ, 97_300), (8 * PPQ, 60_000)]);
        assert!(song.tempo_map(48_000).is_ok());
        song.set_tempo(140.0).unwrap();
        assert_eq!(song.tempos().len(), 1);
        // A song has room for so many tempos and no more.
        for beat in 1..MOST_TEMPOS as Ticks {
            song.add_tempo(beat * PPQ, 100.0).unwrap();
        }
        let full = song.add_tempo(15 * PPQ, 100.0).unwrap_err();
        assert_eq!(full, format!("a song holds {MOST_TEMPOS} tempos"));
        assert_eq!(song.tempos().len(), MOST_TEMPOS);
    }
}
