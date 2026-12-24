//! The mixer as a graph.
//!
//! ```text
//!  track 1 ─► insert ─► strip ─┬───────────────────────► master ─► device
//!                              ├─ echo send ─► echo ───►  ▲
//!                              └─ room send ─► room ──────┘     (and so for each of the eight)
//! ```
//!
//! **A knob is a parameter, an insert is a change of the graph.** To put another effect in, the app describes the whole
//! graph again with one node changed. `leyline-audio-graph` sees what stayed: those nodes play on with all they
//! remember, tails of the echo and the room among them. The old insert fades out while the new one fades in, and the two
//! fades always add up to one.
//!
//! **One insert has a second wire.** Duck is a compressor that turns its track down and listens to the kick. The wire comes
//! from the kick's sound in front of its fader, so the bass still makes room when the kick itself is muted.

use std::sync::Arc;
use std::sync::atomic::{AtomicU32, Ordering};

use cantrips::biquad::{Biquad, BiquadConfig, BiquadMode};
use cantrips::compressor::{Compressor, CompressorConfig};
use cantrips::delay::{DelayConfig, StereoDelay};
use cantrips::gain::{Gain, GainConfig, MIN_DB, Pan, PanConfig, db_to_gain};
use cantrips::limiter::{Limiter, LimiterConfig};
use cantrips::meter::{LevelConfig, LevelMeter};
use cantrips::reverb::{Reverb, ReverbConfig};
use leyline::{Config, Description, Env, Node, NodeId, ParamIndex, Ports, Process};

use crate::music::BEATS_A_MINUTE;
use crate::settings::{Insert, Settings, TRACKS};

/// The first strip's node. The tracks are nodes 0 to 7, and each strip is eight after its track.
pub const STRIP: u32 = TRACKS as u32;
/// The first insert's node.
pub const INSERT: u32 = 2 * STRIP;
/// The echo's node.
pub const ECHO: u32 = 3 * STRIP;
/// The track that Duck listens to, by its place in [`crate::music::NAMES`].
pub const KICK: usize = 0;
/// The room's node.
pub const ROOM: u32 = ECHO + 1;
/// The master's node.
pub const MASTER: u32 = ECHO + 2;

/// A strip's parameters. The master has only the first.
pub const LEVEL: ParamIndex = 0;
/// From −1 to 1.
pub const PAN: ParamIndex = 1;
/// In dB.
pub const TO_ECHO: ParamIndex = 2;
/// In dB.
pub const TO_ROOM: ParamIndex = 3;

/// The room of the second send.
pub const HALL: ReverbConfig = ReverbConfig {
    decay_ms: 1_900.0,
    damping: 0.4,
    pre_delay_ms: 18.0,
    mix: 1.0,
};
/// The way out never gets louder than this.
pub const CEILING_DB: f32 = -1.0;
const LOOK_AHEAD_MS: f32 = 5.0;
/// What the squeeze adds after it has pulled the loud parts back.
pub const MAKE_UP_DB: f32 = 6.0;

/// The loudest sample of a meter's two sides since the page last asked, and the average of the last 0.3 s. Written by the
/// audio thread and read by any other.
#[derive(Debug, Default)]
pub struct Reading {
    /// The bits of numbers that are never negative, so the largest number has the largest bits.
    peaks: [AtomicU32; 2],
    average: [AtomicU32; 2],
}

impl Reading {
    fn write(&self, meter: &mut LevelMeter) {
        for side in 0..2 {
            let peak = db_to_gain(meter.take_peak_db(side));
            self.peaks[side].fetch_max(peak.to_bits(), Ordering::Relaxed);
            let average = db_to_gain(meter.rms_db(side));
            self.average[side].store(average.to_bits(), Ordering::Relaxed);
        }
    }

    /// The peaks left and right since the last call, and the averages. 1 is full level.
    pub fn take(&self) -> [f32; 4] {
        let peak = |side: usize| f32::from_bits(self.peaks[side].swap(0, Ordering::Relaxed));
        let average = |side: usize| f32::from_bits(self.average[side].load(Ordering::Relaxed));
        [peak(0), peak(1), average(0), average(1)]
    }
}

/// Every meter: the tracks, then the master.
pub type Meters = Arc<[Reading; TRACKS + 1]>;

/// A node of the graph.
pub enum Part {
    /// Plays a sound round and round: one channel, as long as the loop.
    Track(Arc<[f32]>),
    /// The effect in a track's insert.
    Insert(Insert),
    /// A track's fader, pan and sends, its number, and where its meter is.
    Strip(usize, Meters),
    /// The echo, without the sound itself.
    Echo,
    /// The room, without the sound itself.
    Room,
    /// The way out, and by how many frames it is late.
    Master(u32, Meters),
}

/// What a node keeps between two blocks.
pub enum Memory {
    /// A track keeps nothing: the frame says where it is.
    Track,
    /// Of an insert.
    Insert(Effect),
    /// Of a strip.
    Strip(Box<Strip>),
    /// Of the echo.
    Echo(StereoDelay),
    /// Of the room.
    Room(Box<Reverb>),
    /// Of the way out, and whether it is new.
    Master(bool, Gain, LevelMeter, Limiter),
}

/// An insert at work.
pub enum Effect {
    /// Two filters in a row, so the slope is steep.
    Filter([Biquad; 2]),
    /// A compressor.
    Squeeze(Box<Compressor>),
    /// A short echo.
    Slap(Box<StereoDelay>),
    /// A compressor that listens to another sound than the one it turns down.
    Duck(Box<Compressor>),
}

/// How Duck is set: 12 dB down at the most a few thousandths of a second after the kick, and back before the next one.
pub fn duck() -> CompressorConfig {
    let mut config = CompressorConfig::new();
    config.threshold_db = -24.0;
    config.ratio = 3.0;
    config.attack_ms = 2.0;
    config.release_ms = 110.0;
    config
}

impl Effect {
    fn new(rate: u32, insert: Insert) -> Effect {
        let filter = |mode, freq_hz| {
            let q = std::f64::consts::FRAC_1_SQRT_2;
            let config = BiquadConfig { mode, freq_hz, q };
            Effect::Filter([(); 2].map(|()| Biquad::new(f64::from(rate), config)))
        };
        match insert {
            // Nothing is no node at all: `describe` leaves it out.
            Insert::Nothing | Insert::Dark => filter(BiquadMode::LowPass, 900.0),
            Insert::Thin => filter(BiquadMode::HighPass, 700.0),
            Insert::Squeeze => {
                // The settings are assigned one by one: Cantrips may add more later.
                let mut config = CompressorConfig::new();
                config.threshold_db = -24.0;
                config.attack_ms = 6.0;
                config.release_ms = 90.0;
                config.output_gain_db = MAKE_UP_DB;
                let squeeze = Compressor::new(rate, 1, config).expect("one channel is allowed");
                Effect::Squeeze(Box::new(squeeze))
            }
            Insert::Slap => {
                let delay_samples = (rate / 9) as usize;
                let config = DelayConfig {
                    delay_samples,
                    feedback: 0.0,
                    damping: 0.0,
                    mix: 0.35,
                };
                Effect::Slap(Box::new(StereoDelay::new(delay_samples, config)))
            }
            Insert::Duck => {
                let duck = Compressor::new(rate, 1, duck()).expect("one channel is allowed");
                Effect::Duck(Box::new(duck))
            }
        }
    }

    /// `key` is what Duck listens to. The others have none.
    fn pass(&mut self, sound: &mut [f32], key: &[f32]) {
        match self {
            Effect::Filter(filters) => filters.iter_mut().for_each(|f| f.process_block(sound)),
            Effect::Squeeze(squeeze) => {
                let _ = squeeze.process(&mut [sound]);
            }
            Effect::Slap(slap) => {
                for x in sound {
                    *x = slap.process_sample(*x, *x).0;
                }
            }
            Effect::Duck(duck) => {
                let _ = duck.process_with_sidechain(&mut [sound], &[key]);
            }
        }
    }
}

/// A strip at work.
pub struct Strip {
    new: bool,
    mono: Vec<f32>,
    wide: [Vec<f32>; 2],
    fader: Gain,
    pan: Pan,
    sends: [Gain; 2],
    meter: LevelMeter,
}

impl Strip {
    fn set(&mut self, index: ParamIndex, value: f32) {
        match index {
            LEVEL => self.fader.set_level_db(value),
            PAN => self.pan.set_position(value),
            TO_ECHO => self.sends[0].set_level_db(value),
            TO_ROOM => self.sends[1].set_level_db(value),
            _ => {}
        }
    }
}

/// The next frames of a loop, from frame `at` of it on.
fn go_round(sound: &[f32], mut at: usize, mut out: &mut [f32]) {
    while !out.is_empty() {
        let count = out.len().min(sound.len() - at);
        let (now, later) = out.split_at_mut(count);
        now.copy_from_slice(&sound[at..at + count]);
        (out, at) = (later, 0);
    }
}

fn limiter(rate: u32) -> Limiter {
    let config = LimiterConfig {
        ceiling_db: CEILING_DB,
        look_ahead_ms: LOOK_AHEAD_MS,
        ..LimiterConfig::SAFETY
    };
    Limiter::new(rate, 2, config).expect("two channels are allowed")
}

/// By how many frames the limiter's sound comes out late.
pub fn late(rate: u32) -> u32 {
    limiter(rate).latency_frames() as u32
}

fn gain(rate: u32, channels: usize, level_db: f32) -> Gain {
    let config = GainConfig {
        level_db,
        ..GainConfig::DEFAULT
    };
    Gain::new(rate, channels, config).expect("one or two channels are allowed")
}

fn meter(rate: u32) -> LevelMeter {
    LevelMeter::new(rate, 2, LevelConfig::DEFAULT).expect("two channels are allowed")
}

/// The echo repeats after three quarters of a beat, a little darker each time.
fn echo(rate: u32) -> StereoDelay {
    let time = (rate * 45 / BEATS_A_MINUTE) as usize;
    let config = DelayConfig {
        delay_samples: time,
        feedback: 0.45,
        damping: 0.35,
        mix: 1.0,
    };
    StereoDelay::new(time, config)
}

impl Node for Part {
    type State = Memory;
    type Event = ();

    fn ports(&self) -> Ports<'_> {
        match self {
            Part::Track(_) => Ports::new(&[], &[1]),
            // The sound, and the kick.
            Part::Insert(Insert::Duck) => Ports::new(&[1, 1], &[1]),
            Part::Insert(_) => Ports::new(&[1], &[1]),
            // The track itself, what goes to the echo, and what goes to the room.
            Part::Strip(..) => Ports::new(&[1], &[2, 2, 2]),
            _ => Ports::new(&[2], &[2]),
        }
    }

    fn latency(&self) -> u32 {
        match self {
            Part::Master(late, _) => *late,
            _ => 0,
        }
    }

    fn param_count(&self) -> u16 {
        match self {
            Part::Strip(..) => 4,
            Part::Master(..) => 1,
            _ => 0,
        }
    }

    fn param_default(&self, index: ParamIndex) -> f64 {
        match index {
            TO_ECHO | TO_ROOM => f64::from(MIN_DB),
            _ => 0.0,
        }
    }

    // Everything plays on when the graph changes, except an insert that is another effect now.
    fn compatible_with(&self, older: &Self) -> bool {
        match (self, older) {
            (Part::Insert(new), Part::Insert(old)) => new == old,
            _ => true,
        }
    }

    fn make_state(&self, env: &Env) -> Memory {
        let rate = env.sample_rate;
        match self {
            Part::Track(_) => Memory::Track,
            Part::Insert(insert) => Memory::Insert(Effect::new(rate, *insert)),
            Part::Strip(..) => Memory::Strip(Box::new(Strip {
                new: true,
                mono: vec![0.0; env.max_block as usize],
                wide: [(); 2].map(|()| vec![0.0; env.max_block as usize]),
                fader: gain(rate, 1, 0.0),
                pan: Pan::new(rate, PanConfig::DEFAULT).expect("the graph runs at this rate"),
                sends: [gain(rate, 2, MIN_DB), gain(rate, 2, MIN_DB)],
                meter: meter(rate),
            })),
            Part::Echo => Memory::Echo(echo(rate)),
            Part::Room => {
                let room = Reverb::new(rate, HALL).expect("the graph runs at this rate");
                Memory::Room(Box::new(room))
            }
            Part::Master(..) => {
                Memory::Master(true, gain(rate, 2, 0.0), meter(rate), limiter(rate))
            }
        }
    }

    // The processors in here refuse only channels that are not equally long, and these are.
    fn process(&self, memory: &mut Memory, cx: &mut Process<'_, ()>) {
        match (self, memory) {
            (Part::Track(sound), _) => {
                let at = (cx.frame() % sound.len() as u64) as usize;
                go_round(sound, at, cx.outputs().port(0).channel(0));
            }
            (Part::Insert(insert), Memory::Insert(effect)) => {
                let (inputs, mut outputs) = cx.split();
                let mut out = outputs.port(0);
                let sound = out.channel(0);
                sound.copy_from_slice(inputs.port(0).channel(0));
                let key = match insert {
                    Insert::Duck => inputs.port(1).channel(0),
                    _ => &[],
                };
                effect.pass(sound, key);
            }
            (Part::Strip(number, meters), Memory::Strip(strip)) => {
                // Where the knobs stand at first. A gain or a pan that has processed nothing yet goes there at once.
                if std::mem::take(&mut strip.new) {
                    for index in 0..self.param_count() {
                        strip.set(index, cx.param(index) as f32);
                    }
                }
                for event in cx.param_events() {
                    strip.set(event.index, event.change.target() as f32);
                }
                let frames = cx.frames();
                let mono = &mut strip.mono[..frames];
                let (inputs, mut outputs) = cx.split();
                mono.copy_from_slice(inputs.port(0).channel(0));
                let _ = strip.fader.process(&mut [&mut *mono]);
                let [left, right] = &mut strip.wide;
                let (left, right) = (&mut left[..frames], &mut right[..frames]);
                let _ = strip.pan.process(mono, left, right);
                let _ = strip.meter.process(&[&*left, &*right]);
                for number in 0..3 {
                    let mut port = outputs.port(number);
                    port.channel(0).copy_from_slice(left);
                    port.channel(1).copy_from_slice(right);
                    if let Some(send) = number.checked_sub(1) {
                        let mut sides = port.iter_mut();
                        if let (Some(left), Some(right)) = (sides.next(), sides.next()) {
                            let _ = strip.sends[send].process(&mut [left, right]);
                        }
                    }
                }
                meters[*number].write(&mut strip.meter);
            }
            (_, memory) => {
                if let Memory::Master(new, fader, ..) = memory {
                    if std::mem::take(new) {
                        fader.set_level_db(cx.param(LEVEL) as f32);
                    }
                    for event in cx.param_events() {
                        fader.set_level_db(event.change.target() as f32);
                    }
                }
                let (inputs, mut outputs) = cx.split();
                let mut port = outputs.port(0);
                let mut sides = port.iter_mut();
                let (Some(left), Some(right)) = (sides.next(), sides.next()) else {
                    return;
                };
                left.copy_from_slice(inputs.port(0).channel(0));
                right.copy_from_slice(inputs.port(0).channel(1));
                match memory {
                    Memory::Echo(echo) => echo.process_block(left, right),
                    Memory::Room(room) => {
                        let _ = room.process(left, right);
                    }
                    Memory::Master(_, fader, meter, limiter) => {
                        let _ = fader.process(&mut [&mut *left, &mut *right]);
                        let _ = limiter.process(&mut [&mut *left, &mut *right]);
                        let _ = meter.process(&[&*left, &*right]);
                        if let Part::Master(_, meters) = self {
                            meters[TRACKS].write(meter);
                        }
                    }
                    _ => {}
                }
            }
        }
    }
}

/// The graph of eight sounds, with the inserts and every knob where it stands.
pub fn describe(
    sounds: &[Arc<[f32]>],
    settings: &Settings,
    meters: &Meters,
    rate: u32,
) -> Description<Part> {
    let mut graph = Description::new();
    graph.add(id(ECHO), Part::Echo);
    graph.add(id(ROOM), Part::Room);
    graph.add(id(MASTER), Part::Master(late(rate), Arc::clone(meters)));
    for (number, sound) in sounds.iter().take(TRACKS).enumerate() {
        let track = id(number as u32);
        let strip = id(STRIP + number as u32);
        graph.add(track, Part::Track(Arc::clone(sound)));
        graph.add(strip, Part::Strip(number, Arc::clone(meters)));
        match settings.strips[number].insert {
            Insert::Nothing => graph.connect(track.port(0), strip.port(0)),
            effect => {
                let insert = id(INSERT + number as u32);
                graph.add(insert, Part::Insert(effect));
                graph.connect(track.port(0), insert.port(0));
                if effect == Insert::Duck {
                    graph.connect(id(KICK as u32).port(0), insert.port(1));
                }
                graph.connect(insert.port(0), strip.port(0))
            }
        };
        graph.connect(strip.port(0), id(MASTER).port(0));
        graph.connect(strip.port(1), id(ECHO).port(0));
        graph.connect(strip.port(2), id(ROOM).port(0));
    }
    graph.connect(id(ECHO).port(0), id(MASTER).port(0));
    graph.connect(id(ROOM).port(0), id(MASTER).port(0));
    graph.connect_output(id(MASTER).port(0), 0);
    // A node that stays keeps its values. These are for the new ones.
    for (node, index, value) in knobs(settings) {
        graph.set_initial_param(id(node), index, value);
    }
    graph
}

/// The name of a node.
pub fn id(node: u32) -> NodeId {
    NodeId(u128::from(node))
}

/// Every knob: its node, its number there, and where it stands.
pub fn knobs(settings: &Settings) -> [(u32, ParamIndex, f64); 4 * TRACKS + 1] {
    std::array::from_fn(|n| {
        let (track, index) = (n / 4, (n % 4) as ParamIndex);
        let Some(strip) = settings.strips.get(track) else {
            return (MASTER, LEVEL, f64::from(settings.master_db));
        };
        let value = match index {
            LEVEL => settings.heard_db(track),
            PAN => strip.pan,
            TO_ECHO => strip.echo_db,
            _ => strip.room_db,
        };
        (STRIP + track as u32, index, f64::from(value))
    })
}

/// Both halves of the graph engine, with room for this mixer and not much more.
///
/// `fade` is how long an insert takes to give way to another, in frames.
pub fn new(
    rate: u32,
    block: u32,
    fade: u32,
) -> Result<(leyline::Control<Part>, leyline::Audio<Part>), String> {
    let tracks = TRACKS as u32;
    let mut config = Config::new(rate, block);
    config.input_channels = 0;
    config.fade_frames = fade;
    config.max_nodes = MASTER + 1;
    config.max_connections = 6 * tracks + 3;
    // Every insert can be exchanged twice within one fade. A third time waits for the fade to end.
    config.max_fading_nodes = 2 * tracks;
    config.max_fading_connections = 6 * tracks;
    config.max_delay_lines = 12 * tracks + 3;
    leyline::new(config).map_err(|e| e.to_string())
}
