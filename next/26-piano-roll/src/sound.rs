//! What plays the notes: one small trait, and an electric piano for it, made with plain arithmetic.
//!
//! There is one tone for every six keys, and the sampler plays it for its neighbours too, a little faster or slower.
//! Only `+ − × ÷` and `floor` are used (no system `sin`), so the samples are meant to be the same numbers on every
//! platform.

use std::sync::Arc;

use cantrips::sampler::{Allocation, Envelope, Note, NoteId, NoteOn, Pool, SamplerConfig};

/// What the piano roll can play. Anything that begins and ends notes will do: another set of samples, a synthesizer.
///
/// Every function here is called on the audio thread, so none may allocate, lock or wait.
pub trait Instrument: Send {
    /// Begin a note `at` frames into the next [`Instrument::render`]. `id` is a new number each time, and `velocity` is
    /// 0 to 1. False if it could not begin, or only by cutting off another note.
    fn note_on(&mut self, id: u64, key: u8, velocity: f32, at: usize) -> bool;

    /// The key of a note was let go, `at` frames into the next [`Instrument::render`]. The note can be over already.
    fn note_off(&mut self, id: u64, at: usize);

    /// Write the next frames, over what is in the two slices. Both have the same length.
    fn render(&mut self, left: &mut [f32], right: &mut [f32]);
}

/// The electric piano: a `cantrips` sampler with the tones made here.
pub struct ElectricPiano {
    sounds: Sounds,
    pool: Pool<Arc<[f32]>>,
}

impl ElectricPiano {
    /// Notes that ring at once. Beyond that the oldest is faded out.
    const VOICES: usize = 96;

    /// Make the tones for a sample rate.
    pub fn new(rate: u32) -> ElectricPiano {
        ElectricPiano {
            sounds: Sounds::new(rate),
            pool: Pool::new(rate, ElectricPiano::VOICES, SamplerConfig::DEFAULT),
        }
    }
}

impl std::fmt::Debug for ElectricPiano {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ElectricPiano").finish_non_exhaustive()
    }
}

impl Instrument for ElectricPiano {
    fn note_on(&mut self, id: u64, key: u8, velocity: f32, at: usize) -> bool {
        let Some((sound, how)) = self.sounds.note(key, velocity) else {
            return false;
        };
        // What comes back from a note that did not begin is a handle to a sound kept here, so dropping it frees nothing.
        let begun = self.pool.note_on(NoteId(id), sound, &how, at);
        matches!(begun, Ok(NoteOn::Started(Allocation::Free)))
    }

    fn note_off(&mut self, id: u64, at: usize) {
        self.pool.note_off(NoteId(id), at);
    }

    fn render(&mut self, left: &mut [f32], right: &mut [f32]) {
        if self.pool.process(&mut [&mut *left, &mut *right]).is_err() {
            left.fill(0.0);
            right.fill(0.0);
        }
        // Every sound is kept here, so letting go of a finished note's handle frees nothing.
        self.pool.try_drain_finished(|sound| {
            drop(sound);
            Ok(())
        });
    }
}

/// Keys from one tone to the next.
const APART: u8 = 6;
/// The key of the lowest tone.
const LOWEST: u8 = 3;
/// How long the lowest tones ring, in seconds. High ones die away sooner.
const RINGS: f64 = 4.0;
/// The largest sample of a tone.
const PEAK: f64 = 0.2;

/// When a note ends it falls away over a quarter of a second.
const HOW: Note = Note {
    envelope: Envelope {
        release_ms: 250.0,
        ..Envelope::GATE
    },
    ..Note::DEFAULT
};

/// The tones at one sample rate.
#[derive(Clone, Debug)]
pub struct Sounds {
    tones: Vec<(u8, Arc<[f32]>)>,
}

impl Sounds {
    /// Make them. This allocates; do it before audio starts.
    pub fn new(rate: u32) -> Sounds {
        let rate = f64::from(rate.max(8_000));
        // One more above the highest key, so that no key is further than three from its tone.
        let roots = (LOWEST..130).step_by(APART.into());
        Sounds {
            tones: roots.map(|key| (key, tone(key, rate))).collect(),
        }
    }

    /// The tone for a key, and how the sampler plays it. `velocity` is 0 to 1. Cloning the handle never allocates.
    pub fn note(&self, key: u8, velocity: f32) -> Option<(Arc<[f32]>, Note)> {
        // The nearest tone: at most three keys away.
        let at = usize::from((key.saturating_sub(LOWEST) + APART / 2) / APART);
        let (root, sound) = self.tones.get(at.min(self.tones.len() - 1))?;
        let how = Note {
            key: f32::from(key),
            root_key: f32::from(*root),
            velocity,
            ..HOW
        };
        Some((Arc::clone(sound), how))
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
    let up = (69..key).fold(440.0, |hz, _| hz * HALF_STEP);
    (key..69).fold(up, |hz, _| hz / HALF_STEP)
}

fn tone(key: u8, rate: f64) -> Arc<[f32]> {
    // Each overtone's number, level and how fast it dies away. The high ones are the strike, the first is the tone.
    const OVERTONES: [(f64, f64, f64); 5] = [
        (1.0, 1.0, 1.1),
        (2.0, 0.42, 2.4),
        (3.0, 0.16, 5.0),
        (4.0, 0.12, 9.0),
        (7.0, 0.09, 26.0),
    ];
    // Twice as fast for every two octaves up from middle C, and never slower than there.
    let faster = (60..key).fold(1.0, |faster, _| faster * 1.029_302_236_643_492);
    let turns = hz(key) / rate;
    let frames = (RINGS / faster * rate) as usize;
    let mut out = vec![0.0f64; frames];
    for (number, level, falls) in OVERTONES {
        // What the sampler plays three keys higher must still fit below half the sample rate.
        if turns * number > 0.4 {
            continue;
        }
        let step = 1.0 - falls * faster / rate;
        let mut level = level;
        for (i, o) in out.iter_mut().enumerate() {
            *o += level * sine(turns * number * i as f64);
            level *= step;
        }
    }
    let (rise, fall) = (0.002 * rate, 0.3 / faster * rate);
    let last = frames - 1;
    for (i, o) in out.iter_mut().enumerate() {
        *o *= (i as f64 / rise).min(1.0) * ((last - i) as f64 / fall).min(1.0);
    }
    let largest = out.iter().fold(1e-9f64, |most, x| most.max(x.abs()));
    out.iter().map(|x| (x * PEAK / largest) as f32).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_key_has_a_tone_close_by() {
        let sounds = Sounds::new(48_000);
        for key in 0..128 {
            let (sound, how) = sounds.note(key, 1.0).unwrap();
            assert!((how.key - how.root_key).abs() <= 3.0, "{key}");
            assert_eq!((sound[0], sound.last()), (0.0, Some(&0.0)), "{key}");
            assert!(sound.iter().any(|x| x.abs() > 0.1), "{key}");
        }
    }

    #[test]
    fn a_tone_has_its_pitch() {
        assert!((hz(81) - 880.0).abs() < 1e-9 && (hz(57) - 220.0).abs() < 1e-9);
        let sounds = Sounds::new(48_000);
        for (key, tone) in sounds
            .tones
            .iter()
            .filter(|(key, _)| (40..90).contains(key))
        {
            // Late in the tone only the first overtone is left. Count its rises through zero in half a second.
            let late = tone.len() / 2;
            let rises = tone[late..late + 24_000]
                .windows(2)
                .filter(|w| w[0] < 0.0 && w[1] >= 0.0)
                .count();
            assert!(
                (rises as f64 - hz(*key) / 2.0).abs() <= 1.5,
                "{key}: {rises}"
            );
        }
    }
}
