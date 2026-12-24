//! A recording to begin with, made with plain arithmetic and written as a WAV file.
//!
//! It is a take as a musician gets it, with something to do: silence before and after, a knock in the pause between the two
//! phrases, and the second phrase much too soft.
//!
//! Only `+ − × ÷` and `floor` are used (no system `sin`), so the file is meant to be the same on every platform.

use scriptorium_codec::{SampleFormat, encode_wav};

/// The name of the file.
pub const NAME: &str = "Guitar, take 3.wav";
/// Where the knock is, in seconds.
pub const KNOCK: [f64; 2] = [6.7, 7.2];
/// Where the second phrase begins, in seconds.
pub const SOFT: f64 = 7.7;
const SECONDS: f64 = 14.2;

/// The file, as its bytes.
pub fn file() -> Vec<u8> {
    // It fails only on a wrong number of channels or an impossible rate.
    encode_wav(&take(48_000.0), 48_000, SampleFormat::I24).unwrap_or_default()
}

/// A sine from plain arithmetic: `phase` counts whole turns. Within 0.1 % of the true sine.
fn sine(phase: f64) -> f64 {
    let turn = phase - phase.floor();
    let x = 2.0 * turn - 1.0;
    let y = 4.0 * x * (1.0 - x.abs());
    -(0.225 * (y * y.abs() - y) + y)
}

/// A key's frequency, numbered as in MIDI: key 69 is 440 Hz.
fn hz(key: i32) -> f64 {
    const HALF_STEP: f64 = 1.059_463_094_359_295_3;
    let steps = |n: i32, by: f64| (0..n).fold(440.0, |hz, _| hz * by);
    if key < 69 {
        steps(69 - key, 1.0 / HALF_STEP)
    } else {
        steps(key - 69, HALF_STEP)
    }
}

/// A plucked string: the overtones, each softer and shorter than the one below, and a little sharp as on a real string.
fn pluck(key: i32, rate: f64, seconds: f64) -> Vec<f64> {
    let count = (seconds * rate) as usize;
    let mut out = vec![0.0; count];
    for number in 1..=14 {
        let n = f64::from(number);
        let turns = hz(key) * n * (1.0 + 0.000_12 * n * n) / rate;
        // An overtone the rate cannot hold is left out.
        if turns >= 0.45 {
            break;
        }
        // Plucked at a fifth of its length, so every fifth overtone is missing.
        let place = sine(n / 10.0);
        let mut level = place.abs() / n;
        let falls = 1.1 + 0.55 * n;
        for (i, x) in out.iter_mut().enumerate() {
            *x += level * sine(turns * i as f64);
            level *= 1.0 - falls / rate;
        }
    }
    for (i, x) in out.iter_mut().enumerate() {
        let left = (count - 1 - i) as f64 / (0.06 * rate);
        *x *= (i as f64 / (0.0015 * rate)).min(1.0) * left.min(1.0);
    }
    out
}

/// Noise that is the same every time.
fn noise(count: usize) -> impl Iterator<Item = f64> {
    let mut state = 0x2545_f491u32;
    (0..count).map(move |_| {
        state = state.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        f64::from(state >> 16) / 32_768.0 - 1.0
    })
}

/// Something falls over: a dull thud and a rattle.
fn knock(rate: f64) -> Vec<f64> {
    let count = ((KNOCK[1] - KNOCK[0]) * rate) as usize;
    let mut slow = 0.0;
    noise(count)
        .enumerate()
        .map(|(i, x)| {
            let time = i as f64 / rate;
            let since = |at: f64, length: f64| {
                let left = 1.0 - (time - at) / length;
                if time < at || left < 0.0 {
                    0.0
                } else {
                    left * left * left
                }
            };
            slow += 0.08 * (x - slow);
            let thud =
                since(0.0, 0.2) * sine(time * 82.0) + since(0.11, 0.14) * sine(time * 118.0) * 0.6;
            let rattle = since(0.0, 0.03)
                + since(0.11, 0.05)
                + 0.6 * since(0.25, 0.05)
                + 0.4 * since(0.33, 0.04);
            thud + rattle * (0.35 * x + slow)
        })
        .collect()
}

/// The recording: two phrases of picked chords.
fn take(rate: f64) -> [Vec<f32>; 2] {
    // When in the phrase, in eighth notes, and which key.
    const PHRASES: [[(f64, i32); 17]; 2] = [
        [
            (0.0, 45),
            (1.0, 57),
            (2.0, 60),
            (3.0, 64),
            (4.0, 71),
            (5.0, 64),
            (6.0, 60),
            (7.0, 57),
            (8.0, 41),
            (9.0, 57),
            (10.0, 60),
            (11.0, 64),
            (12.0, 69),
            (13.0, 67),
            (14.0, 64),
            (15.0, 60),
            (16.0, 59),
        ],
        [
            (0.0, 48),
            (1.0, 55),
            (2.0, 60),
            (3.0, 64),
            (4.0, 67),
            (5.0, 64),
            (6.0, 60),
            (7.0, 55),
            (8.0, 43),
            (9.0, 55),
            (10.0, 59),
            (11.0, 62),
            (12.0, 67),
            (13.0, 62),
            (14.0, 59),
            (15.0, 62),
            (16.0, 45),
        ],
    ];
    let eighth = 60.0 / 108.0 / 2.0;
    let count = (SECONDS * rate) as usize;
    let mut mix = [vec![0.0f64; count], vec![0.0f64; count]];
    let mut add = |sound: &[f64], at: f64, level: f64, side: f64| {
        for (i, x) in sound.iter().enumerate() {
            let at = (at * rate) as usize + i;
            if at < count {
                mix[0][at] += x * level * (1.0 - side);
                mix[1][at] += x * level * (1.0 + side);
            }
        }
    };
    for (phrase, (start, level)) in [(1.0, 0.27), (SOFT, 0.07)].into_iter().enumerate() {
        for (n, (when, key)) in PHRASES[phrase].into_iter().enumerate() {
            // The last note rings; the others are stopped by the next bass note at the latest.
            let seconds = if n == 16 {
                1.1
            } else {
                ((8 - n % 8) as f64 * eighth).max(0.7)
            };
            let accent = if n % 8 == 0 {
                1.2
            } else {
                0.8 + 0.15 * (n % 3) as f64
            };
            let side = (f64::from(key) - 57.0) * 0.012;
            add(
                &pluck(key, rate, seconds),
                start + when * eighth,
                level * accent,
                side,
            );
        }
    }
    add(&knock(rate), KNOCK[0], 0.5, 0.0);
    for (channel, seed) in mix.iter_mut().zip([0usize, 7]) {
        // The hiss of the room, another on each side.
        for (x, hiss) in channel.iter_mut().zip(noise(count + seed).skip(seed)) {
            *x += 0.000_6 * hiss;
        }
    }
    mix.map(|channel| channel.into_iter().map(|x| x as f32).collect())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::edit::Edit;
    use crate::sound::Sound;

    #[test]
    fn the_recording_has_what_there_is_to_repair() {
        let edit = Edit::of(Sound::read(0, file()).unwrap().into());
        let peak = |from: f64, to: f64| edit.peak((from * 48e3) as usize..(to * 48e3) as usize);
        assert_eq!(
            (edit.rate(), edit.channels(), edit.frames()),
            (48_000, 2, 681_600)
        );
        assert!(peak(0.0, 0.99) < 0.001 && peak(6.56, 6.69) < 0.001 && peak(13.3, 14.2) < 0.001);
        let (first, knock, second) = (peak(1.0, 6.5), peak(6.7, 7.2), peak(SOFT, 13.2));
        assert!(first > 0.4 && first < 0.95, "{first}");
        assert!(knock > 0.3 && knock < 0.95, "{knock}");
        assert!(second * 2.5 < first, "{second}");
    }
}
