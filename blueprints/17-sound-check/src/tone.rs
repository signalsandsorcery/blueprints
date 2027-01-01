//! The tone: soft, always the same, with no click at its ends.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use aethergate::{Granted, Io, Process};
use cantrips::gain::{Gain, GainConfig, MIN_DB};

/// The loudest sample of the tone, in dB below the loudest there can be. A song is about 25 dB louder.
pub const LEVEL_DB: f32 = -30.0;
/// The note A above middle C.
pub const HERTZ: f64 = 440.0;
/// How long a check takes.
pub const SECONDS: u32 = 30;
/// How long the tone takes to come and to go.
const GLIDE_MS: f32 = 200.0;
/// Frames that are made at once.
const PIECE: usize = 128;

/// Turns the tone on and off from another thread. It is off at first.
#[derive(Clone, Debug, Default)]
pub struct Switch(Arc<AtomicBool>);

impl Switch {
    /// Let the tone come, or go.
    pub fn set(&self, on: bool) {
        self.0.store(on, Ordering::Relaxed);
    }
}

/// The tone as `aethergate` runs it.
pub struct Tone {
    switch: Switch,
    /// Made when the sample rate is known. None if the rate is one it cannot do: then there is silence.
    gain: Option<Gain>,
    piece: [f32; PIECE],
    /// How far the wave is, in turns, and how far it goes in a frame.
    turn: f64,
    step: f64,
}

impl Tone {
    /// A tone and its switch.
    pub fn new() -> (Tone, Switch) {
        let switch = Switch::default();
        let tone = Tone {
            switch: switch.clone(),
            gain: None,
            piece: [0.0; PIECE],
            turn: 0.0,
            step: 0.0,
        };
        (tone, switch)
    }
}

impl Process for Tone {
    fn prepare(&mut self, granted: &Granted) {
        self.step = HERTZ / f64::from(granted.rate);
        let silent = GainConfig {
            level_db: MIN_DB,
            glide_ms: GLIDE_MS,
        };
        self.gain = Gain::new(granted.rate, 1, silent).ok();
    }

    fn process(&mut self, io: &mut Io<'_>) {
        let channels = io.channels.max(1);
        for out in io.output.chunks_mut(PIECE * channels) {
            let piece = &mut self.piece[..out.len() / channels];
            for x in &mut *piece {
                *x = (self.turn * std::f64::consts::TAU).sin() as f32;
                self.turn = (self.turn + self.step).fract();
            }
            let on = self.switch.0.load(Ordering::Relaxed);
            let heard = self.gain.as_mut().is_some_and(|gain| {
                gain.set_level_db(if on { LEVEL_DB } else { MIN_DB });
                gain.process(&mut [&mut *piece]).is_ok()
            });
            if !heard {
                piece.fill(0.0);
            }
            for (frame, x) in out.chunks_mut(channels).zip(&*piece) {
                frame.fill(*x);
            }
        }
    }
}
