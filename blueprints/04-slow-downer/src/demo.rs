//! A solo to practise, made with plain arithmetic: eight bars, and a run in the fifth that is too fast to follow.
//!
//! Only `+ − × ÷` and `floor` are used (no system `sin`), so the samples are meant to be the same numbers on every
//! platform.

use scriptorium_codec::{SampleFormat, encode_wav};

use crate::engine::ratio;
use crate::song::Song;

/// The song's sample rate.
pub const RATE: u32 = 48_000;
/// Its tempo.
const BEATS_A_MINUTE: f64 = 116.0;
const BARS: usize = 8;
/// The run: from the first beat of the fifth bar up to the first of the sixth.
const RUN: (f64, f64) = (16.0, 20.0);

/// Em, C, G, D, twice: the bass note and three keys above.
const CHORDS: [[u8; 4]; 4] = [
    [28, 55, 59, 64],
    [36, 55, 60, 64],
    [31, 55, 59, 62],
    [38, 54, 57, 62],
];

/// The solo: at which beat, for how many, which key.
const SOLO: [(f64, f64, u8); 26] = [
    (0.0, 1.5, 76),
    (1.5, 0.5, 79),
    (2.0, 1.75, 78),
    (4.0, 1.0, 76),
    (5.0, 0.5, 74),
    (5.5, 2.25, 72),
    (8.0, 1.0, 74),
    (9.0, 0.5, 71),
    (9.5, 1.0, 74),
    (10.5, 1.25, 79),
    (12.0, 1.5, 78),
    (13.5, 0.5, 76),
    (14.0, 1.75, 74),
    // The bar with the run is in `run`.
    (20.0, 1.5, 84),
    (21.5, 0.5, 83),
    (22.0, 1.0, 79),
    (23.0, 0.75, 76),
    (24.0, 1.0, 79),
    (25.0, 0.5, 74),
    (25.5, 0.5, 71),
    (26.0, 1.75, 74),
    (28.0, 0.5, 78),
    (28.5, 0.5, 74),
    (29.0, 0.5, 69),
    (29.5, 0.5, 74),
    (30.0, 2.0, 76),
];

/// Sixteenths in groups of six, which is what makes it hard.
const RUN_KEYS: [u8; 24] = [
    76, 79, 83, 86, 83, 79, 78, 81, 84, 88, 84, 81, 79, 83, 86, 91, 86, 83, 81, 84, 88, 93, 88, 86,
];

/// The song.
pub fn song() -> Song {
    let samples = samples();
    let mut song = Song::with_room(RATE, 2, samples[0].len());
    song.push([&samples[0], &samples[1]]);
    song
}

/// The same as a WAV file.
pub fn file() -> Vec<u8> {
    // It fails only on a wrong number of channels or an impossible rate.
    encode_wav(&samples(), RATE, SampleFormat::I24).unwrap_or_default()
}

/// The frames of the run, a part worth practising.
pub fn run() -> (usize, usize) {
    (frame(RUN.0), frame(RUN.1))
}

fn frame(beat: f64) -> usize {
    (beat * 60.0 / BEATS_A_MINUTE * f64::from(RATE)) as usize
}

fn samples() -> [Vec<f32>; 2] {
    let mut tape = Tape::new(frame(4.0 * BARS as f64 + 2.0));
    for bar in 0..BARS {
        let chord = CHORDS[bar % 4];
        let start = 4.0 * bar as f64;
        for (at, up) in [(0.0, 0), (1.5, 0), (2.0, 7), (3.5, 12)] {
            let hz = hz(chord[0] + up);
            tape.add(start + at, 0.9, 0.5, 0.0, |time| {
                (sine(hz * time) + 0.6 * sine(2.0 * hz * time) + 0.25 * sine(3.0 * hz * time))
                    * fall(4.0 * time)
            });
        }
        for (n, key) in chord[1..].iter().enumerate() {
            let hz = hz(*key);
            // The three keys stand next to each other from left to right.
            let side = 0.5 * (n as f64 - 1.0);
            for at in [0.0, 1.0, 2.0, 3.0] {
                tape.add(start + at, 0.2, 0.9, side, |time| {
                    (sine(hz * time) + 0.4 * sine(2.0 * hz * time)) * fall(4.0 * time)
                });
            }
        }
        // A click on two and four keeps the time.
        for at in [1.0, 3.0] {
            tape.add(start + at, 0.35, 0.06, 0.3, |time| {
                sine(1_900.0 * time) * fall(90.0 * time)
            });
        }
    }
    for (at, beats, key) in SOLO {
        solo(&mut tape, at, beats, key);
    }
    let each = (RUN.1 - RUN.0) / RUN_KEYS.len() as f64;
    for (n, key) in RUN_KEYS.iter().enumerate() {
        solo(&mut tape, RUN.0 + n as f64 * each, 0.92 * each, *key);
    }
    tape.finish()
}

fn solo(tape: &mut Tape, at: f64, beats: f64, key: u8) {
    let (hz, long) = (hz(key), beats * 60.0 / BEATS_A_MINUTE);
    tape.add(at, 0.8, long, -0.1, |time| {
        let loud = (time / 0.008).min((long - time) / 0.02).clamp(0.0, 1.0);
        // The vibrato begins late, so the run has none.
        let late = ((time - 0.25) / 0.3).clamp(0.0, 1.0);
        let turns = hz * time + 0.0013 * hz * late * sine(5.6 * time);
        let bright = 0.4 + 0.6 * fall(9.0 * time);
        loud * (0.6 + 0.4 * fall(5.0 * time))
            * (sine(turns) + bright * (0.45 * sine(2.0 * turns) + 0.25 * sine(3.0 * turns)))
    });
}

/// A recording being made.
struct Tape([Vec<f64>; 2]);

impl Tape {
    fn new(frames: usize) -> Tape {
        Tape([vec![0.0; frames], vec![0.0; frames]])
    }

    /// Add a sound at a beat. `side` is −1 for left to 1 for right. `sound` says how it is at a time after its start.
    fn add(&mut self, beat: f64, level: f64, seconds: f64, side: f64, sound: impl Fn(f64) -> f64) {
        let from = frame(beat);
        let count = (seconds * f64::from(RATE)) as usize;
        for n in 0..count {
            // It never begins or ends with a jump.
            let edge = (n as f64 / 24.0)
                .min((count - 1 - n) as f64 / 240.0)
                .min(1.0);
            let x = level * edge * sound(n as f64 / f64::from(RATE));
            let [left, right] = &mut self.0;
            if let (Some(l), Some(r)) = (left.get_mut(from + n), right.get_mut(from + n)) {
                *l += x * (1.0 - side.max(0.0));
                *r += x * (1.0 + side.min(0.0));
            }
        }
    }

    fn finish(self) -> [Vec<f32>; 2] {
        let largest = |most: f64, x: &f64| most.max(x.abs());
        let most = self.0.iter().flatten().fold(1e-9, largest);
        self.0
            .map(|side| side.iter().map(|x| (0.8 * x / most) as f32).collect())
    }
}

/// How a sound dies away: 1 at 0, and close to e⁻ˣ. From plain arithmetic, and never negative.
fn fall(x: f64) -> f64 {
    let y = 1.0 + x / 32.0;
    let square = |x: f64| x * x;
    1.0 / square(square(square(square(square(y)))))
}

/// A sine from plain arithmetic: `turns` counts whole turns. Within 0.1 % of the true sine.
fn sine(turns: f64) -> f64 {
    let turn = turns - turns.floor();
    let x = 2.0 * turn - 1.0;
    let y = 4.0 * x * (1.0 - x.abs());
    -(0.225 * (y * y.abs() - y) + y)
}

/// A key's frequency, numbered as in MIDI: key 69 is 440 Hz.
fn hz(key: u8) -> f64 {
    440.0 * ratio(i32::from(key) - 69)
}
