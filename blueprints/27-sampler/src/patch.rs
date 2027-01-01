//! How a sound is played: from where to where, which part repeats, how it is tuned, and how it fades.
//!
//! ```text
//!  start          loop start             loop end        end
//!    ├───────────────┼──────────────────────┤ ─ ─ ─ ─ ─ ─ ┤
//!              ▒▒▒▒▒▒                 ▒▒▒▒▒▒               the frames before the two loop points are
//!              crossfade              crossfade            faded into each other
//! ```
//!
//! A [`Patch`] becomes a `cantrips` [`Note`] for each key. The sampler does the rest: the pitch, the loop and the fades.
//!
//! **Why a loop clicks, and why this one does not.** At the end of the loop the sound jumps back. If the wave stands
//! somewhere else there, you hear the jump. [`Patch::find_loop`] moves the end to where the wave before it looks most like
//! the wave before the beginning, and the crossfade takes care of what is left.

use cantrips::sampler::{CrossfadeShape, Envelope, Loop, LoopMode, Note, Region, Source};

use crate::sound::Sound;

/// The shortest sound, and the shortest loop, in frames.
pub const SHORTEST: usize = 64;
/// How far [`Patch::find_loop`] moves the end of the loop at most: far enough for a wave of 34 hertz.
const SEARCH_MS: usize = 30;
/// How much of the wave it compares, in frames.
const WINDOW: usize = 1_024;
/// Numbers in [`Patch::numbers`].
pub const NUMBERS: usize = 10;

/// How a sound is played. All places are frames of the sound.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Patch {
    /// The key on which the sound has its own pitch.
    pub root: f64,
    /// Fine tuning in hundredths of a half step.
    pub cents: f64,
    /// The first frame.
    pub start: usize,
    /// The frame after the last one.
    pub end: usize,
    /// Whether a part repeats while the key is held.
    pub looping: bool,
    /// The first frame of that part.
    pub loop_start: usize,
    /// The frame after its last one.
    pub loop_end: usize,
    /// How many frames before the two loop points fade into each other.
    pub crossfade: usize,
    /// How long the sound takes to reach its level.
    pub attack_ms: f64,
    /// How long it takes to fall away once the key is let go.
    pub release_ms: f64,
    /// Whether the wave looks the same before both loop points. [`Patch::settled`] works it out, whatever is set here.
    pub alike: bool,
}

impl Patch {
    /// The whole sound, with middle C as its own key and no loop yet. The loop points are where a loop often works: in the
    /// second half, before the sound dies away.
    pub fn whole(sound: &Sound) -> Patch {
        let frames = sound.frames();
        Patch {
            root: 60.0,
            cents: 0.0,
            start: 0,
            end: frames,
            looping: false,
            loop_start: frames / 2,
            loop_end: frames * 9 / 10,
            crossfade: sound.hertz() as usize / 50,
            attack_ms: 0.0,
            release_ms: 120.0,
            alike: false,
        }
        .settled(sound)
    }

    /// The same with every value brought to where the sound has something: the loop inside of what is played, and the
    /// crossfade inside of the loop.
    #[must_use]
    pub fn settled(self, sound: &Sound) -> Patch {
        let frames = sound.frames();
        // Within these two, whatever the order of the bounds.
        let within = |x: usize, least: usize, most: usize| x.max(least).min(most.max(least));
        let least = SHORTEST.min(frames);
        let start = within(self.start, 0, frames - least);
        let end = within(self.end, start + least, frames);
        let loop_start = within(self.loop_start, start, end - least);
        let loop_end = within(self.loop_end, loop_start + least, end);
        let crossfade = self
            .crossfade
            .min(loop_end - loop_start)
            .min(loop_start - start);
        Patch {
            root: self.root.clamp(0.0, 127.0),
            cents: self.cents.clamp(-100.0, 100.0),
            start,
            end,
            loop_start,
            loop_end,
            crossfade,
            attack_ms: self.attack_ms.clamp(0.0, 10_000.0),
            release_ms: self.release_ms.clamp(0.0, 10_000.0),
            alike: likeness(sound, loop_start, loop_end, crossfade.max(SHORTEST)) > 0.5,
            ..self
        }
    }

    /// The same with the end of the loop where the wave before it looks most like the wave before the beginning, at most
    /// 30 ms away.
    #[must_use]
    pub fn find_loop(self, sound: &Sound) -> Patch {
        let patch = self.settled(sound);
        let far = SEARCH_MS * sound.hertz() as usize / 1000;
        let from = patch
            .loop_end
            .saturating_sub(far)
            .max(patch.loop_start + SHORTEST);
        let to = (patch.loop_end + far).min(patch.end);
        // A little is taken off for the way, so that of two that are the same the near one is taken.
        let score = |end: usize| {
            let way = end.abs_diff(patch.loop_end) as f64 / far.max(1) as f64;
            likeness(sound, patch.loop_start, end, WINDOW) - 0.001 * way
        };
        let best = (from..=to).max_by(|a, b| score(*a).total_cmp(&score(*b)));
        Patch {
            loop_end: best.unwrap_or(patch.loop_end),
            ..patch
        }
        .settled(sound)
    }

    /// What the sampler is told for a key. `velocity` is 0 to 1.
    pub fn note(&self, key: u8, velocity: f32) -> Note {
        let looping = Loop {
            start: self.loop_start,
            end: self.loop_end,
            crossfade: self.crossfade,
            // Two waves that are the same add up to that wave on straight lines. Two that are not would be too quiet in the
            // middle.
            shape: if self.alike {
                CrossfadeShape::EqualGain
            } else {
                CrossfadeShape::EqualPower
            },
            mode: LoopMode::Always,
        };
        Note {
            key: f32::from(key),
            root_key: self.root as f32,
            cents: self.cents as f32,
            velocity,
            region: Region {
                start: self.start,
                end: Some(self.end),
            },
            envelope: Envelope {
                attack_ms: self.attack_ms as f32,
                release_ms: self.release_ms as f32,
                ..Envelope::GATE
            },
            looping: self.looping.then_some(looping),
            ..Note::DEFAULT
        }
    }

    /// As plain numbers, for an engine in another memory: root, cents, start, end, whether it loops, the loop's start and
    /// end, the crossfade, attack and release.
    pub fn numbers(&self) -> [f64; NUMBERS] {
        [
            self.root,
            self.cents,
            self.start as f64,
            self.end as f64,
            f64::from(u8::from(self.looping)),
            self.loop_start as f64,
            self.loop_end as f64,
            self.crossfade as f64,
            self.attack_ms,
            self.release_ms,
        ]
    }

    /// The other way, for this sound.
    pub fn from_numbers(n: &[f64; NUMBERS], sound: &Sound) -> Patch {
        Patch {
            root: n[0],
            cents: n[1],
            start: n[2] as usize,
            end: n[3] as usize,
            looping: n[4] != 0.0,
            loop_start: n[5] as usize,
            loop_end: n[6] as usize,
            crossfade: n[7] as usize,
            attack_ms: n[8],
            release_ms: n[9],
            alike: false,
        }
        .settled(sound)
    }
}

/// How much the wave before frame `a` looks like the wave before frame `b`: 1 if it is the same, 0 if they have nothing in
/// common, and less than 0 if one is the other turned upside down.
fn likeness(sound: &Sound, a: usize, b: usize, window: usize) -> f64 {
    let window = window.min(a).min(b);
    let (mut both, mut each) = (0.0, 0.0);
    for channel in sound.samples() {
        let before = |at: usize| channel.get(at - window..at).unwrap_or_default();
        for (x, y) in before(a).iter().zip(before(b)) {
            let (x, y) = (f64::from(*x), f64::from(*y));
            both += 2.0 * x * y;
            each += x * x + y * y;
        }
    }
    if each > 0.0 { both / each } else { 1.0 }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A tone of 100 frames a wave.
    fn tone(frames: usize) -> Sound {
        let wave = |n: usize| (std::f64::consts::TAU * n as f64 / 100.0).sin() as f32;
        let samples: Vec<f32> = (0..frames).map(wave).collect();
        let mut sound = Sound::with_room(48_000, 1, frames);
        sound.push([&samples, &samples]);
        sound
    }

    #[test]
    fn a_loop_is_moved_to_the_next_whole_wave() {
        let sound = tone(48_000);
        for off in [0, 1, 37, 49, 51, 99] {
            let patch = Patch {
                looping: true,
                loop_start: 10_000,
                loop_end: 30_000 + off,
                ..Patch::whole(&sound)
            };
            let found = patch.find_loop(&sound);
            let nearest = if off > 50 { 30_100 } else { 30_000 };
            assert_eq!(found.loop_end, nearest, "{off}");
            assert!(found.alike);
        }
        // Half a wave off, the two are each other upside down. They must not be added on straight lines.
        let patch = Patch {
            loop_start: 10_000,
            loop_end: 30_050,
            ..Patch::whole(&sound)
        };
        assert!(!patch.settled(&sound).alike);
    }

    #[test]
    fn nonsense_is_brought_into_the_sound_and_numbers_come_back() {
        let sound = tone(1_000);
        let wild = Patch {
            root: 500.0,
            start: 5_000,
            end: 3,
            loop_start: 9_999,
            loop_end: 0,
            crossfade: usize::MAX,
            attack_ms: f64::INFINITY,
            ..Patch::whole(&sound)
        }
        .settled(&sound);
        assert_eq!((wild.start, wild.end), (936, 1_000));
        assert_eq!((wild.loop_start, wild.loop_end), (936, 1_000));
        assert_eq!((wild.crossfade, wild.root), (0, 127.0));
        assert_eq!(wild.settled(&sound), wild);
        // A sound shorter than the shortest loop is not a reason to stop.
        let tiny = Patch::whole(&tone(5)).find_loop(&tone(5));
        assert_eq!((tiny.start, tiny.end), (0, 5));

        let patch = Patch {
            looping: true,
            cents: -12.0,
            ..Patch::whole(&sound)
        }
        .settled(&sound);
        assert_eq!(Patch::from_numbers(&patch.numbers(), &sound), patch);
    }
}
