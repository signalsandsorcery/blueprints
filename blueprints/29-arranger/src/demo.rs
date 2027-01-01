//! Seven sounds from plain arithmetic, and a short song made of them.
//!
//! Only `+ − × ÷` and `floor` are used (no system `sin`), so the samples are meant to be the same numbers on every
//! platform.

use std::sync::Arc;

use crate::arrangement::Arrangement;
use crate::document::{Document, Hold};
use crate::sound::Sound;

/// The sample rate of the sounds.
pub const RATE: u32 = 48_000;
/// The tempo they are made for. A beat is exactly 24 000 frames.
pub const BEATS_A_MINUTE: u32 = 120;
/// The frames of a bar of four beats.
pub const BAR: usize = 96_000;

/// The names, in the order of [`sounds`].
pub const NAMES: [&str; 7] = [
    "Beat", "Fill", "Bass", "Chords", "Strings", "Melody", "Riser",
];
/// How many bars each lasts.
const BARS: [usize; 7] = [2, 1, 4, 4, 4, 4, 2];
/// The largest sample of each. Together they stay below full level.
const PEAKS: [f64; 7] = [0.42, 0.42, 0.26, 0.16, 0.14, 0.2, 0.16];

/// Am, F, C, G: the bass note and three keys above.
const CHORDS: [[u8; 4]; 4] = [
    [33, 57, 60, 64],
    [29, 57, 60, 65],
    [36, 55, 60, 64],
    [31, 55, 59, 62],
];

/// The sounds, with the numbers from 1.
pub fn sounds() -> Vec<Arc<Sound>> {
    (0..NAMES.len())
        .map(|number| Arc::new(sound(number)))
        .collect()
}

fn sound(number: usize) -> Sound {
    let mut tape = Tape(vec![0.0; BARS[number] * BAR]);
    match number {
        0 => (0..2).for_each(|bar| beat(&mut tape, bar)),
        1 => fill(&mut tape),
        2 => bass(&mut tape),
        3 => chords(&mut tape),
        4 => strings(&mut tape),
        5 => melody(&mut tape),
        _ => riser(&mut tape),
    }
    let samples = tape.finish(PEAKS[number]);
    let mut sound = Sound::with_room(RATE, 1, samples.len());
    (sound.id, sound.name) = (number as u32 + 1, NAMES[number].into());
    sound.push([&samples, &samples]);
    sound
}

/// The song: sixteen bars. It shows what the app can do: a cut, two sounds that fade into each other, a fade at the end.
pub fn song(sounds: &[Arc<Sound>]) -> Arrangement {
    let mut document = Document::default();
    let mut place = |sound: usize, track: usize, bar: usize| {
        document
            .place(Arc::clone(&sounds[sound]), track, bar * BAR)
            .unwrap_or(0)
    };
    for bar in [4, 6, 8, 10, 12] {
        place(0, 0, bar);
    }
    let cut = place(0, 0, 14);
    place(1, 0, 15);
    let first = place(2, 1, 4);
    place(2, 1, 8);
    let last_bass = place(2, 1, 12);
    let opening = place(3, 2, 0);
    let early = place(4, 2, 0);
    place(4, 2, 4);
    place(3, 2, 8);
    let end = place(4, 2, 12);
    place(5, 3, 4);
    place(5, 3, 12);
    place(6, 4, 2);
    place(6, 4, 10);
    let mut change = |id: u32, hold: Hold, frames: isize| {
        document.grab(id, hold);
        document.drag(frames, 0);
        document.release();
    };
    let beat = BAR as isize / 4;
    // The last beat makes room for the fill.
    change(cut, Hold::End, -4 * beat);
    change(opening, Hold::FadeIn, 4 * beat);
    // The strings are there a bar early and rise out of the chords.
    change(early, Hold::Beginning, 12 * beat);
    change(first, Hold::FadeIn, beat);
    change(end, Hold::FadeOut, -8 * beat);
    change(last_bass, Hold::FadeOut, -4 * beat);
    Arrangement::new(document.arrangement().clips().to_vec())
}

fn beat(tape: &mut Tape, bar: usize) {
    let start = 4.0 * bar as f64;
    for at in [0.0, 1.0, 2.0, 3.0] {
        tape.add(start + at, 1.0, 0.3, kick);
    }
    for at in [1.0, 3.0] {
        snare(tape, start + at, 0.6);
    }
    for eighth in 0..8 {
        let level = if eighth % 2 == 1 { 0.3 } else { 0.14 };
        let mut noise = Noise(19 + eighth);
        let mut before = 0.0;
        tape.add(start + f64::from(eighth) / 2.0, level, 0.09, |time| {
            let x = noise.next();
            let high = x - before;
            before = x;
            high * fall(52.0 * time)
        });
    }
}

fn fill(tape: &mut Tape) {
    tape.add(0.0, 1.0, 0.3, kick);
    for (n, at) in [0.0, 0.75, 1.5, 2.0, 2.25, 2.5, 2.75, 3.0, 3.25, 3.5, 3.75]
        .into_iter()
        .enumerate()
    {
        snare(tape, at, 0.25 + 0.05 * n as f64);
    }
}

fn kick(time: f64) -> f64 {
    // The pitch falls from 190 to 48 hertz: this is how far it has turned.
    sine(48.0 * time + 142.0 / 38.0 * (1.0 - fall(38.0 * time))) * fall(9.0 * time)
}

fn snare(tape: &mut Tape, at: f64, level: f64) {
    let mut noise = Noise(7);
    tape.add(at, level, 0.2, |time| {
        let drum = sine(188.0 * time + 2.0 * (1.0 - fall(60.0 * time))) * fall(26.0 * time);
        0.6 * drum + 0.55 * noise.next() * fall(21.0 * time)
    });
}

fn bass(tape: &mut Tape) {
    for (bar, chord) in CHORDS.iter().enumerate() {
        for (at, long, up) in [
            (0.0, 0.7, 0),
            (1.5, 0.2, 0),
            (2.0, 0.45, 7),
            (3.0, 0.2, 12),
            (3.5, 0.2, 7),
        ] {
            let hz = hz(chord[0] + up);
            tape.add(4.0 * bar as f64 + at, 1.0, long, |time| {
                let bright = 0.25 + 0.75 * fall(7.0 * time);
                (sine(hz * time)
                    + bright * (0.5 * sine(2.0 * hz * time) + 0.28 * sine(3.0 * hz * time)))
                    * fall(1.2 * time)
            });
        }
    }
}

fn chords(tape: &mut Tape) {
    for (bar, chord) in CHORDS.iter().enumerate() {
        for (at, level) in [(0.0, 1.0), (1.5, 0.7), (2.5, 0.8)] {
            for key in &chord[1..] {
                let hz = hz(*key);
                tape.add(4.0 * bar as f64 + at, level, 1.4, |time| {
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
                tape.add(4.0 * bar as f64, 1.0, 2.3, |time| {
                    let loud = (time / 0.3).min(1.0) * ((2.3 - time) / 0.4).min(1.0);
                    let tone =
                        (1..=5).map(|n| sine(f64::from(n) * (hz * time + 0.21)) / f64::from(n * n));
                    loud * tone.sum::<f64>()
                });
            }
        }
    }
}

fn melody(tape: &mut Tape) {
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
        let (hz, long) = (hz(key), long * 0.5);
        tape.add(at, 1.0, long, |time| {
            let loud = (time / 0.03).min((long - time) / 0.06).clamp(0.0, 1.0);
            let late = ((time - 0.25) / 0.3).clamp(0.0, 1.0);
            let turns = hz * time + 0.0012 * hz * late * sine(5.3 * time);
            loud * (sine(turns) + 0.3 * sine(2.0 * turns) + 0.12 * sine(3.0 * turns))
        });
    }
}

fn riser(tape: &mut Tape) {
    let mut noise = Noise(3);
    let (mut slow, mut before) = (0.0, 0.0);
    tape.add(0.0, 1.0, 4.0, |time| {
        // Noise that gets brighter and louder: more and more of what is high is let through.
        let open = 0.02 + 0.5 * (time / 4.0) * (time / 4.0);
        slow += open * (noise.next() - slow);
        let x = slow - before;
        before = slow;
        x * (time / 4.0) * (time / 4.0)
    });
}

/// A sound being made.
struct Tape(Vec<f64>);

impl Tape {
    /// Add a sound that lasts `seconds`, at a beat. `sound` says how it is at a time after its start.
    fn add(&mut self, beat: f64, level: f64, seconds: f64, mut sound: impl FnMut(f64) -> f64) {
        let from = (beat * (BAR / 4) as f64) as usize;
        let count = (seconds * f64::from(RATE)) as usize;
        for n in 0..count {
            // It never begins or ends with a jump.
            let edge = (n as f64 / 24.0)
                .min((count - 1 - n) as f64 / 240.0)
                .min(1.0);
            let x = level * edge * sound(n as f64 / f64::from(RATE));
            if let Some(sum) = self.0.get_mut(from + n) {
                *sum += x;
            }
        }
    }

    fn finish(self, peak: f64) -> Vec<f32> {
        let most = self.0.iter().fold(1e-9f64, |most, x| most.max(x.abs()));
        let last = self.0.len() - 1;
        let level = |n: usize, x: &f64| {
            // What rings on past the end is faded out over 5 ms.
            let edge = ((last - n) as f64 / 240.0).min(1.0);
            (x * edge * peak / most) as f32
        };
        self.0
            .iter()
            .enumerate()
            .map(|(n, x)| level(n, x))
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
