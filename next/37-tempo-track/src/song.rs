//! The song: a line of tempos over eight bars, the notes, and what `orrery-time` and `procession` need to play them.
//!
//! A [`Song`] is plain data. A [`Tempo`] is a point of the line: a place in musical time (a tick), a tempo, and how
//! the line goes on from there. It **holds** the tempo up to the next point and jumps there, or it is a **ramp**: the
//! tempo moves evenly to the next point's, an accelerando or a ritardando.
//!
//! Two things are made from a song:
//!
//! - [`Song::tempo_map`], `orrery-time`'s map. It says on which frame a tick falls. Nothing else in this app works
//!   that out.
//! - [`Song::timeline`], `procession`'s timeline, with two lanes. One holds the notes. The other is the **place of
//!   the drum loop**, as a curve: a straight line from 0 beats at the beginning to 32 beats at the end, with a point on
//!   every sixteenth. `procession` plays a curve to the tempo map as it plays notes. So for every frame the engine is
//!   told how many beats of the song have gone by, and it keeps the recording there. See [`crate::engine`].

use orrery_time::{MeterChange, TempoChange, TempoMap};
use procession::{
    Curve, Lane, LaneId, LaneKind, PPQ, ParamId, Point, Region, RegionId, Source, Timeline, Window,
};
pub use procession::{Note, NoteId, Ticks};

/// Ticks in a beat.
pub const BEAT: Ticks = PPQ;
/// Bars in the song. It goes round.
pub const BARS: Ticks = 8;
/// Beats in a bar.
pub const BEATS: Ticks = 4;
/// The song's length in ticks.
pub const LENGTH: Ticks = BARS * BEATS * BEAT;
/// The most points the tempo line holds.
pub const MOST_POINTS: usize = 16;
/// The slowest and the fastest tempo, in beats a minute. The fastest is twice the slowest, and a loop's own tempo is
/// taken to lie between them (see [`crate::loops::beats_of`]). So the loop never has to play at less than half or more
/// than twice its own speed, which is as far as the stretch goes.
pub const TEMPOS: (f32, f32) = (70.0, 140.0);
/// How far apart the points of the loop's place are: a sixteenth.
pub const PLACE_STEP: Ticks = BEAT / 4;
/// The lane of the notes.
pub const NOTES: LaneId = LaneId(0);
/// The lane that says where the drum loop is, in beats since the song's beginning.
pub const PLACE: LaneId = LaneId(1);

/// A point of the tempo line.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Tempo {
    /// The tick it lies on. The first point lies on tick 0.
    pub at: Ticks,
    /// Beats a minute, times 1000.
    pub milli_bpm: u32,
    /// Whether the tempo moves evenly from here to the next point's. Otherwise it holds, and jumps at the next point.
    /// The last point always holds: there is no next one in this round.
    pub ramp: bool,
}

impl Tempo {
    /// A point. The tempo is rounded to a thousandth of a beat a minute.
    pub fn new(at: Ticks, bpm: f32, ramp: bool) -> Tempo {
        // A tempo that is not a number becomes 0, which no song takes.
        let milli_bpm = (f64::from(bpm) * 1000.0).round().clamp(0.0, 1e9) as u32;
        Tempo {
            at,
            milli_bpm,
            ramp,
        }
    }

    /// Beats a minute.
    pub fn bpm(&self) -> f32 {
        self.milli_bpm as f32 / 1000.0
    }
}

/// The tempo line and the notes.
#[derive(Clone, Debug, PartialEq)]
pub struct Song {
    tempos: Vec<Tempo>,
    notes: Vec<Note>,
}

impl Song {
    /// A song with this tempo line and the notes of [`pattern`]. A line that cannot be is refused with a sentence
    /// that says what a line can be.
    pub fn new(tempos: &[Tempo]) -> Result<Song, String> {
        if tempos.is_empty() || tempos.len() > MOST_POINTS {
            return Err(format!("the tempo line has from 1 to {MOST_POINTS} points"));
        }
        if tempos[0].at != 0 {
            return Err("the first point of the tempo line lies at the beginning".into());
        }
        let in_order = tempos.windows(2).all(|pair| pair[0].at < pair[1].at);
        if !in_order || tempos.iter().any(|tempo| tempo.at >= LENGTH) {
            return Err("the points of the tempo line lie in order, inside the eight bars".into());
        }
        let (slowest, fastest) = (
            Tempo::new(0, TEMPOS.0, false),
            Tempo::new(0, TEMPOS.1, false),
        );
        let range = slowest.milli_bpm..=fastest.milli_bpm;
        if tempos.iter().any(|tempo| !range.contains(&tempo.milli_bpm)) {
            return Err(format!(
                "a tempo is from {} to {} beats a minute",
                TEMPOS.0, TEMPOS.1
            ));
        }
        Ok(Song {
            tempos: tempos.to_vec(),
            notes: pattern(),
        })
    }

    /// One tempo from beginning to end.
    pub fn steady(bpm: f32) -> Result<Song, String> {
        Song::new(&[Tempo::new(0, bpm, false)])
    }

    /// The line the blueprint comes with: it gets faster over bars 3 and 4, and slower again over bars 7 and 8.
    pub fn demo() -> Song {
        let bar = BEATS * BEAT;
        let line = [
            Tempo::new(0, 92.0, false),
            Tempo::new(2 * bar, 92.0, true),
            Tempo::new(4 * bar, 126.0, false),
            Tempo::new(6 * bar, 126.0, true),
            Tempo::new(8 * bar - 2 * BEAT, 92.0, false),
        ];
        Song::new(&line).expect("the line it comes with is one that can be")
    }

    /// The same line with other notes. A note begins inside the eight bars.
    pub fn with_notes(mut self, notes: Vec<Note>) -> Song {
        self.notes = notes;
        self.notes.retain(|note| (0..LENGTH).contains(&note.start));
        self
    }

    /// The points of the tempo line, in order.
    pub fn tempos(&self) -> &[Tempo] {
        &self.tempos
    }

    /// The notes.
    pub fn notes(&self) -> &[Note] {
        &self.notes
    }

    /// The tempo line as `orrery-time`'s map, which says on which frame a tick falls.
    pub fn tempo_map(&self, rate: u32) -> Result<TempoMap, String> {
        let last = self.tempos.len() - 1;
        let changes: Vec<TempoChange> = self
            .tempos
            .iter()
            .enumerate()
            .map(|(number, tempo)| {
                let change = TempoChange::new(tempo.at, tempo.milli_bpm);
                if tempo.ramp && number < last {
                    change.ramp()
                } else {
                    change
                }
            })
            .collect();
        TempoMap::new(rate, &changes, &[MeterChange::new(0, BEATS as u16, 4)])
            .map_err(|error| format!("tempo map: {error:?}"))
    }

    /// The song as `procession`'s timeline: the lane of the notes, and the lane of the loop's place.
    pub fn timeline(&self) -> Timeline {
        let notes = Source::Notes {
            notes: self.notes.clone(),
            len: LENGTH,
            window: Window::at(0),
        };
        // One point more than the song has sixteenths, so that the last sixteenth has a line to follow as well.
        let steps = LENGTH / PLACE_STEP;
        let points = (0..=steps)
            .map(|step| {
                let beats = step as f32 * PLACE_STEP as f32 / BEAT as f32;
                Point::new(step * PLACE_STEP, beats, Curve::Linear)
            })
            .collect();
        let place = Source::Automation {
            points,
            len: LENGTH + PLACE_STEP,
            window: Window::at(0),
        };
        let kind = LaneKind::Automation {
            param: ParamId(0),
            default: 0.0,
        };
        Timeline {
            lanes: vec![
                Lane::new(NOTES, LaneKind::Notes).with_region(Region::new(
                    RegionId(0),
                    0,
                    LENGTH,
                    notes,
                )),
                Lane::new(PLACE, kind).with_region(Region::new(RegionId(1), 0, LENGTH, place)),
            ],
            ..Timeline::default()
        }
    }
}

/// The lowest note of each bar: D, D, B flat, B flat, F, F, C and A.
const ROOTS: [u8; BARS as usize] = [38, 38, 34, 34, 41, 41, 36, 33];
/// The eight notes of a bar, in semitones above its lowest.
const FIGURE: [u8; 8] = [0, 0, 12, 0, 7, 0, 12, 10];
/// A note's place and length in ticks: eighth notes, each let go after half of its time.
const EIGHTH: Ticks = BEAT / 2;
const HELD: Ticks = EIGHTH / 2;

/// The notes of the eight bars: a bass line in eighths. The numbers are new and have not been judged by ear yet.
pub fn pattern() -> Vec<Note> {
    let mut notes = Vec::new();
    for (bar, root) in ROOTS.iter().enumerate() {
        for (place, above) in FIGURE.iter().enumerate() {
            let number = (bar * FIGURE.len() + place) as u32;
            let start = Ticks::from(number) * EIGHTH;
            notes.push(Note::new(
                NoteId(number),
                start,
                HELD,
                root + above,
                u16::MAX,
            ));
        }
    }
    notes
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_line_that_cannot_be_is_refused() {
        let point = |at, bpm| Tempo::new(at, bpm, false);
        assert!(Song::new(&[]).is_err());
        assert!(Song::new(&[point(BEAT, 100.0)]).is_err());
        assert!(Song::new(&[point(0, 100.0), point(0, 110.0)]).is_err());
        assert!(Song::new(&[point(0, 100.0), point(2 * BEAT, 90.0), point(BEAT, 80.0)]).is_err());
        assert!(Song::new(&[point(0, 100.0), point(LENGTH, 90.0)]).is_err());
        assert!(Song::new(&[point(0, 69.9)]).is_err());
        assert!(Song::new(&[point(0, 140.1)]).is_err());
        assert!(Song::new(&[point(0, f32::NAN)]).is_err());
        assert!(Song::new(&[point(0, f32::INFINITY)]).is_err());
        let many: Vec<Tempo> = (0..=MOST_POINTS as Ticks)
            .map(|n| point(n * BEAT, 100.0))
            .collect();
        assert!(Song::new(&many).is_err());
        assert!(Song::new(&many[..MOST_POINTS]).is_ok());
        assert!(Song::new(&[point(0, 70.0), point(LENGTH - 1, 140.0)]).is_ok());
    }

    #[test]
    fn a_ramp_moves_the_tempo_and_the_last_point_holds() {
        let line = [Tempo::new(0, 80.0, true), Tempo::new(4 * BEAT, 120.0, true)];
        let map = Song::new(&line).unwrap().tempo_map(48_000).unwrap();
        assert_eq!(map.milli_bpm_at(0), 80_000);
        let middle = map.milli_bpm_at(2 * BEAT);
        // Even over time, so in the middle of the beats it is a little past the middle of the tempos.
        assert!((100_000..104_000).contains(&middle), "{middle}");
        assert_eq!(map.milli_bpm_at(4 * BEAT), 120_000);
        assert_eq!(map.milli_bpm_at(LENGTH - 1), 120_000);
    }

    #[test]
    fn the_place_goes_straight_from_nought_to_thirty_two_beats() {
        let timeline = Song::demo().timeline();
        let Source::Automation { points, .. } = &timeline.lanes[1].regions[0].source else {
            panic!("the second lane is the loop's place");
        };
        assert_eq!(points.len(), 129);
        assert!(
            points
                .iter()
                .all(|point| point.value == point.at as f32 / BEAT as f32)
        );
        assert_eq!(points[128].value, 32.0);
    }

    #[test]
    fn the_notes_are_sixty_four_and_lie_inside_the_song() {
        let notes = pattern();
        assert_eq!(notes.len(), 64);
        assert!(notes.iter().all(|note| note.start + note.length <= LENGTH));
        let kept = Song::demo().with_notes(vec![
            Note::new(NoteId(0), LENGTH, BEAT, 60, 1),
            Note::new(NoteId(1), LENGTH - 1, BEAT, 60, 1),
        ]);
        assert_eq!(kept.notes().len(), 1);
    }
}
