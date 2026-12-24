//! Three pieces of music to begin with, made with plain arithmetic and written as WAV files.
//!
//! The first two are one recording, cut in two in the middle of a ringing chord. Played one after the other, nobody should
//! hear where. The third has another sample rate and one channel.
//!
//! Only `+ − × ÷` and `floor` are used (no system `sin`), so the files are meant to be the same on every platform.

use scriptorium_codec::{SampleFormat, encode_wav};

/// How many files there are.
pub const FILES: usize = 3;

/// The names of the files.
pub const NAMES: [&str; FILES] = [
    "Harbour lights, part 1.wav",
    "Harbour lights, part 2.wav",
    "Slow rain, 44.1 kHz.wav",
];

/// The files, as their bytes.
pub fn files() -> [Vec<u8>; FILES] {
    let [left, right] = harbour(48_000.0);
    let cut = cut(48_000.0);
    // It fails only on a wrong number of channels or an impossible rate.
    let wav = |channels: &[&[f32]], rate| {
        encode_wav(channels, rate, SampleFormat::I24).unwrap_or_default()
    };
    [
        wav(&[&left[..cut], &right[..cut]], 48_000),
        wav(&[&left[cut..], &right[cut..]], 48_000),
        wav(&[&rain(44_100.0)], 44_100),
    ]
}

const BARS: usize = 16;
/// The frames of one beat, at 92 beats a minute.
fn beat(rate: f64) -> f64 {
    rate * 60.0 / 92.0
}

/// Where the recording is cut: in the eighth bar, a little after its third beat.
fn cut(rate: f64) -> usize {
    (beat(rate) * (7.0 * 4.0 + 2.3)) as usize
}

/// A recording being made: two channels that sounds are added to.
struct Tape {
    rate: f64,
    left: Vec<f64>,
    right: Vec<f64>,
}

impl Tape {
    fn new(rate: f64, seconds: f64) -> Tape {
        let silence = vec![0.0; (rate * seconds) as usize];
        Tape {
            rate,
            left: silence.clone(),
            right: silence,
        }
    }

    /// Add a sound. `side` is −1 for left to 1 for right.
    fn add(&mut self, sound: &[f64], at: f64, level: f64, side: f64) {
        let at = at as usize;
        let (left, right) = (level * (1.0 - side.max(0.0)), level * (1.0 + side.min(0.0)));
        for (i, x) in sound.iter().enumerate() {
            let (Some(l), Some(r)) = (self.left.get_mut(at + i), self.right.get_mut(at + i)) else {
                return;
            };
            *l += x * left;
            *r += x * right;
        }
    }

    /// An echo that wanders from side to side, and then the end faded out and the largest sample brought to `peak`.
    fn finish(mut self, delay: f64, fade: f64, peak: f64) -> [Vec<f32>; 2] {
        let delay = delay as usize;
        for i in delay..self.left.len() {
            self.left[i] += 0.32 * self.right[i - delay];
            self.right[i] += 0.32 * self.left[i - delay];
        }
        let count = self.left.len();
        let fade = fade * self.rate;
        let mut most = 0.0f64;
        for channel in [&mut self.left, &mut self.right] {
            for (i, x) in channel.iter_mut().enumerate() {
                *x *= ((count - 1 - i) as f64 / fade).min(1.0);
                most = most.max(x.abs());
            }
        }
        [self.left, self.right].map(|c| c.iter().map(|x| (x * peak / most) as f32).collect())
    }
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

/// A tone: overtones by number, level and how fast each dies away (per second).
fn tone(key: i32, rate: f64, seconds: f64, attack: f64, overtones: &[(f64, f64, f64)]) -> Vec<f64> {
    let count = (seconds * rate) as usize;
    let mut out = vec![0.0; count];
    for (number, level, falls) in overtones {
        let turns = hz(key) * number / rate;
        // An overtone the rate cannot hold is left out.
        if turns >= 0.45 {
            continue;
        }
        let mut level = *level;
        for (i, x) in out.iter_mut().enumerate() {
            *x += level * sine(turns * i as f64);
            level *= 1.0 - falls / rate;
        }
    }
    for (i, x) in out.iter_mut().enumerate() {
        let left = (count - 1 - i) as f64 / (0.1 * rate);
        *x *= (i as f64 / (attack * rate)).min(1.0) * left.min(1.0);
    }
    out
}

const KEYS: [(f64, f64, f64); 5] = [
    (1.0, 1.0, 1.4),
    (2.0, 0.38, 2.8),
    (3.0, 0.13, 5.0),
    (4.0, 0.09, 9.0),
    (7.0, 0.05, 26.0),
];
const BASS: [(f64, f64, f64); 3] = [(1.0, 1.0, 1.8), (2.0, 0.35, 3.5), (3.0, 0.12, 8.0)];
const BELL: [(f64, f64, f64); 4] = [
    (1.0, 1.0, 2.2),
    (2.0, 0.2, 3.0),
    (3.0, 0.25, 6.0),
    (5.4, 0.1, 14.0),
];

/// Noise that is the same every time.
fn noise(count: usize) -> impl Iterator<Item = f64> {
    let mut state = 0x2545_f491u32;
    (0..count).map(move |_| {
        state = state.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        f64::from(state >> 16) / 32_768.0 - 1.0
    })
}

/// A short burst of the noise's highest part.
fn brush(rate: f64, seconds: f64) -> Vec<f64> {
    let count = (seconds * rate) as usize;
    let mut last = 0.0;
    noise(count)
        .enumerate()
        .map(|(i, x)| {
            let left = 1.0 - i as f64 / count as f64;
            let high = x - last;
            last = x;
            0.5 * high * left * left * left * (i as f64 / (0.001 * rate)).min(1.0)
        })
        .collect()
}

/// A drum whose pitch falls.
fn thump(rate: f64) -> Vec<f64> {
    let count = (0.26 * rate) as usize;
    let mut phase = 0.0;
    (0..count)
        .map(|i| {
            let left = 1.0 - i as f64 / count as f64;
            phase += (46.0 + 90.0 * left * left * left * left * left * left) / rate;
            sine(phase) * left * left
        })
        .collect()
}

/// Sixteen bars: a chord on each, a broken chord above it, a bass, soft drums, and in the second half a tune.
fn harbour(rate: f64) -> [Vec<f32>; 2] {
    // D minor 9, B♭ major 7, F, C, each as a root and four keys above it.
    const CHORDS: [(i32, [i32; 4]); 4] = [
        (38, [57, 60, 64, 65]),
        (34, [58, 62, 65, 69]),
        (41, [57, 60, 65, 67]),
        (36, [55, 60, 64, 67]),
    ];
    // The tune, by eighth notes: when, which key, how loud.
    const TUNE: [(usize, i32, f64); 14] = [
        (0, 77, 1.0),
        (3, 76, 0.8),
        (4, 74, 0.9),
        (6, 72, 0.7),
        (8, 74, 1.0),
        (13, 69, 0.7),
        (14, 72, 0.8),
        (16, 74, 0.9),
        (19, 72, 0.7),
        (20, 69, 0.8),
        (24, 67, 0.9),
        (27, 69, 0.7),
        (28, 72, 0.9),
        (30, 76, 0.7),
    ];
    let beat = beat(rate);
    let mut tape = Tape::new(rate, 0.2 + (4 * BARS + 4) as f64 * beat / rate);
    let (kick, tick, sweep) = (thump(rate), brush(rate, 0.04), brush(rate, 0.16));
    for bar in 0..BARS {
        let at = (bar * 4) as f64 * beat;
        let (root, keys) = CHORDS[bar % 4];
        // The last bar holds its chord and nothing else.
        let last = bar + 1 == BARS;
        for (n, key) in keys.into_iter().enumerate() {
            let held = tone(key, rate, 3.2, 0.006, &KEYS);
            // Struck a little one after the other, as a hand does.
            let late = n as f64 * 0.012 * rate;
            tape.add(&held, at + late, 0.13, (n as f64 - 1.5) * 0.25);
        }
        let low = tone(root, rate, 1.5, 0.004, &BASS);
        tape.add(&low, at, 0.42, 0.0);
        if last {
            continue;
        }
        tape.add(&low, at + 2.5 * beat, 0.3, 0.0);
        for eighth in 0..8 {
            let when = at + eighth as f64 * beat / 2.0;
            let soft = if eighth % 2 == 0 { 0.5 } else { 1.0 };
            if bar >= 2 {
                tape.add(&tick, when, 0.055 * soft, 0.3);
                let key = keys[[0, 2, 1, 3, 2, 1, 3, 2][eighth]] + 12;
                let plucked = tone(key, rate, 1.1, 0.002, &KEYS);
                let side = if eighth % 2 == 0 { -0.45 } else { 0.45 };
                tape.add(&plucked, when, 0.075 * (1.2 - 0.4 * soft), side);
            }
        }
        if bar >= 4 {
            tape.add(&kick, at, 0.5, 0.0);
            tape.add(&kick, at + 2.5 * beat, 0.38, 0.0);
            tape.add(&sweep, at + beat, 0.16, -0.1);
            tape.add(&sweep, at + 3.0 * beat, 0.16, -0.1);
        }
    }
    for phrase in 0..2 {
        for (eighth, key, level) in TUNE {
            let at = ((6 + phrase * 4) * 8 + eighth) as f64 * beat / 2.0;
            tape.add(&tone(key, rate, 1.8, 0.004, &BELL), at, 0.12 * level, 0.12);
        }
    }
    tape.finish(0.75 * beat, 2.0, 0.6)
}

/// Slow bells over two held notes.
fn rain(rate: f64) -> Vec<f32> {
    let mut tape = Tape::new(rate, 18.0);
    for (n, key) in [81, 76, 74, 69, 71, 76, 78, 74, 69, 64, 66, 69, 74]
        .into_iter()
        .enumerate()
    {
        let at = n as f64 * 1.15 * rate;
        tape.add(&tone(key, rate, 3.4, 0.003, &BELL), at, 0.2, 0.0);
        if n % 4 == 0 {
            let low = [50, 47, 43, 50][n / 4];
            tape.add(&tone(low, rate, 4.6, 0.02, &BASS), at, 0.3, 0.0);
            tape.add(&tone(low + 7, rate, 4.6, 0.02, &KEYS), at, 0.16, 0.0);
        }
    }
    let [left, _] = tape.finish(0.43 * rate, 2.5, 0.5);
    left
}

#[cfg(test)]
mod tests {
    use cantrips::sampler::Source;

    use super::*;
    use crate::track::Track;

    #[test]
    fn the_files_can_be_read_and_the_cut_is_in_the_sound() {
        let tracks = files().map(|file| Track::read(file).unwrap().0);
        let shape = |t: &Track| {
            (
                t.hertz(),
                t.channel_count(),
                t.frames() / t.hertz() as usize,
            )
        };
        assert_eq!(
            tracks.each_ref().map(shape),
            [(48_000, 2, 19), (48_000, 2, 24), (44_100, 1, 18)]
        );
        // A tenth of a second on both sides of the cut is well above silence.
        let end = tracks[0].channel(0).unwrap();
        let begin = tracks[1].channel(0).unwrap();
        for side in [&end[end.len() - 4_800..], &begin[..4_800]] {
            assert!(side.iter().fold(0.0f32, |m, x| m.max(x.abs())) > 0.05);
        }
    }
}
