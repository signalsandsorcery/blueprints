//! What you play: eight pads, and four sounds for them. The numbers are new and have not been judged by ear yet.
//!
//! The pads of the bass, the keys and the pad play the notes A, C, D, E and G and nothing else, so that everything you play
//! fits everything that comes round.

use cantrips_synth::{
    Envelope, Filter, FilterMode, Noise, Oscillator, Param, Playing, Shape, Unit, Voice, ratio,
};

/// How many pads there are.
pub const PADS: usize = 8;
/// The one control that the kit wants to have.
pub const TABLE: [Param; 1] = [Param::linear("volume", "Volume", 0.0, 1.0, 1.0, Unit::None)];

/// Which sound the pads have.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Sound {
    /// Eight drums.
    Drums,
    /// Low and round.
    Bass,
    /// Short and bright.
    Keys,
    /// Slow and wide.
    Strings,
}

impl Sound {
    /// All of them.
    pub const ALL: [Sound; 4] = [Sound::Drums, Sound::Bass, Sound::Keys, Sound::Strings];

    /// Its name.
    pub fn name(self) -> &'static str {
        ["Drums", "Bass", "Keys", "Strings"][self as usize]
    }

    /// The key of a pad: 60 is middle C. For the drums it is the number of the drum.
    pub fn key(self, pad: usize) -> f32 {
        // From A up, in the order of the pads.
        const NOTES: [u8; PADS] = [0, 3, 5, 7, 10, 12, 15, 17];
        let note = NOTES[pad % PADS];
        f32::from(match self {
            Sound::Drums => (pad % PADS) as u8,
            Sound::Bass => 33 + note,
            Sound::Keys => 57 + note,
            Sound::Strings => 57 + note,
        })
    }
}

/// The names of the drums, by pad.
pub const DRUMS: [&str; PADS] = [
    "Kick",
    "Snare",
    "Closed hat",
    "Open hat",
    "Clap",
    "Low tom",
    "High tom",
    "Rim",
];

/// How a drum is made: a tone that falls, and noise.
struct Drum {
    /// The tone in Hz, and how many semitones above it it begins.
    tone: f32,
    falls: f32,
    /// How loud the tone and the noise are.
    mix: [f32; 2],
    /// The noise above or around this frequency.
    noise: f32,
    /// Seconds until it has died away.
    lasts: f32,
}

const KIT: [Drum; PADS] = [
    Drum {
        tone: 48.0,
        falls: 30.0,
        mix: [0.75, 0.03],
        noise: 3_000.0,
        lasts: 0.30,
    },
    Drum {
        tone: 185.0,
        falls: 7.0,
        mix: [0.35, 0.5],
        noise: 1_800.0,
        lasts: 0.19,
    },
    Drum {
        tone: 0.0,
        falls: 0.0,
        mix: [0.0, 0.3],
        noise: 8_000.0,
        lasts: 0.05,
    },
    Drum {
        tone: 0.0,
        falls: 0.0,
        mix: [0.0, 0.3],
        noise: 7_000.0,
        lasts: 0.30,
    },
    Drum {
        tone: 0.0,
        falls: 0.0,
        mix: [0.0, 0.6],
        noise: 1_200.0,
        lasts: 0.16,
    },
    Drum {
        tone: 95.0,
        falls: 9.0,
        mix: [0.6, 0.04],
        noise: 1_500.0,
        lasts: 0.28,
    },
    Drum {
        tone: 150.0,
        falls: 9.0,
        mix: [0.55, 0.04],
        noise: 1_500.0,
        lasts: 0.24,
    },
    Drum {
        tone: 420.0,
        falls: 4.0,
        mix: [0.5, 0.15],
        noise: 2_500.0,
        lasts: 0.05,
    },
];

/// One note of one of the sounds.
#[derive(Debug)]
pub struct Note {
    sound: Sound,
    one: Oscillator,
    two: Oscillator,
    noise: Noise,
    filter: Filter,
    env: Envelope,
    /// How far the tone of a drum still has to fall, from 1 to 0, and by how much of itself it falls in a frame.
    way: f32,
    fall: f32,
}

impl Note {
    /// A silent voice. `number` is the seed of its noise.
    pub fn new(rate: u32, sound: Sound, number: usize) -> Note {
        let shape = match sound {
            Sound::Drums => Shape::Sine,
            Sound::Bass | Sound::Strings => Shape::Saw,
            Sound::Keys => Shape::Triangle,
        };
        let mut filter = Filter::new(rate);
        if sound == Sound::Drums {
            filter.set_mode(FilterMode::High);
        }
        Note {
            sound,
            one: Oscillator::new(rate, shape),
            two: Oscillator::new(
                rate,
                if sound == Sound::Bass {
                    Shape::Sine
                } else {
                    shape
                },
            ),
            noise: Noise::new(number as u32),
            filter,
            env: Envelope::new(rate),
            way: 0.0,
            // To the 2.7th part in 30 ms.
            fall: ratio(-17.312 / (0.03 * rate as f32)),
        }
    }
}

impl Voice for Note {
    fn start(&mut self, note: &Playing) {
        let [attack, decay, sustain, release] = match self.sound {
            Sound::Drums => {
                self.one.reset();
                self.way = 1.0;
                [0.001, KIT[note.key as usize % PADS].lasts, 0.0, 0.3]
            }
            Sound::Bass => [0.003, 0.30, 0.55, 0.09],
            Sound::Keys => [0.002, 0.70, 0.20, 0.25],
            Sound::Strings => [0.12, 0.50, 0.80, 0.60],
        };
        self.env.set(attack, decay, sustain, release);
        self.env.gate(true);
    }

    fn release(&mut self) {
        // A drum has nobody who holds it: it dies away as it would.
        if self.sound != Sound::Drums {
            self.env.gate(false);
        }
    }

    fn tick(&mut self, note: &Playing, controls: &[f32]) -> [f32; 2] {
        let level = self.env.tick();
        let loud = level * note.velocity * controls[0];
        match self.sound {
            Sound::Drums => {
                let drum = &KIT[note.key as usize % PADS];
                self.way *= self.fall;
                let tone = self.one.tick(drum.tone * ratio(drum.falls * self.way));
                self.filter.set(drum.noise, 0.8);
                let noise = self.filter.tick(self.noise.tick());
                let x = loud * (drum.mix[0] * tone + drum.mix[1] * noise);
                [x, x]
            }
            Sound::Bass => {
                self.filter.set(180.0 + 900.0 * level * level, 1.2);
                let x = 0.5 * self.one.tick(note.hz) + 0.5 * self.two.tick(note.hz);
                let x = 0.34 * loud * self.filter.tick(x);
                [x, x]
            }
            Sound::Keys => {
                self.filter.set(700.0 + 3_500.0 * level, 0.8);
                let x = 0.7 * self.one.tick(note.hz) + 0.3 * self.two.tick(2.0 * note.hz);
                let x = 0.24 * loud * self.filter.tick(x);
                [x, x]
            }
            Sound::Strings => {
                self.filter.set(1_400.0, 0.7);
                // Two saws a little apart, one more to each side.
                let (one, two) = (
                    self.one.tick(note.hz * 0.9971),
                    self.two.tick(note.hz * 1.0029),
                );
                let both = self.filter.tick(one + two);
                [
                    0.075 * loud * (both + 0.4 * one),
                    0.075 * loud * (both + 0.4 * two),
                ]
            }
        }
    }

    fn level(&self) -> f32 {
        self.env.level()
    }

    fn is_silent(&self) -> bool {
        self.env.is_idle()
            || self.sound == Sound::Drums && self.env.level() < 1e-5 && self.way < 0.5
    }

    fn reset(&mut self) {
        self.env.reset();
        self.filter.reset();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use cantrips_synth::{Instrument, NoteId};

    #[test]
    fn every_pad_of_every_sound_is_heard_and_dies_away() {
        for sound in Sound::ALL {
            for pad in 0..PADS {
                let mut all =
                    Instrument::new(48_000, &TABLE, 8, |n| Note::new(48_000, sound, n)).unwrap();
                assert!(
                    all.note_on(NoteId(1), sound.key(pad), 0.8, 0)
                        && all.note_off(NoteId(1), 9_600)
                );
                let (mut l, mut r) = (vec![0.0f32; 96_000], vec![0.0f32; 96_000]);
                all.process(&mut l, &mut r);
                let peak = |x: &[f32]| x.iter().fold(0.0f32, |most, x| most.max(x.abs()));
                let loudest = peak(&l);
                assert!((0.03..0.7).contains(&loudest), "{sound:?} {pad}: {loudest}");
                assert!(peak(&l[90_000..]) < 1e-4, "{sound:?} {pad}");
                assert_eq!(all.sounding(), 0, "{sound:?} {pad}");
            }
        }
    }
}
