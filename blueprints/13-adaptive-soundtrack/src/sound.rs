//! Instruments made with plain arithmetic: strings, mallets, a flute, voices, brass, drums, a fire and some birds.
//!
//! Only `+ − × ÷` and `floor` are used (no system `sin`), so the files are meant to be the same on every platform. Every
//! function returns one sound, with the largest sample near 1.

/// The sample rate everything is made at.
pub const RATE: u32 = 48_000;
const HZ: f64 = RATE as f64;

/// Frames in so many seconds.
pub fn frames(seconds: f64) -> usize {
    (seconds * HZ) as usize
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
    let steps = |count: i32, by: f64| (0..count).fold(1.0, |ratio, _| ratio * by);
    if key < 69 {
        440.0 / steps(69 - key, HALF_STEP)
    } else {
        440.0 * steps(key - 69, HALF_STEP)
    }
}

/// Noise that is the same every time.
pub struct Noise(u32);

impl Noise {
    /// Another seed is other noise.
    pub fn new(seed: u32) -> Noise {
        Noise(seed)
    }

    /// The next number from −1 to 1.
    pub fn sample(&mut self) -> f64 {
        self.0 = self.0.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        f64::from(self.0 >> 16) / 32_768.0 - 1.0
    }
}

/// From 0 up to 1 in `attack` seconds, and at the end of the sound back to 0 in `release` seconds.
fn shape(i: usize, count: usize, attack: f64, release: f64) -> f64 {
    let begin = i as f64 / (attack * HZ);
    let end = (count - 1 - i) as f64 / (release * HZ);
    begin.min(end).min(1.0)
}

/// A plucked string: a burst of noise goes round in a loop as long as one wave, and loses its highest part each time.
pub fn string(key: i32, seconds: f64, bright: f64) -> Vec<f64> {
    let wave = HZ / hz(key);
    let whole = (wave - 0.1).floor() as usize;
    let part = (wave - whole as f64).min(0.9);
    let mut noise = Noise::new(0x51f1_5eed ^ key as u32);
    let mut last = 0.0;
    let count = frames(seconds);
    let mut out: Vec<f64> = Vec::with_capacity(count);
    for i in 0..count {
        let x = if i <= whole {
            last += bright * (noise.sample() - last);
            last
        } else {
            0.0
        };
        let before = |by: usize| if i >= by { out[i - by] } else { 0.0 };
        let round = (1.0 - part) * before(whole) + part * before(whole + 1);
        out.push(x + 0.996 * round);
    }
    let most = out.iter().fold(1e-9f64, |m, x| m.max(x.abs()));
    for (i, x) in out.iter_mut().enumerate() {
        *x *= shape(i, count, 0.0005, 0.08) / most;
    }
    out
}

/// A struck bar of wood or metal: overtones by number, level, and how fast each dies away (per second).
fn struck(key: i32, seconds: f64, overtones: &[(f64, f64, f64)]) -> Vec<f64> {
    let count = frames(seconds);
    let mut out = vec![0.0; count];
    for (number, level, falls) in overtones {
        let turns = hz(key) * number / HZ;
        // An overtone the rate cannot hold is left out.
        if turns >= 0.45 {
            continue;
        }
        let mut level = *level;
        for (i, x) in out.iter_mut().enumerate() {
            *x += level * sine(turns * i as f64);
            level *= 1.0 - falls / HZ;
        }
    }
    for (i, x) in out.iter_mut().enumerate() {
        *x *= shape(i, count, 0.001, 0.05);
    }
    out
}

/// A marimba.
pub fn mallet(key: i32) -> Vec<f64> {
    struck(
        key,
        0.9,
        &[(1.0, 1.0, 6.0), (4.0, 0.22, 16.0), (9.2, 0.07, 45.0)],
    )
}

/// A small bell.
pub fn bell(key: i32) -> Vec<f64> {
    struck(
        key,
        2.2,
        &[
            (1.0, 0.8, 2.0),
            (2.0, 0.2, 3.0),
            (2.76, 0.35, 4.0),
            (5.4, 0.15, 11.0),
        ],
    )
}

/// A hammer on iron.
pub fn anvil() -> Vec<f64> {
    struck(
        88,
        0.7,
        &[
            (1.0, 0.5, 7.0),
            (1.47, 0.6, 9.0),
            (2.09, 0.5, 12.0),
            (3.56, 0.3, 20.0),
        ],
    )
}

/// A flute, with a little breath in it and a vibrato that begins late.
pub fn flute(key: i32, seconds: f64) -> Vec<f64> {
    let count = frames(seconds);
    let mut noise = Noise::new(key as u32 * 77);
    let (mut phase, mut soft) = (0.0, 0.0);
    (0..count)
        .map(|i| {
            let time = i as f64 / HZ;
            let late = ((time - 0.25) / 0.4).clamp(0.0, 1.0);
            phase += hz(key) / HZ * (1.0 + 0.005 * late * sine(5.2 * time));
            soft += 0.12 * (noise.sample() - soft);
            let tone = 0.8 * sine(phase) + 0.16 * sine(2.0 * phase) + 0.05 * sine(3.0 * phase);
            (tone + 0.12 * soft) * shape(i, count, 0.05, 0.09)
        })
        .collect()
}

/// Many overtones at once. `level` says how strong the nth is, from the loudness the sound has reached (0 to 1).
fn rich(
    turns: f64,
    count: usize,
    overtones: usize,
    (attack, release): (f64, f64),
    level: impl Fn(usize, f64) -> f64,
) -> Vec<f64> {
    let mut out = vec![0.0; count];
    for number in 1..=overtones {
        let turns = turns * number as f64;
        if turns >= 0.4 {
            break;
        }
        for (i, x) in out.iter_mut().enumerate() {
            let loud = shape(i, count, attack, release);
            // A start in another place for each keeps them from adding up to one spike.
            *x += loud * level(number, loud) * sine(turns * i as f64 + 0.37 * number as f64);
        }
    }
    out
}

/// Brass: the louder, the brighter.
pub fn brass(key: i32, seconds: f64) -> Vec<f64> {
    let count = frames(seconds);
    let turns = hz(key) / HZ;
    let mut out = rich(turns, count, 9, (0.05, 0.12), |number, loud| {
        let bright = if number > 3 { loud * loud } else { 1.0 };
        0.55 * bright / number as f64
    });
    // The tone speaks first and then settles.
    for (i, x) in out.iter_mut().enumerate() {
        *x *= 0.75 + 0.25 * (1.0 - i as f64 / (0.25 * HZ)).max(0.0);
    }
    out
}

/// Short bowed strings.
pub fn bow(key: i32, seconds: f64) -> Vec<f64> {
    let count = frames(seconds);
    rich(hz(key) / HZ, count, 12, (0.012, 0.05), |number, _| {
        0.5 / number as f64
    })
}

/// A soft chord that stands in the air. Both sides are a little out of tune with each other, which makes it wide.
pub fn air(keys: &[i32], seconds: f64) -> [Vec<f64>; 2] {
    let level = |number: usize, _| 0.5 / (number * number) as f64;
    wide(keys, seconds, 4, (0.5, 0.9), level)
}

/// Voices that sing "ah".
pub fn choir(keys: &[i32], seconds: f64) -> [Vec<f64>; 2] {
    // The mouth makes some overtones stronger, wherever they fall for this key: here roughly the 2nd to the 5th.
    let level = |number: usize, _| match number {
        1 => 0.35,
        2..=3 => 0.4,
        4..=5 => 0.2,
        _ => 0.03,
    };
    wide(keys, seconds, 8, (0.18, 0.5), level)
}

fn wide(
    keys: &[i32],
    seconds: f64,
    overtones: usize,
    edges: (f64, f64),
    level: impl Fn(usize, f64) -> f64 + Copy,
) -> [Vec<f64>; 2] {
    [0.997, 1.0035].map(|tune| {
        let count = frames(seconds);
        let mut out = vec![0.0; count];
        for key in keys {
            let own = 1.0 + 0.0007 * f64::from(key % 5);
            let voice = rich(hz(*key) * tune * own / HZ, count, overtones, edges, level);
            for (x, y) in out.iter_mut().zip(voice) {
                *x += y / keys.len() as f64;
            }
        }
        out
    })
}

/// A drum whose pitch falls from `from` to `to` hertz.
pub fn drum(from: f64, to: f64, seconds: f64) -> Vec<f64> {
    let count = frames(seconds);
    let mut phase = 0.0;
    (0..count)
        .map(|i| {
            let left = 1.0 - i as f64 / count as f64;
            let fast = left * left * left * left;
            phase += (to + (from - to) * fast * fast) / HZ;
            sine(phase) * left * left * (i as f64 / (0.001 * HZ)).min(1.0)
        })
        .collect()
}

/// A burst of noise that falls. `high` keeps only its highest part, as in a cymbal or a shaker.
pub fn hiss(seconds: f64, high: bool, seed: u32) -> Vec<f64> {
    let count = frames(seconds);
    let mut noise = Noise::new(seed);
    let mut last = 0.0;
    (0..count)
        .map(|i| {
            let left = 1.0 - i as f64 / count as f64;
            let x = noise.sample();
            let y = if high { 0.5 * (x - last) } else { x };
            last = x;
            y * left * left * left * (i as f64 / (0.001 * HZ)).min(1.0)
        })
        .collect()
}

/// A snare drum: a short drum and its wires.
pub fn snare() -> Vec<f64> {
    let mut out = hiss(0.2, false, 7);
    for (x, y) in out.iter_mut().zip(drum(300.0, 180.0, 0.12)) {
        *x = 0.55 * *x + 0.6 * y;
    }
    out
}

/// Wind that rises to its end.
pub fn riser(seconds: f64) -> Vec<f64> {
    let count = frames(seconds);
    let mut noise = Noise::new(99);
    let mut soft = 0.0;
    (0..count)
        .map(|i| {
            let part = i as f64 / count as f64;
            soft += (0.02 + 0.5 * part * part) * (noise.sample() - soft);
            soft * part * part * shape(i, count, 0.01, 0.02)
        })
        .collect()
}

/// A fire: a low rustle and now and then a crack.
pub fn fire(seconds: f64) -> Vec<f64> {
    let count = frames(seconds);
    let mut noise = Noise::new(1_066);
    let (mut soft, mut crack) = (0.0, 0.0);
    (0..count)
        .map(|i| {
            let x = noise.sample();
            soft += 0.03 * (x - soft);
            // About seven cracks a second, no two equally loud.
            if noise.sample() > 0.9997 {
                crack = 0.3 + 0.7 * noise.sample().abs();
            }
            crack *= 0.994;
            (0.5 * soft + 0.8 * crack * x) * shape(i, count, 0.4, 0.4)
        })
        .collect()
}

/// A bird: `calls` short whistles whose pitch rises or falls.
pub fn bird(from: f64, to: f64, calls: usize) -> Vec<f64> {
    let (call, pause) = (frames(0.07), frames(0.05));
    let mut out = Vec::new();
    let mut phase = 0.0;
    for _ in 0..calls {
        for i in 0..call {
            let part = i as f64 / call as f64;
            phase += (from + (to - from) * part) / HZ;
            out.push(sine(phase) * 4.0 * part * (1.0 - part));
        }
        out.resize(out.len() + pause, 0.0);
    }
    out
}

/// A recording being made: one channel or two that sounds are added to.
pub struct Tape {
    channels: Vec<Vec<f64>>,
    /// The frames of one quarter note.
    quarter: f64,
}

impl Tape {
    /// An empty tape for so many quarter notes at `bpm`, and `tail` frames more for what rings on.
    pub fn new(channels: usize, bpm: f64, quarters: f64, tail: usize) -> Tape {
        let quarter = HZ * 60.0 / bpm;
        let length = (quarters * quarter) as usize + tail;
        Tape {
            channels: vec![vec![0.0; length]; channels],
            quarter,
        }
    }

    /// Add a sound at a quarter note, counted from 0.
    pub fn add(&mut self, sound: &[f64], at: f64, level: f64) {
        for side in 0..self.channels.len() {
            self.add_side(side, sound, at, level);
        }
    }

    /// Add a sound that has two sides.
    pub fn add_wide(&mut self, sound: &[Vec<f64>; 2], at: f64, level: f64) {
        for (side, sound) in sound.iter().enumerate() {
            self.add_side(side, sound, at, level);
        }
    }

    /// Add a sound to one side.
    pub fn add_side(&mut self, side: usize, sound: &[f64], at: f64, level: f64) {
        let at = (at * self.quarter) as usize;
        let Some(room) = self.channels.get_mut(side).and_then(|c| c.get_mut(at..)) else {
            return;
        };
        for (x, y) in room.iter_mut().zip(sound) {
            *x += level * y;
        }
    }

    /// All of it by this much louder, or quieter.
    pub fn louder(mut self, by: f64) -> Tape {
        for x in self.channels.iter_mut().flatten() {
            *x *= by;
        }
        self
    }

    /// The samples. The last frames fade out, and nothing is louder than 0.9.
    pub fn finish(self) -> Vec<Vec<f32>> {
        let most = self.channels.iter().flatten();
        let most = most.fold(0.9f64, |m, x| m.max(x.abs()));
        let one = |channel: Vec<f64>| {
            let count = channel.len();
            let samples = channel.into_iter().enumerate();
            samples
                .map(|(i, x)| {
                    let end = ((count - 1 - i) as f64 / (0.1 * HZ)).min(1.0);
                    (x * end * 0.9 / most) as f32
                })
                .collect()
        };
        self.channels.into_iter().map(one).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_string_is_in_tune() {
        for key in [45, 57, 69, 81] {
            let sound = string(key, 3.0, 0.5);
            // The delay at which the sound is most like itself, found between two frames by a parabola.
            let from = frames(1.0);
            let like = |back: usize| -> f64 {
                let pairs = sound[from..frames(2.0)].iter().zip(&sound[from - back..]);
                pairs.map(|(a, b)| a * b).sum()
            };
            let near = (HZ / hz(key)) as usize;
            let best = (near - 2..=near + 3).max_by(|a, b| like(*a).total_cmp(&like(*b)));
            let best = best.unwrap_or(near);
            let [a, b, c] = [like(best - 1), like(best), like(best + 1)];
            let wave = best as f64 + 0.5 * (a - c) / (a - 2.0 * b + c);
            let off = HZ / wave / hz(key);
            assert!((0.997..1.003).contains(&off), "key {key}: {off:.4}");
        }
    }

    #[test]
    fn a_sound_past_the_end_of_the_tape_is_cut_and_loud_ones_are_brought_down() {
        let mut tape = Tape::new(1, 60.0, 1.0, 0);
        tape.add(&vec![2.0; frames(3.0)], 0.5, 1.0);
        tape.add(&[1.0], 9.0, 1.0);
        let sound = tape.finish().remove(0);
        assert_eq!(sound.len(), frames(1.0));
        assert_eq!(sound.iter().fold(0.0f32, |m, x| m.max(x.abs())), 0.9);
    }
}
