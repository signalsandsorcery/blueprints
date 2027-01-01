//! Three riffs on plucked strings, from plain arithmetic.
//!
//! A string is a short noise that goes round and round in a delay line and gets darker with each round (Karplus and Strong,
//! 1983), with Jaffe and Smith's all-pass for the exact pitch.
//!
//! Only `+ − × ÷` and `floor` are used (no system `sin`), so the samples are meant to be the same numbers on every
//! platform.

use crate::sound::Sound;

/// Their sample rate.
pub const RATE: u32 = 48_000;
/// Their names.
pub const NAMES: [&str; 3] = ["Picking", "Chords", "Lead"];
/// Frames of an eighth note, at 100 beats a minute. Each riff has 32 of them.
const EIGHTH: usize = 14_400;

/// A string that is plucked: on which eighth, which key, and how hard from 0 to 1.
type Pluck = (usize, u8, f64);

/// A riff by its place in [`NAMES`]. It is made to be repeated: what still rings at its end rings on at its beginning.
pub fn riff(number: usize) -> Sound {
    let plucks: Vec<Pluck> = match number {
        // Four chords, taken apart.
        0 => [
            [45, 52, 57, 60, 64, 60, 57, 52],
            [41, 48, 53, 57, 60, 57, 53, 48],
            [48, 55, 60, 64, 67, 64, 60, 55],
            [43, 50, 55, 59, 62, 59, 55, 50],
        ]
        .iter()
        .flatten()
        .enumerate()
        .map(|(n, key)| (n, *key, if n % 8 == 0 { 0.9 } else { 0.6 }))
        .collect(),
        // A root, a fifth and an octave at once.
        1 => [
            (0, 40),
            (3, 40),
            (4, 43),
            (6, 45),
            (8, 40),
            (11, 40),
            (12, 46),
            (13, 45),
            (16, 40),
            (19, 40),
            (20, 43),
            (22, 45),
            (24, 43),
            (28, 40),
        ]
        .iter()
        .flat_map(|(n, root)| [0, 7, 12].map(|up| (*n, root + up, 0.7)))
        .collect(),
        // One string after the other.
        _ => [
            (0, 64),
            (2, 67),
            (3, 69),
            (6, 72),
            (8, 69),
            (10, 67),
            (11, 64),
            (14, 62),
            (16, 64),
            (19, 60),
            (20, 62),
            (22, 64),
            (24, 57),
            (28, 60),
            (30, 62),
        ]
        .iter()
        .map(|(n, key)| (*n, *key, 0.8))
        .collect(),
    };
    let mut sum = vec![0.0f64; 32 * EIGHTH];
    for (n, (eighth, key, level)) in plucks.into_iter().enumerate() {
        // The strings of a chord are hit one after the other.
        let at = eighth * EIGHTH + if number == 1 { 260 * (n % 3) } else { 0 };
        let rings = string(key, if number == 1 { 0.32 } else { 0.22 }, 1 + n as u32);
        let length = sum.len();
        for (m, x) in rings.into_iter().enumerate() {
            sum[(at + m) % length] += level * x;
        }
    }
    let most = sum.iter().fold(1e-9f64, |most, x| most.max(x.abs()));
    let samples: Vec<f32> = sum.iter().map(|x| (0.5 * x / most) as f32).collect();
    let mut sound = Sound::with_room(RATE, 1, samples.len());
    sound.name = NAMES[number.min(2)].into();
    sound.push([&samples, &samples]);
    sound
}

/// The frequency of a key.
fn hertz(key: u8) -> f64 {
    const HALF_STEP: f64 = 1.059_463_094_359_295_3;
    let steps = i32::from(key) - 69;
    let ratio: f64 = (0..steps.abs()).map(|_| HALF_STEP).product();
    if steps < 0 {
        440.0 / ratio
    } else {
        440.0 * ratio
    }
}

/// Three seconds of a string. `soft` is how much each round takes from the high tones, 0 to 0.5.
fn string(key: u8, soft: f64, seed: u32) -> Vec<f64> {
    // The darkening makes a round one frame longer, and the all-pass half a frame to one and a half.
    let round = f64::from(RATE) / hertz(key);
    let delay = (round - 1.5).floor();
    let rest = round - 1.0 - delay;
    let bend = (1.0 - rest) / (1.0 + rest);
    let delay = delay as usize;
    let mut noise = Noise(seed.wrapping_mul(7_919));
    let mut dark = 0.0;
    let burst: Vec<f64> = (0..delay)
        .map(|_| {
            dark += 0.45 * (noise.next() - dark);
            dark
        })
        .collect();
    // Plucked at a fifth of its length, which leaves out every fifth overtone.
    let place = delay / 5;
    let frames = 3 * RATE as usize;
    let mut out = vec![0.0f64; frames];
    let (mut last_in, mut last_out) = (0.0, 0.0);
    for n in 0..frames {
        let before = |back: usize| n.checked_sub(back).map_or(0.0, |at| out[at]);
        let darker =
            soft / 2.0 * (before(delay) + before(delay + 2)) + (1.0 - soft) * before(delay + 1);
        let tuned = bend * darker + last_in - bend * last_out;
        (last_in, last_out) = (darker, tuned);
        let pluck = burst.get(n).copied().unwrap_or(0.0)
            - n.checked_sub(place)
                .and_then(|n| burst.get(n))
                .copied()
                .unwrap_or(0.0);
        out[n] = 0.996 * tuned + pluck;
    }
    // The end is faded, so that it does not break off.
    let fade = RATE as usize / 2;
    for (left, x) in out.iter_mut().rev().enumerate().take(fade) {
        *x *= left as f64 / fade as f64;
    }
    out
}

/// White noise between −1 and 1.
struct Noise(u32);

impl Noise {
    fn next(&mut self) -> f64 {
        self.0 = self.0.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        f64::from(self.0 >> 8) / f64::from(1 << 23) - 1.0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_string_has_its_pitch() {
        for key in [40, 57, 72] {
            let sound = string(key, 0.22, 3);
            // The delay at which the sound is most like itself, found between two frames by a parabola.
            let part = &sound[24_000..48_000];
            let like = |back: usize| -> f64 {
                let pairs = part.iter().zip(&sound[24_000 - back..]);
                pairs.map(|(a, b)| a * b).sum()
            };
            let round = f64::from(RATE) / hertz(key);
            let near = round as usize;
            let best = (near - 2..=near + 3).max_by(|a, b| like(*a).total_cmp(&like(*b)));
            let best = best.unwrap_or(near);
            let [a, b, c] = [like(best - 1), like(best), like(best + 1)];
            let found = best as f64 + 0.5 * (a - c) / (a - 2.0 * b + c);
            let cents = 1200.0 * (round / found).log2();
            assert!(cents.abs() < 6.0, "key {key} is {cents:.1} hundredths off");
        }
    }

    #[test]
    fn a_riff_goes_over_into_itself() {
        for number in 0..NAMES.len() {
            let sound = riff(number);
            let samples = &sound.samples()[0];
            assert_eq!(samples.len(), 460_800);
            let loudest = samples.iter().fold(0.0f32, |most, x| most.max(x.abs()));
            assert!((loudest - 0.5).abs() < 1e-3);
            // What rings at the end is there: no silence before the first pluck comes again.
            let end = &samples[samples.len() - 4_800..];
            assert!(end.iter().any(|x| x.abs() > 0.001), "{number}");
        }
    }
}
