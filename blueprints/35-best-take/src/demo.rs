//! Three takes of one melody, four bars long, made with plain arithmetic. Each has a wrong note in another bar.
//!
//! They differ as three takes of one player do: a note comes a little late, a string is a little flat, the vibrato has its
//! own pace, and no two waves lie on each other. Only `+ − × ÷` and `floor` are used (no system `sin`), so the samples are
//! meant to be the same numbers on every platform.

use crate::plan::TAKES;
use crate::takes::Takes;

/// The sample rate of the takes.
pub const RATE: u32 = 48_000;
/// A bar lasts two and a half seconds: four beats at 96 a minute.
pub const BAR_SECONDS: f64 = 2.5;
const BARS: usize = 4;
const BEAT_SECONDS: f64 = BAR_SECONDS / 4.0;

/// The melody: at which beat, for how many, which key.
const MELODY: [(f64, f64, u8); 14] = [
    (0.0, 1.0, 69),
    (1.0, 1.0, 72),
    (2.0, 1.5, 76),
    (4.0, 1.0, 74),
    (5.0, 1.0, 72),
    (6.0, 1.5, 71),
    (8.0, 0.5, 72),
    (8.5, 0.5, 74),
    (9.0, 1.0, 76),
    (10.0, 1.5, 79),
    (12.0, 1.0, 77),
    (13.0, 0.5, 76),
    (13.5, 0.5, 74),
    (14.0, 1.75, 69),
];

/// The wrong note of each take: which note of the melody, and the key that was hit.
const WRONG: [(usize, u8); TAKES] = [(5, 70), (9, 78), (13, 68)];
/// How far each take is from its pitch.
const TUNED: [f64; TAKES] = [1.0, 1.001_7, 0.998_6];
/// The turns of its vibrato in a second.
const VIBRATO: [f64; TAKES] = [5.2, 5.7, 4.9];

/// The three takes.
pub fn takes() -> Result<Takes, String> {
    Takes::new(RATE, (0..TAKES).map(take).collect())
}

/// The wrong note of a take, from its beginning to its end in seconds.
pub fn wrong(take: usize) -> (f64, f64) {
    let (at, beats, _) = MELODY[WRONG[take].0];
    (at * BEAT_SECONDS, (at + beats) * BEAT_SECONDS)
}

fn take(take: usize) -> Vec<f32> {
    let frames = (BARS as f64 * BAR_SECONDS * f64::from(RATE)) as usize;
    let mut out = vec![0.0; frames];
    for (n, (at, beats, right)) in MELODY.into_iter().enumerate() {
        let key = match WRONG[take] {
            (wrong, key) if wrong == n => key,
            _ => right,
        };
        // Up to 12 ms late and up to a tenth softer, for each note and take another number. Never early: a cut on the bar
        // line keeps the attack of its first note.
        let chance = |of: usize| ((7 * n + 11 * take + 5 * of) % 13) as f64 / 12.0;
        let from = (at * BEAT_SECONDS + 0.012 * chance(1)) * f64::from(RATE);
        let long = (0.94 * beats) * BEAT_SECONDS;
        let hz = TUNED[take] * hz(key);
        for i in 0..(long * f64::from(RATE)) as usize {
            let time = i as f64 / f64::from(RATE);
            let Some(x) = out.get_mut(from as usize + i) else {
                break;
            };
            let loud = (time / 0.006).min((long - time) / 0.05).clamp(0.0, 1.0);
            let late = ((time - 0.2) / 0.3).clamp(0.0, 1.0);
            let turns = chance(2) + hz * time + 0.0011 * hz * late * sine(VIBRATO[take] * time);
            let bright = 0.35 + 0.65 * fall(7.0 * time);
            let wave = sine(turns)
                + bright
                    * (0.5 * sine(2.0 * turns) + 0.3 * sine(3.0 * turns) + 0.1 * sine(5.0 * turns));
            let level = 0.36 * (1.0 - 0.1 * chance(3)) * (0.6 + 0.4 * fall(3.0 * time));
            *x += (level * loud * wave) as f32;
        }
    }
    out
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
    let up = |steps: i32| (0..steps).fold(1.0, |ratio, _| ratio * HALF_STEP);
    let steps = i32::from(key) - 69;
    440.0 * up(steps) / up(-steps)
}
