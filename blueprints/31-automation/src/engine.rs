//! The engine: a control side and an audio side, joined by queues that never lock.
//!
//! ```text
//!  control                                       audio (the device's callback)
//!  ───────                                       ─────────────────────────────
//!  Song ──► Timeline ──► Sequencer ─── ring ───► Player ──► four values a frame ──► Chain ──► Limiter ──► device
//!  a hand on a knob ────────────────── ring ──────────────►
//! ```
//!
//! [`Control`] owns the `procession` sequencer. It compiles the curves into events, each stamped with its frame: "the
//! cutoff is 220 Hz on frame 96 000 and goes to 7 000 Hz by frame 480 000, with a bent line". The audio side keeps the
//! last such event of each parameter and asks it, for every frame, what the value is. So a block has no say in where
//! a curve bends: 1 frame a block or 4096, the same frame gets the same value.
//!
//! **A jump** would be a click: a step of the curve, the loop's end where the curve lands on another value, a point
//! moved under the playhead, a hand that takes a knob or lets it go. The audio side sees how far the value jumped and
//! keeps that as a remainder, which goes to nothing in [`JUMP_MS`] milliseconds. What the chain gets is the curve
//! plus the remainder. On a line there is no remainder, and the value is the curve's own.
//!
//! **A hand on a knob** takes the parameter over until it lets go. The curve runs on underneath, and after the
//! release the value is where the curve is by then.

use std::sync::Arc;
use std::sync::atomic::{AtomicU32, AtomicU64, Ordering};
use std::sync::mpsc;

use aethergate::{Granted, Io, Offline, Process};
use cantrips::gain::db_to_gain;
use cantrips::limiter::{Limiter, LimiterConfig};
use cantrips_synth::Glide;
use orrery_time::TempoMap;
use procession::{
    Body, Caps, Config, Event, Frame, LoopRange, Plan, Player, PlayerCaps, Ramp, Sequencer, Ticks,
    TransportMark,
};
use runecraft_core::handoff::{Consumer, Producer, ring};

use crate::curves::{LENGTH, LEVEL, MOST_POINTS, PARAMETERS, Song, TABLE};
use crate::sound::{self, Chain};

/// How long the remainder of a jump takes to go to nothing, in milliseconds.
pub const JUMP_MS: f32 = 5.0;
/// Events the ring to the audio side holds.
const EVENT_RING: usize = 4096;
/// Entries of the log ring.
const LOG_RING: usize = 16_384;
/// Hands that can wait for their frame.
const HAND_RING: usize = 256;
/// Events the sequencer hands over per compile call.
const PLAN_EVENTS: usize = 512;
/// The smallest and largest block the engine sizes itself for. A larger callback is rendered in pieces.
const MIN_BLOCK: u32 = 64;
const MAX_BLOCK: u32 = 8192;

/// What the chain was given on one frame, for the self-test.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Applied {
    /// The output frame, counted from the first one the engine rendered.
    pub frame: u64,
    /// The level as a gain, the cutoff in Hz, the pan and the echo.
    pub values: [f32; PARAMETERS],
}

/// What the audio side has done so far.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Stats {
    /// Frames rendered.
    pub frames: u64,
    /// Events that came late, were dropped or kept waiting. It should stay 0.
    pub trouble: u64,
    /// The most the limiter has turned the output down, in dB.
    pub reduction_db: f32,
}

#[derive(Debug, Default)]
struct Shared {
    frames: AtomicU64,
    trouble: AtomicU64,
    /// The bits of an `f32` that is never negative, so the largest value has the largest bits.
    reduction_bits: AtomicU32,
}

/// A hand takes a parameter on a frame, or lets it go with `value: None`.
#[derive(Clone, Copy, Debug)]
struct Hand {
    at: Frame,
    parameter: usize,
    value: Option<f32>,
}

/// The control side. Use it from one thread at a time.
pub struct Control {
    rate: u32,
    seq: Sequencer<TempoMap>,
    song: Song,
    /// A number for each curve that goes up when the curve changes.
    versions: [u32; PARAMETERS],
    plan: Plan,
    sent: usize,
    caught_up: bool,
    to_audio: Producer<Event>,
    hands: Producer<Hand>,
    log: Consumer<Applied>,
    shared: Arc<Shared>,
}

impl std::fmt::Debug for Control {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Control")
            .field("rate", &self.rate)
            .field("song", &self.song)
            .finish_non_exhaustive()
    }
}

fn why(error: impl std::fmt::Debug) -> String {
    format!("{error:?}")
}

impl Control {
    /// The sample rate the device granted.
    pub fn rate(&self) -> u32 {
        self.rate
    }

    /// The song last applied.
    pub fn song(&self) -> &Song {
        &self.song
    }

    /// Frames the audio side has rendered.
    pub fn now(&self) -> Frame {
        self.shared.frames.load(Ordering::Acquire)
    }

    /// The first output frame a change made now can be heard on.
    pub fn earliest(&self) -> Frame {
        self.seq.earliest(self.now())
    }

    /// Whether it plays.
    pub fn is_playing(&self) -> bool {
        self.seq.is_playing()
    }

    /// The tick that is played on an output frame, or `None` if nothing plays then.
    pub fn tick_at(&self, frame: Frame) -> Option<Ticks> {
        self.seq.playhead_at(frame)
    }

    /// Make `next` the song. Returns the frame from which it is heard, a little ahead of the audio. While it plays,
    /// it plays on from the same place.
    pub fn apply(&mut self, next: &Song) -> Result<Frame, String> {
        let at = self.earliest();
        if next.tempos() != self.song.tempos() {
            let map = Arc::new(next.tempo_map(self.rate)?);
            self.seq.set_time_map(map, at).map_err(why)?;
        }
        let mut versions = self.versions;
        for (parameter, version) in versions.iter_mut().enumerate() {
            *version += u32::from(next.points(parameter) != self.song.points(parameter));
        }
        let report = self
            .seq
            .set_timeline(&next.timeline(&versions), at)
            .map_err(why)?;
        self.versions = versions;
        self.song.clone_from(next);
        self.pump()?;
        Ok(report.effective)
    }

    /// Play from a tick, also while it plays. Returns the frame that tick sounds on.
    pub fn play(&mut self, from: Ticks) -> Result<Frame, String> {
        if !(0..LENGTH).contains(&from) {
            return Err("it does not play from there".into());
        }
        let at = self.earliest();
        self.seq.seek(from, at).map_err(why)?;
        let report = self.seq.play(at).map_err(why)?;
        self.pump()?;
        Ok(report.effective)
    }

    /// Stop. The note that sounds dies away, and every parameter stays where it is. Returns the frame it stops on.
    pub fn stop(&mut self) -> Result<Frame, String> {
        let report = self.seq.stop(self.earliest()).map_err(why)?;
        self.pump()?;
        Ok(report.effective)
    }

    /// A hand takes a parameter and holds it at `value`, which is brought into the parameter's range. Call it again
    /// while the hand moves. Returns the frame from which it is heard.
    pub fn touch(&mut self, parameter: usize, value: f32) -> Result<Frame, String> {
        let row = TABLE.get(parameter).ok_or("there is no such parameter")?;
        if value.is_nan() {
            return Err("that is not a number".into());
        }
        let value = value.clamp(row.low, row.high);
        let at = self.earliest();
        self.hand(at, parameter, Some(value))?;
        Ok(at)
    }

    /// The hand lets a parameter go. Returns the frame from which the curve is heard again, or, with no curve, the
    /// value at which the parameter rests.
    pub fn release(&mut self, parameter: usize) -> Result<Frame, String> {
        if parameter >= PARAMETERS {
            return Err("there is no such parameter".into());
        }
        let at = self.earliest();
        self.hand(at, parameter, None)?;
        Ok(at)
    }

    fn hand(&mut self, at: Frame, parameter: usize, value: Option<f32>) -> Result<(), String> {
        let hand = Hand {
            at,
            parameter,
            value,
        };
        self.hands
            .push(hand)
            .map_err(|_| "too many moves of a hand are waiting".to_string())
    }

    /// Compile events up to the lookahead and send them to the audio side.
    ///
    /// Call it every few milliseconds. It never allocates. When the ring is full it stops and carries on at the next
    /// call, in order.
    pub fn pump(&mut self) -> Result<(), String> {
        let now = self.now();
        loop {
            while self.sent < self.plan.len() {
                if self.to_audio.push(self.plan.events()[self.sent]).is_err() {
                    return Ok(());
                }
                self.sent += 1;
            }
            self.plan.clear();
            self.sent = 0;
            if self.caught_up {
                self.caught_up = false;
                return Ok(());
            }
            let until = self.seq.horizon(now).max(self.seq.compiled_until());
            let compiled = self.seq.compile(until, &mut self.plan).map_err(why)?;
            self.caught_up = compiled.complete;
        }
    }

    /// Move the log so far into `into`. Empty unless the engine was built with a log.
    pub fn take_log(&mut self, into: &mut Vec<Applied>) {
        while let Some(applied) = self.log.pop() {
            into.push(applied);
        }
    }

    /// What the audio side has done so far.
    pub fn stats(&self) -> Stats {
        let s = &self.shared;
        Stats {
            frames: s.frames.load(Ordering::Acquire),
            trouble: s.trouble.load(Ordering::Relaxed),
            reduction_db: f32::from_bits(s.reduction_bits.load(Ordering::Relaxed)),
        }
    }
}

/// The level's way from the curve to the chain: dB in, the gain out. The other three go as they are.
fn gain(db: f32) -> f32 {
    db_to_gain(db)
}

fn as_it_is(value: f32) -> f32 {
    value
}

/// One parameter on the audio side.
struct Moving {
    /// The last event of the curve: the frame it came on, the value there, and how it goes on.
    from: Frame,
    value: f32,
    ramp: Ramp,
    /// The value a hand holds it at.
    hand: Option<f32>,
    /// What is left of the last jump. It goes to nothing.
    remainder: Glide,
    /// From the curve's value to what the chain is given.
    shape: fn(f32) -> f32,
}

impl Moving {
    fn new(rate: u32, parameter: usize) -> Moving {
        Moving {
            from: 0,
            value: TABLE[parameter].rest,
            ramp: Ramp::Step,
            hand: None,
            remainder: Glide::new(rate, JUMP_MS / 1000.0, 0.0),
            shape: if parameter == LEVEL { gain } else { as_it_is },
        }
    }

    /// What the chain would be given on a frame if there were no remainder: the hand's value, or the curve's.
    fn wanted(&self, frame: Frame) -> f32 {
        let curve = || self.ramp.value_at(self.from, self.value, frame);
        (self.shape)(self.hand.unwrap_or_else(curve))
    }

    /// Something changes on a frame: a new event of the curve, or a hand. If the value jumps by that, the jump is
    /// added to the remainder, so that what the chain is given goes on from where it was.
    fn change(&mut self, frame: Frame, how: impl FnOnce(&mut Moving)) {
        let before = self.wanted(frame);
        how(self);
        let jump = before - self.wanted(frame);
        if jump != 0.0 {
            self.remainder.jump(self.remainder.value() + jump);
        }
    }

    /// The curve goes no further than where it is on a frame.
    fn stay(&mut self, frame: Frame) {
        let value = self.ramp.value_at(self.from, self.value, frame);
        (self.from, self.value, self.ramp) = (frame, value, Ramp::Step);
    }

    /// The value for a frame.
    #[inline]
    fn tick(&mut self, frame: Frame) -> f32 {
        self.wanted(frame) + self.remainder.tick(0.0)
    }
}

/// Everything that makes the frames between two events.
struct Rig {
    moving: [Moving; PARAMETERS],
    chain: Chain,
    hands: Consumer<Hand>,
    /// A hand taken from the ring whose frame has not come yet.
    waiting: Option<Hand>,
    left: Vec<f32>,
    right: Vec<f32>,
    log: Option<Producer<Applied>>,
    trouble: u64,
}

impl Rig {
    /// Make the frames `from..to` of the block that begins with output frame `start`.
    fn run(&mut self, start: Frame, from: usize, to: usize) {
        for place in from..to {
            let frame = start + place as u64;
            // A hand takes or lets go on its frame, whatever the block is.
            while let Some(hand) = self.waiting.take().or_else(|| self.hands.pop()) {
                if hand.at > frame {
                    self.waiting = Some(hand);
                    break;
                }
                self.moving[hand.parameter].change(frame, |moving| moving.hand = hand.value);
            }
            let values = self.moving.each_mut().map(|moving| moving.tick(frame));
            if let Some(log) = self.log.as_mut()
                && log.push(Applied { frame, values }).is_err()
            {
                self.trouble += 1;
            }
            (self.left[place], self.right[place]) = self.chain.tick(values);
        }
    }

    /// Take one event of the sequencer in, on the frame it is due.
    fn event(&mut self, frame: Frame, event: &Event) {
        match event.body {
            Body::NoteOn {
                key, chased: false, ..
            } => self.chain.note_on(key),
            Body::NoteOff { .. } => self.chain.note_off(),
            // The curves stop with the song: every parameter stays where it is on this frame.
            Body::Transport(TransportMark::Stopped { .. }) => {
                self.chain.note_off();
                for moving in &mut self.moving {
                    moving.stay(frame);
                }
            }
            Body::Param {
                param, value, ramp, ..
            } => {
                if let Some(moving) = self.moving.get_mut(param.0 as usize) {
                    // The ramp counts from the event's own frame, also if the event came late.
                    moving.change(frame, |moving| {
                        (moving.from, moving.value, moving.ramp) = (event.frame, value, ramp);
                    });
                }
            }
            _ => {}
        }
    }
}

/// The audio side: everything the callback touches.
struct Audio {
    from_control: Consumer<Event>,
    /// An event taken from the ring that the player had no room for yet.
    waiting: Option<Event>,
    player: Player,
    rig: Rig,
    limiter: Limiter,
    frame: u64,
    shared: Arc<Shared>,
}

impl Audio {
    /// Render one block of at most `left.len()` frames into `out` (interleaved, `channels` wide).
    fn block(&mut self, out: &mut [f32], channels: usize) {
        let frames = (out.len() / channels).min(self.rig.left.len());
        let start = self.frame;
        let rig = &mut self.rig;

        // 1. Take what the control side sent. The player sorts it by frame.
        while let Some(event) = self.waiting.take().or_else(|| self.from_control.pop()) {
            if self.player.push(event).is_err() {
                self.waiting = Some(event);
                rig.trouble += 1;
                break;
            }
        }

        // 2. Make the frames up to each event, then take the event in: a note, or a curve's next stretch.
        let mut done = 0;
        self.player
            .render(start, frames as u32, &mut |offset: u32, event: &Event| {
                let at = offset as usize;
                rig.run(start, done, at);
                done = at;
                rig.event(start + u64::from(offset), event);
            });
        rig.run(start, done, frames);

        // 3. Keep the sound under the ceiling.
        let (l, r) = (&mut rig.left[..frames], &mut rig.right[..frames]);
        // On an error the limiter has silenced the buffers, which is the safe output.
        let _ = self.limiter.process(&mut [&mut *l, &mut *r]);

        // 4. Hand the block to the device in its layout.
        if channels == 1 {
            for (o, (a, b)) in out.iter_mut().zip(l.iter().zip(r.iter())) {
                *o = 0.5 * (a + b);
            }
        } else {
            for (i, f) in out.chunks_exact_mut(channels).take(frames).enumerate() {
                f[0] = l[i];
                f[1] = r[i];
                f[2..].fill(0.0);
            }
        }

        // 5. Publish.
        self.frame += frames as u64;
        let played = self.player.stats();
        let late = played.late_events + played.late_splices + played.overflowed;
        let shared = &self.shared;
        shared.trouble.store(rig.trouble + late, Ordering::Relaxed);
        shared.reduction_bits.fetch_max(
            self.limiter.gain_reduction_db().max(0.0).to_bits(),
            Ordering::Relaxed,
        );
        shared.frames.store(self.frame, Ordering::Release);
    }
}

/// The [`Process`] given to the device. It builds the engine when the grant is known.
struct Deferred {
    log: bool,
    ready: mpsc::Sender<Result<Control, String>>,
    audio: Option<Audio>,
}

impl Process for Deferred {
    fn prepare(&mut self, granted: &Granted) {
        // The opening thread, not the audio thread: allocating is fine here.
        let built = build(self.log, granted.rate, granted.max_frames_per_call);
        let (control, audio) = match built {
            Ok((control, audio)) => (Ok(control), Some(audio)),
            Err(error) => (Err(error), None),
        };
        self.audio = audio;
        let _ = self.ready.send(control);
    }

    fn process(&mut self, io: &mut Io<'_>) {
        let channels = io.channels.max(1);
        let Some(audio) = self.audio.as_mut() else {
            io.output.fill(0.0);
            return;
        };
        // A callback larger than the size the device promised is rendered in pieces.
        let most = audio.rig.left.len() * channels;
        for piece in io.output.chunks_mut(most) {
            audio.block(piece, channels);
        }
    }
}

/// A process to open a device with, and the channel the [`Control`] arrives on once the device has granted a rate. With
/// `log`, the audio side writes down what the chain was given on every frame.
pub fn deferred(log: bool) -> (Box<dyn Process>, mpsc::Receiver<Result<Control, String>>) {
    let (ready, arrives) = mpsc::channel();
    let process = Deferred {
        log,
        ready,
        audio: None,
    };
    (Box::new(process), arrives)
}

/// The engine with no device: `aethergate`'s offline renderer runs the same callback on the caller's thread.
///
/// Call [`Control::pump`] before each [`Offline::render`]. The output is stereo, interleaved.
pub fn offline(log: bool, rate: u32, max_frames: u32) -> Result<(Offline, Control), String> {
    let (process, arrives) = deferred(log);
    let renderer = Offline::new(rate, 2, max_frames, process);
    let control = arrives
        .try_recv()
        .map_err(|_| "the engine was not prepared".to_string())??;
    Ok((renderer, control))
}

/// What the sequencer makes room for: the lane of the notes and a lane for each parameter, a region in each.
const CAPS: Caps = Caps {
    lanes: 1 + PARAMETERS,
    regions: 1 + PARAMETERS,
    clips: 0,
    notes: 64,
    points: PARAMETERS * MOST_POINTS,
    scenes: 0,
    slots: 0,
    sources: 0,
    pending_launches: 0,
};

fn build(log: bool, rate: u32, max_frames: u32) -> Result<(Control, Audio), String> {
    let block = max_frames.clamp(MIN_BLOCK, MAX_BLOCK);
    let song = Song::flat();
    // A change takes effect at least three blocks ahead, and events are compiled 100 ms ahead or twice that margin.
    let margin = (3 * Frame::from(block)).max(Frame::from(rate) / 100);
    let config = Config {
        lookahead: (Frame::from(rate) / 10).max(2 * margin),
        margin,
        ..Config::defaults(rate, block, CAPS)
    };
    let map = Arc::new(song.tempo_map(rate)?);
    let mut seq = Sequencer::new(config, map).map_err(why)?;
    let versions = [0; PARAMETERS];
    seq.set_timeline(&song.timeline(&versions), 0)
        .map_err(why)?;
    let whole = LoopRange {
        start: 0,
        end: LENGTH,
    };
    seq.set_loop(Some(whole), 0).map_err(why)?;

    let (to_audio, from_control) = ring::<Event>(EVENT_RING);
    let (hands_in, hands_out) = ring::<Hand>(HAND_RING);
    let (log_in, log_out) = ring::<Applied>(LOG_RING);
    let shared = Arc::new(Shared::default());
    let control = Control {
        rate,
        seq,
        song,
        versions,
        plan: Plan::with_capacity(PLAN_EVENTS),
        sent: 0,
        caught_up: false,
        to_audio,
        hands: hands_in,
        log: log_out,
        shared: Arc::clone(&shared),
    };
    let audio = Audio {
        from_control,
        waiting: None,
        player: Player::new(PlayerCaps {
            queued_events: EVENT_RING,
            held_notes: sound::pattern().len(),
            lanes: 1 + PARAMETERS,
        }),
        rig: Rig {
            moving: std::array::from_fn(|parameter| Moving::new(rate, parameter)),
            chain: Chain::new(rate)?,
            hands: hands_out,
            waiting: None,
            left: vec![0.0; block as usize],
            right: vec![0.0; block as usize],
            log: log.then_some(log_in),
            trouble: 0,
        },
        limiter: Limiter::new(rate, 2, LimiterConfig::SAFETY).map_err(why)?,
        frame: 0,
        shared,
    };
    Ok((control, audio))
}
