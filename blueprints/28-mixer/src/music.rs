//! The eight tracks: four bars in A minor, made with plain arithmetic.
//!
//! Only `+ − × ÷` and `floor` are used (no system `sin`), so the samples are meant to be the same numbers on every
//! platform. What rings on past the end is added to the beginning, so each track goes round without a seam.

use crate::settings::TRACKS;

/// The tempo.
pub const BEATS_A_MINUTE: u32 = 96;
/// Quarter notes in the loop: four bars.
pub const BEATS: usize = 16;
/// The tracks' names.
pub const NAMES: [&str; TRACKS] = [
    "Kick", "Snare", "Hats", "Bass", "Keys", "Strings", "Pluck", "Lead",
];
/// The largest sample of each track.
const PEAK: f64 = 0.7;

/// Am, F, C, G: the bass note and three keys above.
const CHORDS: [[u8; 4]; 4] = [
    [33, 57, 60, 64],
    [29, 57, 60, 65],
    [36, 55, 60, 64],
    [31, 55, 59, 62],
];

/// Frames in the whole loop at a sample rate.
pub fn frames(rate: u32) -> usize {
    rate as usize * 60 * BEATS / BEATS_A_MINUTE as usize
}

/// One track, by its place in [`NAMES`]. It takes some hundredths of a second.
pub fn track(number: usize, rate: u32) -> Vec<f32> {
    let mut tape = Tape::new(rate);
    match number {
        0 => kick(&mut tape),
        1 => snare(&mut tape),
        2 => hats(&mut tape),
        3 => bass(&mut tape),
        4 => keys(&mut tape),
        5 => strings(&mut tape),
        6 => pluck(&mut tape),
        _ => lead(&mut tape),
    }
    tape.finish()
}

fn kick(tape: &mut Tape) {
    for bar in 0..4 {
        for at in [0.0, 1.75, 2.0, 3.5] {
            let level = if at == 1.75 || at == 3.5 { 0.55 } else { 1.0 };
            tape.add(4.0 * f64::from(bar) + at, level, 0.32, |time| {
                // The pitch falls from 190 to 48 hertz: this is how far it has turned.
                let turns = 48.0 * time + 142.0 / 38.0 * (1.0 - fall(38.0 * time));
                sine(turns) * fall(9.0 * time)
            });
        }
    }
}

fn snare(tape: &mut Tape) {
    let mut noise = Noise(7);
    for beat in 0..BEATS {
        if beat % 2 == 1 {
            let level = if beat % 4 == 1 { 0.92 } else { 1.0 };
            tape.add(beat as f64, level, 0.22, |time| {
                let drum = sine(188.0 * time + 2.0 * (1.0 - fall(60.0 * time))) * fall(26.0 * time);
                0.6 * drum + 0.55 * noise.next() * fall(21.0 * time)
            });
        }
    }
}

fn hats(tape: &mut Tape) {
    let mut noise = Noise(19);
    for eighth in 0..2 * BEATS {
        let open = eighth % 8 == 7;
        let (level, falls) = match (open, eighth % 2) {
            (true, _) => (0.8, 11.0),
            (_, 0) => (0.6, 60.0),
            _ => (1.0, 48.0),
        };
        let (mut one, mut two) = (0.0, 0.0);
        tape.add(
            eighth as f64 / 2.0,
            level,
            if open { 0.3 } else { 0.1 },
            |time| {
                // The difference of neighbours, twice: only what is very high is left.
                let x = noise.next();
                let y = x - one;
                let z = y - two;
                (one, two) = (x, y);
                0.3 * z * fall(falls * time)
            },
        );
    }
}

fn bass(tape: &mut Tape) {
    // When, how long, how many keys up.
    const LINE: [(f64, f64, u8); 5] = [
        (0.0, 1.4, 0),
        (1.5, 0.4, 0),
        (2.0, 0.9, 7),
        (3.0, 0.45, 12),
        (3.5, 0.45, 7),
    ];
    for (bar, chord) in CHORDS.iter().enumerate() {
        for (at, long, up) in LINE {
            let hz = hz(chord[0] + up);
            tape.add(4.0 * bar as f64 + at, 1.0, long * 0.625, |time| {
                let bright = 0.25 + 0.75 * fall(7.0 * time);
                (sine(hz * time)
                    + bright * (0.5 * sine(2.0 * hz * time) + 0.28 * sine(3.0 * hz * time)))
                    * fall(1.2 * time)
            });
        }
    }
}

fn keys(tape: &mut Tape) {
    for (bar, chord) in CHORDS.iter().enumerate() {
        for (at, level) in [(0.0, 1.0), (1.5, 0.7), (2.5, 0.8)] {
            for (n, key) in chord[1..].iter().enumerate() {
                let hz = hz(*key);
                // The hand does not strike all keys in the same moment.
                let at = 4.0 * bar as f64 + at + 0.008 * n as f64;
                tape.add(at, level, 1.5, |time| {
                    (sine(hz * time) + 0.4 * sine(2.0 * hz * time)) * fall(2.6 * time)
                        + 0.18 * sine(7.0 * hz * time) * fall(24.0 * time)
                });
            }
        }
    }
}

fn strings(tape: &mut Tape) {
    for (bar, chord) in CHORDS.iter().enumerate() {
        for key in &chord[1..] {
            for tune in [0.9965, 1.0, 1.0035] {
                let hz = hz(key + 12) * tune;
                tape.add(4.0 * bar as f64, 1.0, 3.0, |time| {
                    // It swells, and has gone when the next chord is there.
                    let loud = (time / 0.7).min(1.0) * ((3.0 - time) / 0.8).min(1.0);
                    let tone =
                        (1..=5).map(|n| sine(f64::from(n) * (hz * time + 0.21)) / f64::from(n * n));
                    loud * tone.sum::<f64>()
                });
            }
        }
    }
}

fn pluck(tape: &mut Tape) {
    for (bar, chord) in CHORDS.iter().enumerate() {
        for n in 0..8 {
            // Up and down through the chord, two octaves up. It rests on the first eighth.
            let step = [0, 1, 2, 3, 2, 1, 3, 2][n];
            if n == 0 {
                continue;
            }
            let key = if step == 3 {
                chord[1] + 36
            } else {
                chord[1 + step] + 24
            };
            let hz = hz(key);
            tape.add(4.0 * bar as f64 + n as f64 / 2.0, 1.0, 0.7, |time| {
                sine(hz * time) * fall(9.0 * time)
                    + 0.3 * sine(3.01 * hz * time) * fall(22.0 * time)
            });
        }
    }
}

fn lead(tape: &mut Tape) {
    // When, how long (in beats), which key.
    const TUNE: [(f64, f64, u8); 11] = [
        (0.0, 1.5, 76),
        (1.5, 0.5, 74),
        (2.0, 1.75, 72),
        (4.5, 0.5, 72),
        (5.0, 1.0, 74),
        (6.0, 1.75, 69),
        (8.0, 1.5, 67),
        (9.5, 0.5, 72),
        (10.0, 1.75, 76),
        (12.5, 1.0, 74),
        (13.5, 1.75, 71),
    ];
    for (at, long, key) in TUNE {
        let (hz, long) = (hz(key), long * 0.625);
        tape.add(at, 1.0, long, |time| {
            let loud = (time / 0.04).min((long - time) / 0.07).clamp(0.0, 1.0);
            // The vibrato begins late.
            let late = ((time - 0.25) / 0.3).clamp(0.0, 1.0);
            let turns = hz * time + 0.0012 * hz * late * sine(5.3 * time);
            loud * (sine(turns) + 0.3 * sine(2.0 * turns) + 0.12 * sine(3.0 * turns))
        });
    }
}

/// A loop that sounds are added to.
struct Tape {
    rate: f64,
    samples: Vec<f64>,
}

impl Tape {
    fn new(rate: u32) -> Tape {
        Tape {
            rate: f64::from(rate),
            samples: vec![0.0; frames(rate)],
        }
    }

    /// Add a sound that lasts `seconds`, at a beat. `sound` says how it is at a time after its start.
    fn add(&mut self, beat: f64, level: f64, seconds: f64, mut sound: impl FnMut(f64) -> f64) {
        let from = (beat * 60.0 / f64::from(BEATS_A_MINUTE) * self.rate) as usize;
        let count = (seconds * self.rate) as usize;
        let whole = self.samples.len();
        for n in 0..count {
            // It never begins or ends with a jump.
            let edge = (n as f64 / 24.0)
                .min((count - 1 - n) as f64 / 240.0)
                .min(1.0);
            self.samples[(from + n) % whole] += level * edge * sound(n as f64 / self.rate);
        }
    }

    fn finish(self) -> Vec<f32> {
        let most = self
            .samples
            .iter()
            .fold(1e-9f64, |most, x| most.max(x.abs()));
        self.samples
            .iter()
            .map(|x| (x * PEAK / most) as f32)
            .collect()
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
    const HALF_STEP: f64 = 1.059_463_094_359_295_3;
    let up = (69..key).fold(440.0, |hz, _| hz * HALF_STEP);
    (key..69).fold(up, |hz, _| hz / HALF_STEP)
}

/// Noise that is the same every time.
struct Noise(u32);

impl Noise {
    /// The next number from −1 to 1.
    fn next(&mut self) -> f64 {
        self.0 = self.0.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        f64::from(self.0 >> 16) / 32_768.0 - 1.0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_track_is_as_long_as_the_loop_and_goes_round_without_a_jump() {
        assert_eq!((frames(48_000), frames(44_100)), (480_000, 441_000));
        for (number, name) in NAMES.into_iter().enumerate() {
            let track = track(number, 48_000);
            assert_eq!(track.len(), 480_000);
            let peak = track.iter().fold(0.0f32, |most, x| most.max(x.abs()));
            assert!((peak - 0.7).abs() < 1e-6, "{name}: {peak}");
            let seam = (track[0] - track[479_999]).abs();
            assert!(seam < 0.03, "{name}: {seam}");
        }
    }
}
