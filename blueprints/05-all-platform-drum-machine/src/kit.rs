//! The eight sounds.
//!
//! They are synthesized when the engine is built, at the device's sample rate, so the sampler plays them without
//! resampling. Only `+ − × ÷` and `floor` are used (no system `sin` or `exp`), so the samples are meant to be the
//! same numbers on every platform. Each sound is mono, ends on an exact zero and has a fixed peak.

use std::sync::Arc;

use cantrips::sampler::{Note, VelocityCurve};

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
    /// Its length in seconds.
    pub seconds: f64,
    /// Its largest sample magnitude at full velocity.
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

/// The eight sounds at one sample rate.
#[derive(Clone, Debug)]
pub struct Kit {
    rate: u32,
    sounds: [Arc<[f32]>; PADS],
}

impl Kit {
    /// Synthesize the kit at `rate` Hz. This allocates; do it before audio starts.
    pub fn synth(rate: u32) -> Kit {
        let rate = rate.max(8_000);
        Kit {
            rate,
            sounds: std::array::from_fn(|pad| synth_pad(pad, rate)),
        }
    }

    /// The sample rate the sounds were made for.
    pub fn rate(&self) -> u32 {
        self.rate
    }

    /// A handle to a pad's sound. Cloning the handle never allocates, and dropping it never frees while the kit
    /// lives, so both are safe on the audio thread.
    pub fn sound(&self, pad: usize) -> Arc<[f32]> {
        Arc::clone(&self.sounds[pad % PADS])
    }

    /// A pad's samples.
    pub fn samples(&self, pad: usize) -> &[f32] {
        &self.sounds[pad % PADS]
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
    fn every_sound_has_its_length_its_peak_and_an_exact_zero_at_the_end() {
        let kit = Kit::synth(48_000);
        for (pad, info) in PAD_INFO.iter().enumerate() {
            let s = kit.samples(pad);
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
    fn the_kit_is_the_same_every_time() {
        let (a, b) = (Kit::synth(44_100), Kit::synth(44_100));
        for pad in 0..PADS {
            assert_eq!(a.samples(pad), b.samples(pad));
        }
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
        let kit = Kit::synth(48_000);
        let note = kit.note(3, u16::MAX);
        assert!(note.one_shot);
        assert_eq!(note.choke, Some(HAT_GROUP));
    }
}
