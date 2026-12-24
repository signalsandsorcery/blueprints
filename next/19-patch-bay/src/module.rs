//! What a module sounds like. One node of the graph is one module.
//!
//! The graph asks a node to fill its output from its input, block after block. It keeps what a module remembers (an
//! oscillator's place in its wave, an echo's last seconds) for as long as the module is in the bay, whatever happens to
//! the cables.
//!
//! The graph makes no knob smooth, so each module glides to a new value in 20 ms, with a `Glide` for each knob.

use cantrips::delay::{DelayConfig, StereoDelay};
use cantrips::limiter::{Limiter, LimiterConfig};
use cantrips_synth::{Envelope, Filter, Glide, Oscillator, Shape};
use leyline::{Env, Node, ParamIndex, Ports, Process};

use crate::patch::Kind;

/// The seconds a knob takes to its new value.
pub const GLIDE: f32 = 0.02;
/// The seconds of a bar, which an oscillator's `beat` divides: four beats at 120 a minute.
pub const BAR: u32 = 2;
/// Attack, decay, sustain and release of an oscillator that hits on the beat. A steady one has the sustain 1.
pub const HIT: [f32; 4] = [0.005, 0.3, 0.0, 0.3];
/// The longest echo in seconds: the end of its knob.
const LONGEST: f64 = 2.0;

/// A module as the graph sees it.
#[derive(Clone, Copy, Debug)]
pub struct Part {
    /// What it is.
    pub kind: Kind,
    /// Whether it is one of the first patch, which meets silence.
    pub first: bool,
}

/// What a module remembers from one sample to the next.
#[derive(Debug)]
pub struct Memory {
    /// One for each knob.
    glides: Vec<Glide>,
    sound: Sound,
}

#[derive(Debug)]
enum Sound {
    Osc(Oscillator, Envelope),
    Filter([Filter; 2]),
    Echo {
        delay: Box<StereoDelay>,
        /// The time it repeats after, in frames.
        time: usize,
        /// 1 while it sounds. A new time is set while it is 0.
        open: Glide,
    },
    Out(Box<Limit>),
}

/// The limiter, which does not say what it holds.
struct Limit(Limiter);

impl std::fmt::Debug for Limit {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Limiter")
    }
}

fn echo(time: usize, feedback: f32) -> DelayConfig {
    DelayConfig {
        delay_samples: time,
        feedback,
        damping: 0.3,
        mix: 1.0, // the repeats alone: this module mixes them with the sound itself
    }
}

fn in_frames(seconds: f64, rate: u32) -> usize {
    (seconds * f64::from(rate)).round() as usize
}

impl Node for Part {
    type State = Memory;
    type Event = ();

    /// Every socket is stereo.
    fn ports(&self) -> Ports<'_> {
        match self.kind {
            Kind::Osc => Ports::new(&[], &[2]),
            Kind::Filter | Kind::Echo | Kind::Out => Ports::new(&[2], &[2]),
        }
    }

    /// The knobs are the node's parameters, in the same order.
    fn param_count(&self) -> u16 {
        self.kind.knobs().len() as u16
    }

    fn param_default(&self, index: ParamIndex) -> f64 {
        self.kind.knobs()[usize::from(index)].start
    }

    /// The first patch needs no fade: each oscillator begins softly by itself. Its cables fade like all others when they are
    /// pulled out.
    fn fade_on_insert(&self) -> bool {
        !self.first
    }

    /// A module that is still in the bay keeps its memory. That is why a change elsewhere does not disturb it.
    fn compatible_with(&self, older: &Self) -> bool {
        self.kind == older.kind
    }

    /// Everything a module will ever need is made here, on the control side.
    fn make_state(&self, env: &Env) -> Memory {
        let rate = env.sample_rate;
        Memory {
            // The first block tells them where to begin.
            glides: vec![Glide::new(rate, GLIDE, f32::MAX); self.kind.knobs().len()],
            sound: match self.kind {
                Kind::Osc => Sound::Osc(Oscillator::new(rate, Shape::Sine), Envelope::new(rate)),
                Kind::Filter => Sound::Filter([Filter::new(rate), Filter::new(rate)]),
                Kind::Echo => Sound::Echo {
                    delay: Box::new(StereoDelay::new(in_frames(LONGEST, rate), echo(1, 0.0))),
                    time: 0,
                    open: Glide::new(rate, GLIDE, 1.0),
                },
                Kind::Out => Sound::Out(Box::new(Limit(
                    Limiter::new(rate, 2, LimiterConfig::SAFETY)
                        .expect("a limiter has 1 to 8 channels"),
                ))),
            },
        }
    }

    fn process(&self, memory: &mut Memory, cx: &mut Process<'_>) {
        let (rate, start) = (cx.env().sample_rate, cx.frame());
        let mut knobs = [0.0f64; 5];
        for (index, (value, glide)) in knobs.iter_mut().zip(&mut memory.glides).enumerate() {
            *value = cx.param(index as ParamIndex);
            if glide.value() == f32::MAX {
                glide.jump(*value as f32); // a new module begins where its knobs stand
            }
        }
        let glides = &mut memory.glides;
        let mut turn = |knob: usize| glides[knob].tick(knobs[knob] as f32);

        let (inputs, mut outputs) = cx.split();
        let mut output = outputs.port(0);
        let [left, right] = {
            let mut both = output.iter_mut();
            [
                both.next().unwrap_or_default(),
                both.next().unwrap_or_default(),
            ]
        };
        if self.kind.has_input() {
            left.copy_from_slice(inputs.port(0).channel(0));
            right.copy_from_slice(inputs.port(0).channel(1));
        }
        let frames = left.iter_mut().zip(right.iter_mut());

        match &mut memory.sound {
            Sound::Osc(osc, envelope) => {
                let (beat, bar) = (knobs[3] as u64, u64::from(BAR * rate));
                let [attack, decay, sustain, release] = HIT;
                let sustain = if beat == 0 { 1.0 } else { sustain };
                envelope.set(attack, decay, sustain, release);
                if beat == 0 && envelope.is_idle() {
                    envelope.gate(true);
                }
                for (at, (l, r)) in (start..).zip(frames) {
                    // The beat is counted from the graph's own first frame, so a new oscillator falls in with the rest.
                    if beat > 0 && at * beat % bar < beat {
                        envelope.gate(true);
                    }
                    let (pitch, shape, level) = (turn(0), turn(1), turn(2));
                    osc.set_blend(shape);
                    let x = osc.tick(pitch) * envelope.tick() * level;
                    let pan = turn(4);
                    *l = x * (1.0 - pan).min(1.0);
                    *r = x * (1.0 + pan).min(1.0);
                }
            }
            Sound::Filter(filters) => {
                for (l, r) in frames {
                    let (cutoff, resonance, kind) = (turn(0), turn(1), turn(2));
                    for (filter, x) in filters.iter_mut().zip([l, r]) {
                        filter.set(cutoff, resonance);
                        filter.set_blend(kind);
                        *x = filter.tick(*x);
                    }
                }
            }
            Sound::Echo { delay, time, open } => {
                let wished = in_frames(knobs[0], rate);
                if *time == 0 {
                    *time = wished; // a new echo is empty: nothing to close
                }
                for (l, r) in frames {
                    // Another time is a jump to another place in the echo's memory. It is made while nothing is read
                    // from there: the repeats close, the time changes, the repeats open.
                    let share = open.tick(if *time == wished { 1.0 } else { 0.0 });
                    if share == 0.0 {
                        *time = wished;
                    }
                    let (feedback, mix) = (turn(1), turn(2));
                    delay.set_config(echo(*time, feedback * share));
                    let (wet_l, wet_r) = delay.process_sample(*l, *r);
                    *l = (1.0 - mix) * *l + mix * share * wet_l;
                    *r = (1.0 - mix) * *r + mix * share * wet_r;
                }
            }
            Sound::Out(limiter) => {
                for (l, r) in frames {
                    let level = turn(0);
                    *l *= level;
                    *r *= level;
                }
                // Its one error is a wrong shape, which these two slices do not have.
                let _ = limiter.0.process(&mut [left, right]);
            }
        }
    }
}
