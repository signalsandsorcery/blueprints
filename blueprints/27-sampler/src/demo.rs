//! Three sounds from plain arithmetic, each one tone of middle C, and how they are played.
//!
//! Only `+ − × ÷` and `floor` are used (no system `sin`), so the samples are meant to be the same numbers on every
//! platform.

use crate::patch::Patch;
use crate::sound::Sound;

/// Their sample rate.
pub const RATE: u32 = 48_000;
/// Their names.
pub const NAMES: [&str; 3] = ["Reed", "Strings", "Bell"];

/// A sound by its place in [`NAMES`], and how it is played. The first two are looped, so a key can be held for as long as
/// you like. The bell rings out.
pub fn sound(number: usize) -> (Sound, Patch) {
    let (seconds, make): (f64, fn(f64) -> f64) = match number {
        0 => (2.8, reed),
        1 => (3.2, strings),
        _ => (4.0, bell),
    };
    let frames = (seconds * f64::from(RATE)) as usize;
    let mut noise = Noise(11);
    // Only the reed has breath.
    let breath = if number == 0 { 0.05 } else { 0.0 };
    let samples: Vec<f64> = (0..frames)
        .map(|n| {
            let time = n as f64 / f64::from(RATE);
            let edge = ((frames - 1 - n) as f64 / 2_400.0).min(1.0);
            (make(time) + breath * noise.sample() * (0.3 + fall(9.0 * time))) * edge
        })
        .collect();
    let most = samples.iter().fold(1e-9f64, |most, x| most.max(x.abs()));
    let samples: Vec<f32> = samples.iter().map(|x| (0.5 * x / most) as f32).collect();
    let mut sound = Sound::with_room(RATE, 1, frames);
    sound.name = NAMES[number.min(2)].into();
    sound.push([&samples, &samples]);
    let whole = Patch::whole(&sound);
    let patch = match number {
        0 => Patch {
            looping: true,
            loop_start: 52_000,
            loop_end: 110_000,
            crossfade: 1_500,
            release_ms: 140.0,
            ..whole
        }
        .find_loop(&sound),
        1 => Patch {
            looping: true,
            loop_start: 60_000,
            loop_end: 138_000,
            crossfade: 24_000,
            attack_ms: 90.0,
            release_ms: 500.0,
            ..whole
        },
        _ => Patch {
            release_ms: 900.0,
            ..whole
        },
    };
    let patch = patch.settled(&sound);
    (sound, patch)
}

fn reed(time: f64) -> f64 {
    const PARTIALS: [f64; 9] = [1.0, 0.28, 0.62, 0.2, 0.4, 0.12, 0.2, 0.06, 0.09];
    let hz = hz(60);
    let late = ((time - 0.45) / 0.4).clamp(0.0, 1.0);
    let turns = hz * time + 0.0009 * hz * late * sine(5.0 * time);
    // The high partials come in last, as when a player's lips close.
    let tone = PARTIALS.iter().enumerate().map(|(n, level)| {
        let n = n as f64 + 1.0;
        level * (time * 38.0 / n).min(1.0) * sine(n * turns)
    });
    tone.sum::<f64>() * (1.0 + 0.06 * late * sine(5.0 * time + 0.25))
}

fn strings(time: f64) -> f64 {
    let loud = (time / 0.12).min(1.0);
    let voices = [0.9952, 0.9981, 1.0, 1.0017, 1.0046].map(|tune| {
        let turns = hz(60) * tune * time + 13.7 * tune;
        (1..=10)
            .map(|n| sine(f64::from(n) * turns) / f64::from(n))
            .sum::<f64>()
    });
    loud * voices.iter().sum::<f64>()
}

fn bell(time: f64) -> f64 {
    const PARTIALS: [(f64, f64, f64); 6] = [
        (0.5, 0.5, 0.8),
        (1.0, 1.0, 1.2),
        (1.19, 0.6, 1.9),
        (2.0, 0.55, 2.4),
        (2.74, 0.35, 4.0),
        (5.4, 0.25, 8.0),
    ];
    PARTIALS
        .iter()
        .map(|(ratio, level, falls)| level * sine(ratio * hz(60) * time) * fall(falls * time))
        .sum()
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
    fn sample(&mut self) -> f64 {
        self.0 = self.0.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        f64::from(self.0 >> 16) / 32_768.0 - 1.0
    }
}
