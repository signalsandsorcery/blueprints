//! The instrument: one voice is written here, and the synth kit makes it an instrument.
//!
//! The sound is new and has not been judged by ear. The beat is the same instrument, played high and short.

use cantrips_synth::{
    Envelope, Filter, Instrument, InstrumentError, Oscillator, Playing, Shape, Voice,
};

/// Notes that sound at once. Beyond that the kit fades the oldest out.
pub const VOICES: usize = 16;

/// One note: a saw wave through a filter that opens with the pitch, shaped by an envelope.
#[derive(Debug)]
pub struct Tone {
    wave: Oscillator,
    filter: Filter,
    shape: Envelope,
}

impl Tone {
    fn new(rate: u32) -> Tone {
        let mut shape = Envelope::new(rate);
        // Attack, decay, the level while the key is down, and release, in seconds.
        shape.set(0.004, 0.25, 0.5, 0.15);
        Tone {
            wave: Oscillator::new(rate, Shape::Saw),
            filter: Filter::new(rate),
            shape,
        }
    }
}

impl Voice for Tone {
    fn start(&mut self, _note: &Playing) {
        self.shape.gate(true);
    }

    fn release(&mut self) {
        self.shape.gate(false);
    }

    fn tick(&mut self, note: &Playing, _controls: &[f32]) -> [f32; 2] {
        self.filter.set((note.hz * 6.0).min(12_000.0), 0.8);
        let wave = self.filter.tick(self.wave.tick(note.hz));
        let sample = wave * self.shape.tick() * note.velocity * 0.2;
        [sample, sample]
    }

    fn level(&self) -> f32 {
        self.shape.level()
    }

    fn is_silent(&self) -> bool {
        self.shape.is_idle()
    }

    fn reset(&mut self) {
        self.shape.reset();
        self.filter.reset();
    }
}

/// The instrument for a sample rate. It allocates, so make it before any sound.
pub fn instrument(rate: u32) -> Result<Instrument<Tone>, InstrumentError> {
    Instrument::new(rate, &[], VOICES, |_| Tone::new(rate))
}
