//! Three songs to begin with, made with plain arithmetic: one much too soft, one with a single loud knock, and one that is
//! already as loud as it can be.

use scriptorium_codec::{SampleFormat, encode_wav};

const RATE: u32 = 48_000;
const SECONDS: f64 = 14.0;

/// The songs as WAV files, with their names.
pub fn songs() -> Vec<(&'static str, Vec<u8>)> {
    let file = |song: [Vec<f32>; 2]| {
        // It fails only on a wrong number of channels or an impossible rate.
        encode_wav(&song, RATE, SampleFormat::I24).unwrap_or_default()
    };
    vec![
        ("1 A soft guitar.wav", file(soft_guitar())),
        ("2 Guitar and a knock.wav", file(knocked_guitar())),
        ("3 The loud band.wav", file(loud_band())),
    ]
}

/// A sine from plain arithmetic: `phase` counts whole turns. Within 0.1 % of the true sine.
fn sine(phase: f64) -> f64 {
    let turn = phase - phase.floor();
    let x = 2.0 * turn - 1.0;
    let y = 4.0 * x * (1.0 - x.abs());
    -(0.225 * (y * y.abs() - y) + y)
}

/// The frequency of a key, `steps` half steps from 110 Hz.
fn hz(steps: i32) -> f64 {
    const HALF_STEP: f64 = 1.059_463_094_359_295_3;
    (0..steps).fold(110.0, |hz, _| hz * HALF_STEP)
}

/// Noise that is the same every time.
struct Noise(u32);

impl Noise {
    fn next(&mut self) -> f64 {
        self.0 = self.0.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        f64::from(self.0 >> 16) / 32_768.0 - 1.0
    }
}

type Mix = [Vec<f64>; 2];

fn silence() -> Mix {
    let count = (SECONDS * f64::from(RATE)) as usize;
    [vec![0.0; count], vec![0.0; count]]
}

/// Add a sound of `seconds` that begins at `at`. `side` is −1 for left and 1 for right.
fn add(mix: &mut Mix, at: f64, seconds: f64, side: f64, mut sound: impl FnMut(f64) -> f64) {
    let rate = f64::from(RATE);
    let first = (at * rate) as usize;
    for n in 0..(seconds * rate) as usize {
        let time = n as f64 / rate;
        // Every sound begins and ends at zero.
        let edge = (time / 0.002).min(1.0) * ((seconds - time) / 0.02).min(1.0);
        let x = sound(time) * edge;
        for (channel, gain) in mix.iter_mut().zip([1.0 - side, 1.0 + side]) {
            if let Some(out) = channel.get_mut(first + n) {
                *out += x * gain;
            }
        }
    }
}

/// A plucked string: the overtones, each softer and shorter than the one below.
fn pluck(hz: f64, time: f64) -> f64 {
    (1..=8)
        .map(|n| {
            let n = f64::from(n);
            let fall = (1.0 - time * (0.3 + 0.12 * n)).max(0.0);
            sine(hz * n * time) * fall * fall * fall * fall / n
        })
        .sum()
}

/// Picked chords over seven bars of 2 s, each louder than the one before.
fn guitar(level: f64) -> Mix {
    const CHORDS: [[i32; 4]; 4] = [
        [0, 12, 15, 19],
        [8, 12, 15, 20],
        [3, 10, 15, 19],
        [10, 14, 17, 22],
    ];
    let mut mix = silence();
    for eighth in 0..56usize {
        let chord = CHORDS[eighth / 8 % 4];
        let key = chord[[0, 1, 2, 3, 2, 1, 3, 2][eighth % 8]];
        let swell = level * (0.4 + 0.6 * eighth as f64 / 55.0);
        let side = 0.3 * f64::from(key - 12) / 12.0;
        add(&mut mix, eighth as f64 * 0.25, 1.6, side, |t| {
            swell * pluck(hz(key), t)
        });
    }
    mix
}

fn finished(mix: Mix, ceiling: f64) -> [Vec<f32>; 2] {
    mix.map(|channel| {
        let cut = channel.into_iter().map(|x| x.clamp(-ceiling, ceiling));
        cut.map(|x| x as f32).collect()
    })
}

fn soft_guitar() -> [Vec<f32>; 2] {
    finished(guitar(0.03), 1.0)
}

/// Not so soft, but somebody knocks against the microphone once.
fn knocked_guitar() -> [Vec<f32>; 2] {
    let mut mix = guitar(0.08);
    add(&mut mix, 6.1, 0.12, 0.0, |t| {
        let fall = 1.0 - t / 0.12;
        0.9 * fall * fall * sine(95.0 * t + 0.1)
    });
    finished(mix, 1.0)
}

/// Drums, a bass and the guitar, driven until the tops are cut off, as a finished mix often comes.
fn loud_band() -> [Vec<f32>; 2] {
    let mut mix = guitar(0.35);
    let mut noise = Noise(0x2545_f491);
    for beat in 0..28usize {
        let at = beat as f64 * 0.5;
        // The kick falls from 160 Hz to 50 Hz.
        add(&mut mix, at, 0.25, 0.0, |t| {
            let fall = (1.0 - t / 0.25).max(0.0);
            1.1 * fall * fall * sine(50.0 * t + 6.0 * (1.0 - fall * fall))
        });
        if beat % 2 == 1 {
            add(&mut mix, at, 0.18, 0.1, |t| {
                let fall = (1.0 - t / 0.18).max(0.0);
                0.8 * fall * fall * (0.7 * noise.next() + 0.5 * sine(190.0 * t))
            });
        }
        for half in [0.0, 0.25] {
            add(&mut mix, at + half, 0.05, -0.3, |t| {
                0.25 * (1.0 - t / 0.05).max(0.0) * noise.next()
            });
        }
        let key = [0, 8, 3, 10][beat / 4 % 4];
        add(&mut mix, at, 0.45, 0.0, |t| {
            0.5 * (sine(hz(key) / 2.0 * t) + 0.4 * sine(hz(key) * t))
        });
    }
    finished(mix, 0.98)
}
