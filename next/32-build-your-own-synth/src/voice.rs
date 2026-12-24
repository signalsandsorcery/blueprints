//! One voice: what one note sounds like. This is the part to change.
//!
//! ```text
//!  oscillator ──┐
//!               ├──► filter ──► × envelope ──► out
//!  noise ───────┘      ▲             │
//!                      └── envelope ─┘   (the envelope also opens the filter)
//!  LFO ──► pitch (vibrato) and cutoff
//! ```
//!
//! [`TABLE`] lists the controls. The frame hands [`MyVoice::tick`] their present values at every sample, already
//! smoothed, so the voice reads them and never thinks about clicks.

use cantrips_synth::{
    Envelope, Filter, Lfo, LfoShape, Noise, Oscillator, Param, Playing, Shape, Unit, Voice, ratio,
};

/// The oscillator's shape: sine, triangle, saw or pulse, and a mix on the way from one to the next.
pub const SHAPE: usize = 0;
/// How much of a pulse's cycle is high.
pub const WIDTH: usize = 1;
/// How much noise is added to the oscillator.
pub const NOISE: usize = 2;
/// The filter's cutoff in Hz.
pub const CUTOFF: usize = 3;
/// The filter's resonance: how much it lifts what is at the cutoff.
pub const RESONANCE: usize = 4;
/// The filter's kind: low, band or high pass.
pub const KIND: usize = 5;
/// How far the envelope opens the filter, in semitones above the cutoff.
pub const SWEEP: usize = 6;
/// The envelope's attack in seconds.
pub const ATTACK: usize = 7;
/// The envelope's decay in seconds.
pub const DECAY: usize = 8;
/// The envelope's sustain level.
pub const SUSTAIN: usize = 9;
/// The envelope's release in seconds.
pub const RELEASE: usize = 10;
/// The LFO's speed in Hz.
pub const LFO: usize = 11;
/// How far the LFO moves the pitch, in semitones: vibrato.
pub const VIBRATO: usize = 12;
/// How far the LFO moves the cutoff, in semitones.
pub const WOBBLE: usize = 13;
/// Many voices for chords, or one voice with glide. The engine reads this one, not the voice.
pub const VOICES: usize = 14;
/// The time the pitch takes from key to key with one voice, in seconds. The engine reads this one too.
pub const GLIDE: usize = 15;
/// The level of every note.
pub const VOLUME: usize = 16;

/// The controls: an id, a name, a range, a value to start with, and a unit. A control's number is its place here.
pub const TABLE: [Param; 17] = [
    Param::choice("shape", "Shape", &["Sine", "Triangle", "Saw", "Pulse"], 2),
    Param::linear("width", "Pulse width", 0.05, 0.95, 0.5, Unit::None),
    Param::linear("noise", "Noise", 0.0, 1.0, 0.0, Unit::None),
    Param::log("cutoff", "Cutoff", 20.0, 20_000.0, 900.0, Unit::Hertz),
    Param::log("resonance", "Resonance", 0.5, 20.0, 2.0, Unit::None),
    Param::choice("kind", "Filter", &["Low", "Band", "High"], 0),
    Param::linear("sweep", "Filter sweep", 0.0, 72.0, 30.0, Unit::Semitones),
    Param::log("attack", "Attack", 0.001, 5.0, 0.004, Unit::Seconds),
    Param::log("decay", "Decay", 0.005, 5.0, 0.35, Unit::Seconds),
    Param::linear("sustain", "Sustain", 0.0, 1.0, 0.45, Unit::None),
    Param::log("release", "Release", 0.005, 5.0, 0.25, Unit::Seconds),
    Param::log("lfo", "LFO speed", 0.1, 20.0, 5.5, Unit::Hertz),
    Param::linear("vibrato", "LFO to pitch", 0.0, 1.0, 0.0, Unit::Semitones),
    Param::linear("wobble", "LFO to cutoff", 0.0, 24.0, 0.0, Unit::Semitones),
    Param::choice("voices", "Voices", &["Many", "One"], 0),
    Param::linear("glide", "Glide", 0.0, 1.0, 0.08, Unit::Seconds),
    Param::linear("volume", "Volume", 0.0, 1.0, 0.3, Unit::None),
];

/// The value every control starts with, in the table's order.
pub fn defaults() -> [f32; TABLE.len()] {
    TABLE.map(|control| control.default)
}

/// One note's worth of sound: five parts of the kit.
#[derive(Debug)]
pub struct MyVoice {
    osc: Oscillator,
    noise: Noise,
    filter: Filter,
    env: Envelope,
    lfo: Lfo,
}

impl MyVoice {
    /// A silent voice for a sample rate. `number` is the seed of its noise, so that no two voices hiss alike.
    pub fn new(rate: u32, number: usize) -> MyVoice {
        MyVoice {
            osc: Oscillator::new(rate, Shape::Saw),
            noise: Noise::new(number as u32),
            filter: Filter::new(rate),
            env: Envelope::new(rate),
            lfo: Lfo::new(rate, LfoShape::Sine),
        }
    }
}

impl Voice for MyVoice {
    fn start(&mut self, _note: &Playing) {
        if self.env.is_idle() {
            self.lfo.reset(); // from silence: the notes of a chord sway together
        }
        self.env.gate(true); // key down
    }

    fn release(&mut self) {
        self.env.gate(false); // key up
    }

    fn tick(&mut self, note: &Playing, c: &[f32]) -> [f32; 2] {
        // The settings. Each call costs a comparison while its values stay as they are.
        self.osc.set_blend(c[SHAPE]);
        self.osc.set_width(c[WIDTH]);
        self.filter.set_blend(c[KIND]);
        self.env.set(c[ATTACK], c[DECAY], c[SUSTAIN], c[RELEASE]);

        // What moves: the envelope, and the LFO from -1 to 1.
        let level = self.env.tick();
        let sway = self.lfo.tick(c[LFO]);
        // Vibrato: the LFO bends the pitch. The envelope and the LFO move the cutoff, counted in semitones.
        let pitch = note.hz * ratio(c[VIBRATO] * sway);
        let cutoff = c[CUTOFF] * ratio(c[SWEEP] * level + c[WOBBLE] * sway);
        self.filter.set(cutoff, c[RESONANCE]);

        // The sound: oscillator and noise, through the filter, as loud as the envelope says.
        let raw = self.osc.tick(pitch) + c[NOISE] * self.noise.tick();
        let out = self.filter.tick(raw) * level * note.velocity * c[VOLUME];
        [out, out] // left and right
    }

    fn level(&self) -> f32 {
        self.env.level()
    }

    fn is_silent(&self) -> bool {
        self.env.is_idle()
    }

    fn reset(&mut self) {
        // The frame took this voice for another note before its release had ended.
        self.env.reset();
        self.filter.reset();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_table_and_its_numbers_agree() {
        let ids = [
            (SHAPE, "shape"),
            (WIDTH, "width"),
            (NOISE, "noise"),
            (CUTOFF, "cutoff"),
            (RESONANCE, "resonance"),
            (KIND, "kind"),
            (SWEEP, "sweep"),
            (ATTACK, "attack"),
            (DECAY, "decay"),
            (SUSTAIN, "sustain"),
            (RELEASE, "release"),
            (LFO, "lfo"),
            (VIBRATO, "vibrato"),
            (WOBBLE, "wobble"),
            (VOICES, "voices"),
            (GLIDE, "glide"),
            (VOLUME, "volume"),
        ];
        assert_eq!(ids.len(), TABLE.len());
        for (number, id) in ids {
            assert_eq!(TABLE[number].id, id);
        }
        for control in TABLE {
            assert!(control.min < control.max, "{}", control.id);
            assert!(
                (control.min..=control.max).contains(&control.default),
                "{}",
                control.id
            );
        }
    }

    #[test]
    fn a_voice_sounds_and_falls_silent() {
        let rate = 48_000;
        let controls = defaults();
        let note = Playing {
            key: 57.0,
            pitch: 57.0,
            hz: 220.0,
            velocity: 1.0,
        };
        let mut voice = MyVoice::new(rate, 0);
        assert!(voice.is_silent());
        voice.start(&note);
        let held: Vec<f32> = (0..4_800)
            .map(|_| voice.tick(&note, &controls)[0])
            .collect();
        assert!(held.iter().any(|x| x.abs() > 0.05) && held.iter().all(|x| x.abs() < 1.0));
        assert!(voice.level() > 0.4 && !voice.is_silent());
        voice.release();
        let tail: Vec<f32> = (0..48_000)
            .map(|_| voice.tick(&note, &controls)[0])
            .collect();
        assert!(voice.is_silent() && tail[47_999] == 0.0);
        // Taken away in the middle of a note, it is silent at once.
        voice.start(&note);
        voice.tick(&note, &controls);
        voice.reset();
        assert!(voice.is_silent() && voice.level() == 0.0);
    }
}
