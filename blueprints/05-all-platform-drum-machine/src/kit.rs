//! The sounds: eight samples for each of the eight pads, and a synthesized one.
//!
//! **The samples** are WAV files in `samples/`, built into the program and read by `scriptorium-codec`. They are at
//! 48 kHz. On a device with another rate the `cantrips` sampler resamples them while it plays.
//!
//! **The synthesized sounds** are made when the engine is built, at the device's sample rate. Only `+ − × ÷` and `floor` are used (no system `sin` or `exp`), so the samples are meant to be the
//! same numbers on every platform. Each sound is mono, ends on an exact zero and has a fixed peak.

use std::sync::{Arc, OnceLock};

use cantrips::sampler::{Note, VelocityCurve, WithRate};

/// How many pads the machine has.
pub const PADS: usize = 8;

/// The key of pad 0. Pad `n` plays key `BASE_KEY + n` (the General MIDI drum keys start here).
pub const BASE_KEY: u8 = 36;

/// The choke group of the two hi-hats: starting one fades the other out.
pub const HAT_GROUP: u8 = 1;

/// What a pad is.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PadInfo {
    /// The name typed in commands and shown in the grid.
    pub name: &'static str,
    /// Its choke group, if any.
    pub choke: Option<u8>,
    /// The length of its synthesized sound in seconds.
    pub seconds: f64,
    /// The largest sample magnitude of its synthesized sound at full velocity.
    pub peak: f32,
}

/// The pads, in order.
pub const PAD_INFO: [PadInfo; PADS] = [
    PadInfo {
        name: "kick",
        choke: None,
        seconds: 0.35,
        peak: 0.50,
    },
    PadInfo {
        name: "snare",
        choke: None,
        seconds: 0.22,
        peak: 0.30,
    },
    PadInfo {
        name: "hat",
        choke: Some(HAT_GROUP),
        seconds: 0.04,
        peak: 0.14,
    },
    PadInfo {
        name: "open",
        choke: Some(HAT_GROUP),
        seconds: 0.40,
        peak: 0.14,
    },
    PadInfo {
        name: "clap",
        choke: None,
        seconds: 0.20,
        peak: 0.24,
    },
    PadInfo {
        name: "lotom",
        choke: None,
        seconds: 0.30,
        peak: 0.30,
    },
    PadInfo {
        name: "hitom",
        choke: None,
        seconds: 0.25,
        peak: 0.28,
    },
    PadInfo {
        name: "rim",
        choke: None,
        seconds: 0.05,
        peak: 0.22,
    },
];

/// How many samples each pad can choose from. They are numbered from 1.
pub const SAMPLES: usize = 8;

/// The number of a pad's synthesized sound.
pub const SYNTH: u8 = 0;

/// Which sound each pad plays: a sample's number, or [`SYNTH`].
pub type Sounds = [u8; PADS];

/// The named kits. The first is the one the machine starts with.
pub const KITS: [(&str, Sounds); 4] = [
    ("acoustic", [1; PADS]),
    ("electronic", [2; PADS]),
    ("trap", [3; PADS]),
    ("synth", [SYNTH; PADS]),
];

/// The kit with this name. `trap` was called `hiphop` before there was a style of that name, and still answers to it.
pub fn kit_named(name: &str) -> Option<Sounds> {
    let name = if name == "hiphop" { "trap" } else { name };
    KITS.iter().find(|(n, _)| *n == name).map(|(_, s)| *s)
}

/// A sound as the sampler plays it. Cloning it copies a handle, not the samples.
pub type Sound = WithRate<Arc<[f32]>>;

/// The WAV files of one pad, in order.
macro_rules! samples {
    ($pad:literal) => {
        samples!($pad, "1", "2", "3", "4", "5", "6", "7", "8")
    };
    ($pad:literal, $($number:literal),+) => {
        [$(include_bytes!(concat!("../samples/", $pad, "-", $number, ".wav"))),+]
    };
}

static FILES: [[&[u8]; SAMPLES]; PADS] = [
    samples!("kick"),
    samples!("snare"),
    samples!("hat"),
    samples!("open"),
    samples!("clap"),
    samples!("lotom"),
    samples!("hitom"),
    samples!("rim"),
];

/// Every sample, decoded once for the whole program.
fn samples() -> Result<&'static [Vec<Sound>], String> {
    static DECODED: OnceLock<Result<Vec<Vec<Sound>>, String>> = OnceLock::new();
    let decoded = DECODED.get_or_init(|| {
        let pad = |files: &[&[u8]; SAMPLES]| files.iter().map(|file| decode(file)).collect();
        FILES.iter().map(pad).collect()
    });
    decoded.as_deref().map_err(String::clone)
}

/// Read a WAV file. One channel is kept: a drum is one sound in the middle.
fn decode(file: &[u8]) -> Result<Sound, String> {
    let audio = scriptorium_codec::decode(file, 1).map_err(|e| format!("a sample: {e:?}"))?;
    Ok(WithRate {
        source: audio.channel(0).into(),
        rate: audio.header.format.sample_rate,
    })
}

/// The pad with this name.
pub fn pad_named(name: &str) -> Option<usize> {
    PAD_INFO.iter().position(|p| p.name == name)
}

/// The linear gain the sampler applies for a sequencer velocity (0 to 65 535, on the sampler's square curve).
///
/// Full velocity gives exactly 1, which the sampler plays as a bit-for-bit copy of the sound.
pub fn velocity_gain(velocity: u16) -> f32 {
    VelocityCurve::Square.gain(sampler_velocity(velocity))
}

fn sampler_velocity(velocity: u16) -> f32 {
    f32::from(velocity) / 65_535.0
}

/// Every pad's sounds, and which of them it plays.
#[derive(Clone, Debug)]
pub struct Kit {
    /// `sounds[pad][number]`, the synthesized one first.
    sounds: Vec<Vec<Sound>>,
    on: Sounds,
}

impl Kit {
    /// Read the samples and synthesize the rest at `rate` Hz. This allocates; do it before audio starts.
    pub fn new(rate: u32) -> Result<Kit, String> {
        let rate = rate.max(8_000);
        let sounds = samples()?.iter().enumerate().map(|(pad, samples)| {
            let synth = WithRate {
                source: synth_pad(pad, rate),
                rate: f64::from(rate),
            };
            std::iter::once(synth)
                .chain(samples.iter().cloned())
                .collect()
        });
        Ok(Kit {
            sounds: sounds.collect(),
            on: KITS[0].1,
        })
    }

    /// Choose which sound each pad plays from its next hit on. A sound that is ringing goes on: the voice has its own
    /// handle to it. Nothing is loaded or freed, so this is safe on the audio thread.
    pub fn choose(&mut self, sounds: Sounds) {
        self.on = sounds;
    }

    /// Which sound a pad plays.
    pub fn chosen(&self, pad: usize) -> u8 {
        self.on[pad % PADS]
    }

    /// A handle to the sound a pad plays. Cloning the handle never allocates, and dropping it never frees while the
    /// kit lives, so both are safe on the audio thread.
    pub fn sound(&self, pad: usize) -> Sound {
        self.numbered(pad, self.chosen(pad)).clone()
    }

    /// The samples of one of a pad's sounds, at that sound's own rate.
    pub fn samples(&self, pad: usize, number: u8) -> &[f32] {
        &self.numbered(pad, number).source
    }

    fn numbered(&self, pad: usize, number: u8) -> &Sound {
        &self.sounds[pad % PADS][usize::from(number) % (SAMPLES + 1)]
    }

    /// How the sampler is asked to play a pad: at its own pitch, as a one-shot, in its choke group.
    pub fn note(&self, pad: usize, velocity: u16) -> Note {
        Note {
            velocity: sampler_velocity(velocity),
            choke: PAD_INFO[pad % PADS].choke,
            one_shot: true,
            ..Note::DEFAULT
        }
    }
}

/// A small deterministic noise source (xorshift).
struct Noise(u32);

impl Noise {
    fn next(&mut self) -> f64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 17;
        self.0 ^= self.0 << 5;
        f64::from(self.0) / 2_147_483_648.0 - 1.0
    }
}

/// A sine from plain arithmetic: `phase` counts whole turns. Within 0.1 % of the true sine.
fn sine(phase: f64) -> f64 {
    let turn = phase - phase.floor();
    let x = 2.0 * turn - 1.0;
    let y = 4.0 * x * (1.0 - x.abs());
    -(0.225 * (y * y.abs() - y) + y)
}

/// A decay from 1 towards 0 that falls about as fast as `exp(−t / tau)` at first, from plain arithmetic.
fn decay(t: f64, tau: f64) -> f64 {
    if t <= 0.0 {
        return 1.0;
    }
    let u = 1.0 + t / (4.0 * tau);
    1.0 / (u * u * u * u)
}

/// A sine oscillator whose frequency may change from sample to sample.
struct Osc {
    phase: f64,
}

impl Osc {
    fn step(&mut self, hz: f64, dt: f64) -> f64 {
        let out = sine(self.phase);
        self.phase += hz * dt;
        out
    }
}

fn synth_pad(pad: usize, rate: u32) -> Arc<[f32]> {
    let info = PAD_INFO[pad];
    let dt = 1.0 / f64::from(rate);
    let frames = (info.seconds * f64::from(rate)) as usize;
    let mut noise = Noise(0x9e37_79b9 ^ (pad as u32 + 1).wrapping_mul(0x85eb_ca6b));
    let mut osc = Osc { phase: 0.0 };
    let mut second = Osc { phase: 0.0 };
    let mut last_noise = 0.0;
    let mut raw: Vec<f64> = Vec::with_capacity(frames);
    for i in 0..frames {
        let t = i as f64 * dt;
        // White noise, and the same noise with its low end removed (the difference of neighbours).
        let white = noise.next();
        let bright = 0.5 * (white - last_noise);
        last_noise = white;
        let sample = match pad {
            // Kick: a sine that drops from 155 Hz to 45 Hz.
            0 => osc.step(45.0 + 110.0 * decay(t, 0.03), dt) * decay(t, 0.09),
            // Snare: a short tone under a burst of noise.
            1 => 0.5 * osc.step(185.0, dt) * decay(t, 0.05) + white * decay(t, 0.045),
            // Closed hat: bright noise, very short.
            2 => bright * decay(t, 0.008),
            // Open hat: the same noise, ringing on.
            3 => bright * decay(t, 0.09),
            // Clap: three quick bursts, then a tail.
            4 => {
                let bursts = decay(t, 0.004)
                    + decay(t - 0.012, 0.004) * on(t, 0.012)
                    + decay(t - 0.024, 0.05) * on(t, 0.024);
                bright * bursts
            }
            // Low tom and high tom: short falling sines.
            5 => osc.step(80.0 + 45.0 * decay(t, 0.05), dt) * decay(t, 0.08),
            6 => osc.step(125.0 + 70.0 * decay(t, 0.05), dt) * decay(t, 0.07),
            // Rim: two high tones and a click of noise.
            _ => {
                (osc.step(1_700.0, dt) + 0.6 * second.step(2_320.0, dt)) * decay(t, 0.006)
                    + 0.3 * white * decay(t, 0.001)
            }
        };
        raw.push(sample);
    }
    finish(&mut raw, rate, info.peak)
}

/// 1 from time `start` on, 0 before it.
fn on(t: f64, start: f64) -> f64 {
    if t >= start { 1.0 } else { 0.0 }
}

/// Fade the last 5 ms to an exact zero, scale to the wanted peak, and convert.
fn finish(raw: &mut [f64], rate: u32, peak: f32) -> Arc<[f32]> {
    let frames = raw.len();
    let fade = ((f64::from(rate) * 0.005) as usize).clamp(1, frames.max(1));
    for (k, sample) in raw.iter_mut().rev().take(fade).enumerate() {
        *sample *= k as f64 / fade as f64;
    }
    let largest = raw.iter().fold(0.0f64, |m, s| m.max(s.abs()));
    let scale = if largest > 0.0 {
        f64::from(peak) / largest
    } else {
        0.0
    };
    raw.iter().map(|s| (s * scale) as f32).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_synthesized_sound_has_its_length_its_peak_and_an_exact_zero_at_the_end() {
        let kit = Kit::new(48_000).unwrap();
        for (pad, info) in PAD_INFO.iter().enumerate() {
            let s = kit.samples(pad, SYNTH);
            assert_eq!(s.len(), (info.seconds * 48_000.0) as usize, "{}", info.name);
            let peak = s.iter().fold(0.0f32, |m, x| m.max(x.abs()));
            assert!(
                (peak - info.peak).abs() < 1e-6,
                "{}: peak {peak}",
                info.name
            );
            assert_eq!(*s.last().unwrap(), 0.0, "{}", info.name);
            assert!(s.iter().all(|x| x.is_finite()), "{}", info.name);
        }
    }

    #[test]
    fn the_synthesized_kit_is_the_same_every_time() {
        let (a, b) = (Kit::new(44_100).unwrap(), Kit::new(44_100).unwrap());
        for pad in 0..PADS {
            assert_eq!(a.samples(pad, SYNTH), b.samples(pad, SYNTH));
        }
    }

    #[test]
    fn every_sample_starts_at_once_ends_on_zero_and_leaves_room() {
        let kit = Kit::new(48_000).unwrap();
        let peak = |s: &[f32]| s.iter().fold(0.0f32, |m, x| m.max(x.abs()));
        for (pad, info) in PAD_INFO.iter().enumerate() {
            for number in 1..=SAMPLES as u8 {
                let name = format!("{}-{number}", info.name);
                let sound = kit.numbered(pad, number);
                assert_eq!(sound.rate, 48_000.0, "{name}");
                let s = kit.samples(pad, number);
                assert!((1_000..=28_800).contains(&s.len()), "{name}: {}", s.len());
                assert!(s[0].abs() < 1e-3 && s.last() == Some(&0.0), "{name}");
                let loudest = peak(s);
                assert!((0.03..0.65).contains(&loudest), "{name}: {loudest}");
                // A tenth of the loudest sample is reached within 2 ms.
                assert!(peak(&s[..96]) > 0.1 * loudest, "{name}");
                // The last millisecond is a fade, not a cut.
                assert!(peak(&s[s.len() - 48..]) < 0.02 * loudest, "{name}");
            }
        }
    }

    #[test]
    fn a_kit_is_chosen_by_name_and_every_sound_is_different() {
        assert_eq!(kit_named("electronic"), Some([2; PADS]));
        assert_eq!(kit_named("hiphop"), kit_named("trap"));
        assert_eq!(kit_named("jazz"), None);
        let mut kit = Kit::new(48_000).unwrap();
        for pad in 0..PADS {
            for a in 0..=SAMPLES as u8 {
                for b in 0..a {
                    assert_ne!(kit.samples(pad, a), kit.samples(pad, b), "{pad}: {a}, {b}");
                }
            }
        }
        kit.choose(KITS[2].1);
        assert_eq!(&*kit.sound(1).source, kit.samples(1, 3));
    }

    #[test]
    fn the_sine_is_close_to_the_real_one() {
        for i in 0..1000 {
            let phase = f64::from(i) / 1000.0 * 3.0;
            let real = (phase * std::f64::consts::TAU).sin();
            assert!((sine(phase) - real).abs() < 2e-3, "at {phase}");
        }
    }

    #[test]
    fn full_velocity_is_a_gain_of_exactly_one() {
        assert_eq!(velocity_gain(u16::MAX), 1.0);
        assert_eq!(velocity_gain(0), 0.0);
        let half = velocity_gain(crate::pattern::Step::On.velocity());
        assert!((half - 0.5).abs() < 1e-3, "{half}");
    }

    #[test]
    fn pads_have_names_and_the_hats_share_a_group() {
        assert_eq!(pad_named("kick"), Some(0));
        assert_eq!(pad_named("rim"), Some(7));
        assert_eq!(pad_named("cowbell"), None);
        assert_eq!(PAD_INFO[2].choke, PAD_INFO[3].choke);
        let kit = Kit::new(48_000).unwrap();
        let note = kit.note(3, u16::MAX);
        assert!(note.one_shot);
        assert_eq!(note.choke, Some(HAT_GROUP));
    }
}
