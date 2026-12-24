//! A song of 24 tracks, an hour long, made with plain arithmetic while it is read. Every 32 bars it goes to another key, so
//! that a jump is easy to hear.
//!
//! What a track plays on a frame depends on that frame alone. Only `+ − × ÷` and `floor` are used (no system `sin`), so the
//! samples are meant to be the same numbers on every platform.

use crate::paper::Paper;
use crate::track::MOST_TRACKS;

/// The sample rate of the tracks.
pub const RATE: u32 = 48_000;
/// How long the song is, in minutes.
pub const MINUTES: u64 = 60;
/// An eighth lasts 0.3 seconds: 100 beats a minute.
const EIGHTH: u64 = 14_400;
const BAR: u64 = 8 * EIGHTH;

/// The chords, two bars each: four keys above the song's own.
const CHORDS: [[u8; 4]; 4] = [
    [0, 3, 7, 10],
    [8, 12, 15, 19],
    [3, 7, 10, 14],
    [10, 14, 17, 21],
];
/// How far each part of 32 bars is from the first.
const KEYS: [u8; 6] = [0, 5, 2, 7, 3, 10];
/// The twelve steps of an octave, from A.
const HERTZ: [f64; 12] = [
    27.5, 29.135_24, 30.867_71, 32.703_2, 34.647_83, 36.708_1, 38.890_87, 41.203_44, 43.653_53,
    46.249_3, 48.999_43, 51.913_09,
];

/// What one track does: a note of the chord, again and again.
#[derive(Clone, Copy)]
struct Part {
    name: &'static str,
    octave: u8,
    /// A note begins every so many eighths, `after` eighths late, and lasts for `long`.
    every: u64,
    after: u64,
    long: u64,
    level: f64,
    swells: bool,
}

fn part(track: usize) -> Part {
    let n = (track % 6) as u64;
    let (name, octave, every, after, long, level, swells) = match track / 6 {
        0 => (
            "low",
            1 + n as u8 / 4,
            8,
            [0, 3, 6, 2, 5, 7][n as usize],
            3,
            0.07,
            false,
        ),
        1 => ("plucked", 3, 6, n, 2, 0.045, false),
        2 => ("held", 2 + n as u8 / 3, 16, 0, 16, 0.02, true),
        _ => ("bell", 5, 16, 1 + 2 * n, 8, 0.018, false),
    };
    Part {
        name,
        octave,
        every,
        after,
        long,
        level,
        swells,
    }
}

/// The names of the tracks and their files.
pub fn tracks(minutes: u64) -> Result<Vec<(String, Paper)>, String> {
    let frames = minutes * 60 * u64::from(RATE);
    (0..MOST_TRACKS)
        .map(|track| {
            let part = part(track);
            let name = format!("{:02} {} {}", track + 1, part.name, track % 6 + 1);
            let sound = move |frame| (sample(part, track, frame) * 32_767.0) as i16;
            Ok((name, Paper::new(RATE, frames, Box::new(sound))?))
        })
        .collect()
}

fn sample(part: Part, track: usize, frame: u64) -> f64 {
    let Some(eighth) = (frame / EIGHTH).checked_sub(part.after) else {
        return 0.0;
    };
    let begins = (eighth / part.every * part.every + part.after) * EIGHTH;
    let (into, long) = (frame - begins, part.long * EIGHTH);
    if into >= long {
        return 0.0;
    }
    let bar = begins / BAR;
    let chord = CHORDS[(bar / 2 % 4) as usize];
    let key = chord[track % 4] + KEYS[(bar / 32 % 6) as usize];
    let octave = f64::from(1u32 << (part.octave + key / 12));
    let turns = into as f64 * HERTZ[usize::from(key % 12)] * octave / f64::from(RATE);
    let triangle = 1.0 - 4.0 * (turns - turns.floor() - 0.5).abs();
    let gone = into as f64 / long as f64;
    let shape = match part.swells {
        true => 4.0 * gone * (1.0 - gone),
        false => (1.0 - gone) * (1.0 - gone) * (into as f64 / 96.0).min(1.0),
    };
    triangle * shape * part.level
}
