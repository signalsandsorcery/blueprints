//! What one note sounds like: four sounds with a pitch, and a drum kit.
//!
//! A note has to sound the same wherever it is played: alone in its scene, or in the middle of the whole tune. So a voice
//! begins every note from the same state, and nothing in it is left over from the note before.

use cantrips_synth::{
    Envelope, Filter, FilterMode, Noise, Oscillator, Playing, Shape, Voice, ratio,
};

use crate::text::Sound;

/// How a sound is made: a wave and noise, through a filter, under an envelope.
#[derive(Clone, Copy)]
struct Recipe {
    shape: Shape,
    /// How far the left side is below the note and the right side above it, in semitones.
    apart: f32,
    /// A drum's tone falls from the first frequency to the second. A sound with a pitch has none.
    fall: Option<[f32; 2]>,
    /// How much of the wave and how much noise.
    mix: [f32; 2],
    mode: FilterMode,
    /// The filter's cutoff: in Hz for a drum, and else as a multiple of the note's frequency.
    cutoff: f32,
    /// How far the envelope opens the filter, in semitones.
    sweep: f32,
    /// Attack, decay, sustain and release. A drum falls at the same rate with its key down or up, so it rings however
    /// short its step is.
    envelope: [f32; 4],
    level: f32,
}

/// A sound with a pitch, before anything is changed in it.
const PLAIN: Recipe = Recipe {
    shape: Shape::Saw,
    apart: 0.0,
    fall: None,
    mix: [1.0, 0.0],
    mode: FilterMode::Low,
    cutoff: 3.0,
    sweep: 0.0,
    envelope: [0.003, 0.4, 0.4, 0.15],
    level: 0.2,
};

/// A drum of noise that rings for `ring` seconds.
const fn hiss(mode: FilterMode, cutoff: f32, ring: f32, level: f32) -> Recipe {
    Recipe {
        shape: Shape::Sine,
        fall: Some([200.0, 200.0]),
        mix: [0.0, 1.0],
        mode,
        cutoff,
        envelope: [0.0005, ring, 0.0, ring],
        level,
        ..PLAIN
    }
}

fn recipe(sound: Sound, key: u8) -> Recipe {
    match sound {
        Sound::Saw => Recipe {
            apart: 0.06,
            sweep: 24.0,
            ..PLAIN
        },
        Sound::Square => Recipe {
            shape: Shape::Pulse,
            cutoff: 6.0,
            sweep: 12.0,
            envelope: [0.002, 0.3, 0.5, 0.12],
            level: 0.14,
            ..PLAIN
        },
        Sound::Soft => Recipe {
            shape: Shape::Triangle,
            apart: 0.05,
            cutoff: 4.0,
            envelope: [0.03, 0.6, 0.7, 0.5],
            ..PLAIN
        },
        Sound::Bell => Recipe {
            shape: Shape::Sine,
            apart: 0.03,
            cutoff: 8.0,
            envelope: [0.001, 2.5, 0.0, 0.9],
            level: 0.25,
            ..PLAIN
        },
        Sound::Kit => match key {
            36 => Recipe {
                fall: Some([190.0, 48.0]),
                mix: [1.0, 0.05],
                ..hiss(FilterMode::Low, 6_000.0, 0.35, 0.6)
            },
            38 => Recipe {
                fall: Some([240.0, 180.0]),
                mix: [1.0, 0.7],
                ..hiss(FilterMode::Low, 7_000.0, 0.22, 0.35)
            },
            39 => hiss(FilterMode::Band, 1_500.0, 0.2, 0.5),
            46 => hiss(FilterMode::High, 7_500.0, 0.45, 0.2),
            _ => hiss(FilterMode::High, 8_500.0, 0.07, 0.2),
        },
    }
}

/// One note's worth of sound.
pub struct Player {
    rate: u32,
    sound: Sound,
    recipe: Recipe,
    /// Left and right: what the note's frequency is multiplied with.
    apart: [f32; 2],
    waves: [Oscillator; 2],
    filters: [Filter; 2],
    noise: Noise,
    envelope: Envelope,
}

impl Player {
    /// A silent voice.
    pub fn new(rate: u32, sound: Sound) -> Player {
        let recipe = recipe(sound, 0);
        Player {
            rate,
            sound,
            recipe,
            apart: [1.0; 2],
            waves: [recipe.shape; 2].map(|shape| Oscillator::new(rate, shape)),
            filters: [rate; 2].map(Filter::new),
            noise: Noise::new(0),
            envelope: Envelope::new(rate),
        }
    }
}

impl Voice for Player {
    fn start(&mut self, note: &Playing) {
        let key = note.key as u8;
        self.recipe = recipe(self.sound, key);
        // From nothing: the wave at the start of its cycle, the filter empty, and noise that is this key's own.
        self.reset();
        self.apart = [-self.recipe.apart, self.recipe.apart].map(ratio);
        self.waves = [self.recipe.shape; 2].map(|shape| Oscillator::new(self.rate, shape));
        self.noise = Noise::new(u32::from(key));
        for filter in &mut self.filters {
            filter.set_mode(self.recipe.mode);
        }
        let [attack, decay, sustain, release] = self.recipe.envelope;
        self.envelope.set(attack, decay, sustain, release);
        self.envelope.gate(true);
    }

    fn release(&mut self) {
        self.envelope.gate(false);
    }

    fn tick(&mut self, note: &Playing, controls: &[f32]) -> [f32; 2] {
        let recipe = &self.recipe;
        let up = self.envelope.tick();
        let fourth = up * up * up * up;
        let (hz, cutoff) = match recipe.fall {
            // The tone falls much faster than the sound, as the skin of a drum does.
            Some([from, to]) => (to + (from - to) * fourth * fourth, recipe.cutoff),
            None => (note.hz, note.hz * recipe.cutoff),
        };
        let cutoff = cutoff * ratio(recipe.sweep * up);
        let hiss = recipe.mix[1] * self.noise.tick();
        let level = up * recipe.level * note.velocity * controls[0];
        let mut out = self.apart;
        for ((side, wave), filter) in (out.iter_mut()).zip(&mut self.waves).zip(&mut self.filters) {
            filter.set(cutoff, 0.7);
            let raw = recipe.mix[0] * wave.tick(hz * *side) + hiss;
            *side = filter.tick(raw) * level;
        }
        out
    }

    fn level(&self) -> f32 {
        self.envelope.level()
    }

    fn is_silent(&self) -> bool {
        self.envelope.is_idle()
    }

    fn reset(&mut self) {
        self.envelope.reset();
        self.filters.iter_mut().for_each(Filter::reset);
    }
}
