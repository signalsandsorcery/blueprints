//! The parts of the mixer: a layer that plays a sound, a place with its filter and echo, and the way out.
//!
//! Each part is a plain struct that knows nothing of a graph. [`crate::graph`] puts them into one, and [`crate::plain`]
//! calls them one after another. What a part gives does not depend on the size of the blocks it is asked for.

use std::sync::Arc;

use cantrips::biquad::{Biquad, BiquadConfig, BiquadMode};
use cantrips::delay::{DelayConfig, StereoDelay};
use cantrips::limiter::{Limiter, LimiterConfig};
use cantrips::sampler::{Envelope, Note, NoteId, Pool, Region, SamplerConfig};

use crate::song::Sound;

/// Notes that one layer can sound at once: the one that plays, and older ones that ring on.
const VOICES: usize = 4;
/// Nothing leaves louder than this.
const CEILING_DB: f32 = -1.0;
/// How far the way out looks ahead for loud places. The sound is late by this, and so is everything else.
const LOOK_AHEAD_MS: f32 = 5.0;
/// Where a place's filter is when nothing threatens, in hertz, and where it opens to.
const CALM_HZ: f64 = 6_500.0;
const OPEN_HZ: f64 = 19_000.0;
/// While the filter moves it is worked out again after so many frames.
const FILTER_STEP: u64 = 32;

/// What a layer is told, at a frame of its block.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Cue {
    /// Play from frame `from`, counted at the device's rate. The number is that of the note.
    Start {
        /// The note.
        note: u64,
        /// The frame of the sound.
        from: u64,
    },
    /// Let a note ring on for as long as its layer says.
    Stop {
        /// The note.
        note: u64,
    },
}

/// The dial of a part is turned: from this frame of the block to this value, in so many frames.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Turn {
    /// The frame in the block.
    pub frame: usize,
    /// The new value.
    pub to: f32,
    /// How long it takes to get there.
    pub over: u32,
}

/// Turns that one block can hold. If there are more, the last one counts.
const TURNS: usize = 8;

/// A value that moves in a straight line.
#[derive(Clone, Copy, Debug)]
pub struct Dial {
    value: f32,
    to: f32,
    step: f32,
    left: u32,
    /// Turns that come in this block, in order.
    coming: [Turn; TURNS],
    count: usize,
    done: usize,
}

impl Dial {
    /// A dial that stands still.
    pub fn at(value: f32) -> Dial {
        Dial {
            value,
            to: value,
            step: 0.0,
            left: 0,
            coming: [Turn::default(); TURNS],
            count: 0,
            done: 0,
        }
    }

    /// Turn it at a frame of the next block. Turns are given in the order of their frames.
    pub fn turn(&mut self, turn: Turn) {
        self.coming[self.count.min(TURNS - 1)] = turn;
        self.count = (self.count + 1).min(TURNS);
    }

    /// Do every turn that is due at frame `n` of the block.
    fn turned(&mut self, n: usize) {
        while self.done < self.count && self.coming[self.done].frame <= n {
            let turn = self.coming[self.done];
            (self.to, self.left) = (turn.to, turn.over.max(1));
            self.step = (turn.to - self.value) / self.left as f32;
            self.done += 1;
            if self.done == self.count {
                (self.done, self.count) = (0, 0);
            }
        }
    }

    /// Do the turns of frame 0 now, so that [`Dial::left`] knows of them.
    pub fn begin(&mut self) {
        self.turned(0);
    }

    /// The value for frame `n` of the block. Ask for every frame of it.
    pub fn value(&mut self, n: usize) -> f32 {
        self.turned(n);
        if self.left > 0 {
            self.left -= 1;
            // The last step lands on the value itself, whatever was rounded on the way.
            self.value = if self.left == 0 {
                self.to
            } else {
                self.value + self.step
            };
        }
        self.value
    }

    /// The value it gave last.
    pub fn last(&self) -> f32 {
        self.value
    }

    /// The frames until it stands still.
    pub fn left(&self) -> usize {
        self.left as usize
    }

    /// Whether it stands still.
    pub fn rests(&self) -> bool {
        self.left == 0
    }
}

/// What one layer needs to know.
#[derive(Clone, Debug)]
pub struct LayerPlan {
    /// Its sound.
    pub sound: Arc<Sound>,
    /// How long it rings on when it is stopped, in seconds.
    pub tail: f64,
    /// How loud it is at first: a layer that warns begins silent.
    pub gain: f32,
}

/// One layer: a sampler that plays one long sound, and a dial for its level.
pub struct Layer {
    rate: u32,
    pool: Pool<Arc<Sound>>,
    /// Its level.
    pub gain: Dial,
}

impl Layer {
    /// Room for everything it will need.
    pub fn new(rate: u32, plan: &LayerPlan) -> Layer {
        Layer {
            rate,
            pool: Pool::new(rate, VOICES, SamplerConfig::DEFAULT),
            gain: Dial::at(plan.gain),
        }
    }

    /// Something happens `offset` frames into the next block.
    pub fn cue(&mut self, plan: &LayerPlan, cue: Cue, offset: usize) {
        match cue {
            Cue::Start { note, from } => {
                let own = u128::from(plan.sound.hertz());
                let start = u128::from(from) * own / u128::from(self.rate);
                let how = Note {
                    region: Region {
                        start: start as usize,
                        end: None,
                    },
                    envelope: Envelope {
                        release_ms: (plan.tail * 1_000.0) as f32,
                        ..Envelope::GATE
                    },
                    ..Note::DEFAULT
                };
                // Counting one more handle asks for no memory.
                let sound = Arc::clone(&plan.sound);
                // The pool gives up its quietest note before it refuses one, and four never sound at once here.
                let _ = self.pool.note_on(NoteId(note), sound, &how, offset);
            }
            Cue::Stop { note } => {
                self.pool.note_off(NoteId(note), offset);
            }
        }
    }

    /// The next frames, over whatever is in the two slices.
    pub fn play(&mut self, left: &mut [f32], right: &mut [f32]) {
        if self.pool.process(&mut [&mut *left, &mut *right]).is_err() {
            left.fill(0.0);
            right.fill(0.0);
        }
        // The plan keeps a handle to the sound, so letting go of a finished note's frees nothing.
        self.pool.try_drain_finished(|sound| {
            drop(sound);
            Ok(())
        });
        for (n, (l, r)) in left.iter_mut().zip(right).enumerate() {
            let gain = self.gain.value(n);
            *l *= gain;
            *r *= gain;
        }
    }
}

/// What a place needs to know.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct AirPlan {
    /// The time between two echoes, in frames.
    pub echo: usize,
}

/// The air of a place: a filter that opens when there is danger, and an echo in the place's own tempo.
pub struct Air {
    rate: f64,
    filters: [Biquad; 2],
    /// How far the filter is open, from 0 to 1.
    pub open: Dial,
    count: u64,
    echo: StereoDelay,
}

fn low_pass(open: f32) -> BiquadConfig {
    // Squared, because the ear hears a step from 6 to 7 kHz better than one from 18 to 19.
    let open = f64::from(open * open);
    BiquadConfig {
        mode: BiquadMode::LowPass,
        freq_hz: CALM_HZ + (OPEN_HZ - CALM_HZ) * open,
        q: 0.707,
    }
}

impl Air {
    /// Room for everything it will need.
    pub fn new(rate: u32, plan: &AirPlan) -> Air {
        let rate = f64::from(rate);
        let echo = DelayConfig {
            delay_samples: plan.echo,
            feedback: 0.32,
            damping: 0.45,
            mix: 0.16,
        };
        Air {
            rate,
            filters: [Biquad::new(rate, low_pass(0.0)); 2],
            open: Dial::at(0.0),
            count: 0,
            echo: StereoDelay::new(plan.echo, echo),
        }
    }

    /// Change the next frames.
    pub fn pass(&mut self, left: &mut [f32], right: &mut [f32]) {
        for (n, (l, r)) in left.iter_mut().zip(right.iter_mut()).enumerate() {
            let before = self.open.last();
            let open = self.open.value(n);
            // Once more when it has arrived, so that it stands exactly where it should.
            if open != before && (self.count.is_multiple_of(FILTER_STEP) || self.open.rests()) {
                for filter in &mut self.filters {
                    filter.set_config(self.rate, low_pass(open));
                }
            }
            self.count += 1;
            *l = self.filters[0].process_sample(*l);
            *r = self.filters[1].process_sample(*r);
        }
        self.echo.process_block(left, right);
    }
}

/// The way out: nothing leaves louder than the ceiling.
pub struct Out {
    limiter: Limiter,
}

impl Out {
    /// Room for everything it will need.
    pub fn new(rate: u32) -> Out {
        let config = LimiterConfig {
            ceiling_db: CEILING_DB,
            look_ahead_ms: LOOK_AHEAD_MS,
            ..LimiterConfig::SAFETY
        };
        let limiter = Limiter::new(rate, 2, config).expect("two channels are allowed");
        Out { limiter }
    }

    /// By how many frames the sound comes out late.
    pub fn latency(&self) -> usize {
        self.limiter.latency_frames()
    }

    /// Change the next frames.
    pub fn pass(&mut self, left: &mut [f32], right: &mut [f32]) {
        // It fails only if the two are not equally long, and then it has made them silent.
        let _ = self.limiter.process(&mut [left, right]);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_dial_arrives_exactly_and_can_be_turned_on_the_way() {
        let turn = |frame, to, over| Turn { frame, to, over };
        let mut dial = Dial::at(0.0);
        dial.turn(turn(2, 0.3, 7));
        dial.turn(turn(5, 0.7, 11));
        let first: Vec<f32> = (0..16).map(|n| dial.value(n)).collect();
        assert_eq!(first[..2], [0.0, 0.0]);
        assert!(first[1..].is_sorted_by(|a, b| a < b), "{first:?}");
        assert_eq!((first[15], dial.rests()), (0.7, true));
        dial.turn(turn(0, 0.1, 0));
        assert_eq!(dial.value(0), 0.1);
        // More than fit: the last one counts.
        for n in 0..20 {
            dial.turn(turn(0, n as f32, 0));
        }
        assert_eq!(dial.value(0), 19.0);
    }
}
