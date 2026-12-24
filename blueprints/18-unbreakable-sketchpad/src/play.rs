//! Playing the tune while it is changed.
//!
//! The callback has its own copy of the tune, and gets a new one through a queue that never locks. It knows nothing of
//! files, so no save can make it wait. It tells back one thing: which step is nearest to what is heard now. There a tapped
//! note belongs.

use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::mpsc;

use aethergate::{Granted, Io, Offline, Process};
use cantrips::limiter::{Limiter, LimiterConfig};
use runecraft_core::handoff::{Consumer, Producer, ring};

use crate::tune::{KEYS, STEPS, Tune};

/// The scale of C from middle C up, in Hz.
const PITCH: [f32; KEYS.len()] = [261.63, 293.66, 329.63, 349.23, 392.0, 440.0, 493.88, 523.25];
/// The level of one note at its loudest. The limiter takes care of a full hand.
const LEVEL: f32 = 0.25;
/// How long a note takes to fall by 60 dB, in seconds.
const FALL: f32 = 1.2;
/// How long it takes to come up, in seconds: no click, and nobody hears a delay.
const RISE: f32 = 0.003;

/// What the callback is told.
#[derive(Clone, Copy, Debug)]
struct Said {
    tune: Tune,
    /// A step that was tapped just now, and its keys.
    tapped: Option<(usize, u8)>,
}

/// The way to a running player.
pub struct Desk {
    say: Producer<Said>,
    near: Arc<AtomicUsize>,
}

impl Desk {
    /// Plays this tune from now on. False: the queue is full, so say it again a little later.
    pub fn play(&mut self, tune: &Tune) -> bool {
        self.say(tune, None)
    }

    /// The same, for a tune with a note that was tapped just now. If its step has begun already, the note sounds at
    /// once. If not, it sounds with its step.
    pub fn tap(&mut self, tune: &Tune, step: usize, keys: u8) -> bool {
        self.say(tune, Some((step, keys)))
    }

    fn say(&mut self, tune: &Tune, tapped: Option<(usize, u8)>) -> bool {
        let said = Said {
            tune: *tune,
            tapped,
        };
        self.say.push(said).is_ok()
    }

    /// The step nearest to what is heard now.
    pub fn near(&self) -> usize {
        self.near.load(Ordering::Relaxed)
    }
}

/// One key: a tone that rises fast and falls slowly. Struck again it goes on from where it is, without a click.
#[derive(Clone, Copy, Debug, Default)]
struct Voice {
    /// Where in its wave it is, from 0 to 1.
    turn: f32,
    /// Where its level is going, and where it is.
    goal: f32,
    level: f32,
}

/// The audio side.
struct Player {
    hear: Consumer<Said>,
    near: Arc<AtomicUsize>,
    tune: Tune,
    /// The place in the loop. A frame is `tempo` long and a step [`Player::step`], so that it is a whole number and
    /// never drifts, whatever the rate and the tempo.
    at: u64,
    /// The rate, in frames a second.
    rate: u64,
    /// Frames from here to the ear.
    late: u64,
    /// The step that has begun last.
    begun: Option<usize>,
    voices: [Voice; KEYS.len()],
    rise: f32,
    fall: f32,
    limiter: Limiter,
    mono: Vec<f32>,
}

impl Player {
    fn step(&self) -> u64 {
        // A quarter of a beat: rate * 60 / 4.
        self.rate * 15
    }

    fn strike(&mut self, keys: u8) {
        for (bit, voice) in self.voices.iter_mut().enumerate() {
            if keys >> bit & 1 == 1 {
                voice.goal = LEVEL;
            }
        }
    }

    fn block(&mut self, out: &mut [f32], channels: usize) {
        while let Some(said) = self.hear.pop() {
            self.tune = said.tune;
            if let (Some((step, keys)), Some(begun)) = (said.tapped, self.begun)
                && (begun + STEPS - step) % STEPS <= STEPS / 2
            {
                self.strike(keys);
            }
        }
        let (step, tempo) = (self.step(), u64::from(self.tune.tempo));
        let round = step * STEPS as u64;
        let frames = (out.len() / channels).min(self.mono.len());
        for i in 0..frames {
            let now = (self.at / step) as usize;
            if self.begun != Some(now) {
                self.begun = Some(now);
                self.strike(self.tune.steps[now]);
            }
            self.at = (self.at + tempo) % round;
            let mut sum = 0.0;
            for (voice, pitch) in self.voices.iter_mut().zip(PITCH) {
                voice.level += (voice.goal - voice.level) * self.rise;
                voice.goal *= self.fall;
                voice.turn = (voice.turn + pitch / self.rate as f32).fract();
                let wave = (voice.turn * std::f32::consts::TAU).sin();
                // A little of the third partial, the more the louder.
                sum += voice.level * (wave + voice.level * (3.0 * wave - 4.0 * wave.powi(3)));
            }
            self.mono[i] = sum;
        }
        // The nearest step to what is at the ear now, which is behind what was just computed.
        let heard = self.at + round - (self.late * tempo) % round;
        self.near.store(
            ((heard + step / 2) / step) as usize % STEPS,
            Ordering::Relaxed,
        );
        if self
            .limiter
            .process(&mut [&mut self.mono[..frames]])
            .is_err()
        {
            self.mono[..frames].fill(0.0);
        }
        for (frame, x) in out.chunks_exact_mut(channels).zip(&self.mono) {
            let sides = channels.min(2);
            frame[..sides].fill(*x);
            frame[sides..].fill(0.0);
        }
    }
}

struct Deferred {
    ready: mpsc::Sender<Result<Desk, String>>,
    player: Option<Player>,
}

impl Process for Deferred {
    fn prepare(&mut self, granted: &Granted) {
        // The opening thread, not the audio thread: allocating is fine here.
        let latency = &granted.latency;
        let late = [
            latency.output_device_frames,
            latency.output_safety_frames,
            latency.buffer_frames,
        ];
        let late = late.into_iter().flatten().sum();
        let desk = build(granted.rate, granted.max_frames_per_call, late).map(|(desk, player)| {
            self.player = Some(player);
            desk
        });
        let _ = self.ready.send(desk);
    }

    fn process(&mut self, io: &mut Io<'_>) {
        let channels = io.channels.max(1);
        let Some(player) = self.player.as_mut() else {
            io.output.fill(0.0);
            return;
        };
        // A callback larger than the size the device promised is rendered in pieces.
        let most = player.mono.len() * channels;
        for piece in io.output.chunks_mut(most) {
            player.block(piece, channels);
        }
    }
}

fn build(rate: u32, max_frames: u32, late: u32) -> Result<(Desk, Player), String> {
    let (say, hear) = ring(64);
    let near = Arc::new(AtomicUsize::new(0));
    let player = Player {
        hear,
        near: near.clone(),
        tune: Tune::default(),
        at: 0,
        rate: u64::from(rate.max(1)),
        late: u64::from(late),
        begun: None,
        voices: [Voice::default(); KEYS.len()],
        rise: 1.0 - (-1.0 / (RISE * rate as f32)).exp(),
        fall: 0.001f32.powf(1.0 / (FALL * rate as f32)),
        limiter: Limiter::new(rate, 1, LimiterConfig::SAFETY).map_err(|e| e.to_string())?,
        mono: vec![0.0; max_frames.clamp(64, 8192) as usize],
    };
    Ok((Desk { say, near }, player))
}

/// A process to open a device with, and the channel a [`Desk`] arrives on each time the device has granted a rate.
pub fn deferred() -> (Box<dyn Process>, mpsc::Receiver<Result<Desk, String>>) {
    let (ready, arrives) = mpsc::channel();
    let process = Deferred {
        ready,
        player: None,
    };
    (Box::new(process), arrives)
}

/// The player with no device: `aethergate`'s offline renderer runs the same callback on the caller's thread.
pub fn offline(rate: u32, max_frames: u32) -> Result<(Offline, Desk), String> {
    let (process, arrives) = deferred();
    let renderer = Offline::new(rate, 2, max_frames, process);
    let desk = arrives
        .try_recv()
        .map_err(|_| "the player was not prepared".to_string())??;
    Ok((renderer, desk))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_is_heard_is_later_than_what_is_computed() {
        // At tempo 100 a step has 7200 frames. The sound needs one whole step to the ear.
        for (late, expected) in [(0, 2), (7200, 1), (3 * 7200, STEPS - 1)] {
            let (desk, mut player) = build(48_000, 256, late).unwrap();
            let mut out = [0.0; 256];
            for _ in 0..2 * 7200 / 256 {
                player.block(&mut out, 1);
            }
            assert_eq!(desk.near(), expected, "{late} frames late");
        }
    }
}
