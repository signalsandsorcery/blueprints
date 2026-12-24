//! The sounds: an electric piano and a click, made with plain arithmetic.
//!
//! There is a tone for every key that can be played, made at the device's sample rate, so the sampler never resamples.
//! Only `+ − × ÷` and `floor` are used (no system `sin`), so the samples are meant to be the same numbers on every
//! platform.

use std::ops::RangeInclusive;
use std::sync::Arc;

/// The keys that have a tone, numbered as in MIDI: G2 to A4.
pub const KEYS: RangeInclusive<u8> = 43..=69;
/// How long a tone rings, in seconds.
const RINGS: f64 = 2.6;
/// The largest sample of a tone and of the loudest click.
const TONE: f64 = 0.17;
const CLICK: f64 = 0.22;

/// The three clicks. The numbers are the keys of their notes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Click {
    /// The first beat of a bar.
    Bar = 0,
    /// The first beat of a group.
    Group = 1,
    /// Any other beat.
    Beat = 2,
}

/// Every sound at one sample rate.
#[derive(Clone, Debug)]
pub struct Sounds {
    tones: Vec<Arc<[f32]>>,
    clicks: Vec<Arc<[f32]>>,
}

impl Sounds {
    /// Make them. This allocates; do it before audio starts.
    pub fn new(rate: u32) -> Sounds {
        let rate = f64::from(rate.max(8_000));
        Sounds {
            tones: KEYS.map(|key| tone(key, rate)).collect(),
            clicks: [(2_000.0, 1.0), (1_500.0, 0.7), (1_000.0, 0.4)]
                .map(|(hz, level)| click(hz, level, rate))
                .into(),
        }
    }

    /// The tone of a key. Cloning the handle never allocates.
    pub fn tone(&self, key: u8) -> Option<Arc<[f32]>> {
        let at = usize::from(key).checked_sub(usize::from(*KEYS.start()))?;
        self.tones.get(at).cloned()
    }

    /// A click, by its number in [`Click`].
    pub fn click(&self, number: u8) -> Option<Arc<[f32]>> {
        self.clicks.get(usize::from(number)).cloned()
    }
}

/// A sine from plain arithmetic: `phase` counts whole turns. Within 0.1 % of the true sine.
fn sine(phase: f64) -> f64 {
    let turn = phase - phase.floor();
    let x = 2.0 * turn - 1.0;
    let y = 4.0 * x * (1.0 - x.abs());
    -(0.225 * (y * y.abs() - y) + y)
}

/// A key's frequency. A4, key 69, is 440 Hz, and twelve equal steps make an octave.
fn hz(key: u8) -> f64 {
    const HALF_STEP: f64 = 1.059_463_094_359_295_3;
    (key..69).fold(440.0, |hz, _| hz / HALF_STEP)
}

fn tone(key: u8, rate: f64) -> Arc<[f32]> {
    // Each overtone's number, level and how fast it dies away. The high ones are the strike, the first is the tone.
    const OVERTONES: [(f64, f64, f64); 5] = [
        (1.0, 1.0, 1.5),
        (2.0, 0.42, 3.0),
        (3.0, 0.16, 5.0),
        (4.0, 0.12, 9.0),
        (7.0, 0.09, 26.0),
    ];
    let turns = hz(key) / rate;
    let frames = (RINGS * rate) as usize;
    let mut out = vec![0.0f64; frames];
    for (number, level, falls) in OVERTONES {
        let step = 1.0 - falls / rate;
        let mut level = level;
        for (i, o) in out.iter_mut().enumerate() {
            *o += level * sine(turns * number * i as f64);
            level *= step;
        }
    }
    finish(out, 0.003 * rate, 0.25 * rate, TONE)
}

fn click(hz: f64, level: f64, rate: f64) -> Arc<[f32]> {
    let frames = (0.03 * rate) as usize;
    let out = (0..frames).map(|i| {
        let left = 1.0 - i as f64 / frames as f64;
        sine(hz * i as f64 / rate) * left * left * left
    });
    finish(out.collect(), 0.0005 * rate, 0.002 * rate, CLICK * level)
}

/// Fade in over `rise` frames and out over the last `fall`, and bring the largest sample to `peak`.
fn finish(mut out: Vec<f64>, rise: f64, fall: f64, peak: f64) -> Arc<[f32]> {
    let last = out.len() - 1;
    for (i, o) in out.iter_mut().enumerate() {
        *o *= (i as f64 / rise).min(1.0) * ((last - i) as f64 / fall).min(1.0);
    }
    let largest = out.iter().fold(0.0f64, |most, x| most.max(x.abs()));
    out.iter().map(|x| (x * peak / largest) as f32).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::theory::{DEGREES, Key, Scale};

    #[test]
    fn every_chord_of_every_key_has_its_tones() {
        let sounds = Sounds::new(48_000);
        for pitch in 0..12 {
            for scale in Scale::ALL {
                for degree in 0..DEGREES {
                    let keys = Key::on(pitch, scale).chord(degree, true).keys();
                    assert!(keys.iter().all(|k| sounds.tone(*k).is_some()), "{keys:?}");
                }
            }
        }
        assert!(sounds.tone(42).is_none() && sounds.tone(70).is_none());
        assert!(sounds.click(2).is_some() && sounds.click(3).is_none());
    }

    #[test]
    fn a_tone_has_its_pitch_and_ends_on_zero() {
        assert!((hz(57) - 220.0).abs() < 1e-9);
        let sounds = Sounds::new(48_000);
        for key in KEYS {
            let tone = sounds.tone(key).unwrap();
            assert_eq!((tone[0], tone.last()), (0.0, Some(&0.0)));
            // Late in the tone only the first overtone is left. Count its rises through zero in one second.
            let rises = tone[60_000..108_000]
                .windows(2)
                .filter(|w| w[0] < 0.0 && w[1] >= 0.0)
                .count();
            assert!((rises as f64 - hz(key)).abs() <= 1.5, "{key}: {rises}");
        }
    }
}
