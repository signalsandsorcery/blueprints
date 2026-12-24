//! The engine: a control side and an audio side, joined by queues that never lock.
//!
//! ```text
//!  control                                        audio (the device's callback)
//!  ───────                                        ─────────────────────────────
//!  Clip ──► Timeline ──► Sequencer ─── ring ───►  Player ──► Instrument ──► Limiter ──► device
//!  a key pressed by hand ───────────── ring ──────────────►
//! ```
//!
//! [`Control`] owns the `procession` sequencer. [`Control::pump`] compiles the next stretch of events, each stamped with
//! the frame it must sound on. The audio side plays them on an [`Instrument`]. It never allocates, locks or waits.
//!
//! **A change while it plays** is asked for a little ahead of the audio. The sequencer compares what sounds with the new
//! notes: a note that was moved or taken out ends on that frame, one that got a new end ends there, and every other one
//! sounds on. The audio side keeps one voice for each key, so no key can hang.

use std::sync::Arc;
use std::sync::atomic::{AtomicU32, AtomicU64, Ordering};
use std::sync::mpsc;

use aethergate::{Granted, Io, Offline, Process};
use cantrips::limiter::{Limiter, LimiterConfig};
use orrery_time::TempoMap;
use procession::{
    Body, Caps, Config, Event, Frame, LoopRange, PPQ, Plan, Player, PlayerCaps, Sequencer, Ticks,
};
use runecraft_core::handoff::{Consumer, Producer, ring};

use crate::clip::{self, Clip, MOST_NOTES};
use crate::sound::{ElectricPiano, Instrument};

/// Keys, and with them lanes: a lane for each.
const KEYS: usize = 128;
/// Events the ring to the audio side holds.
const EVENT_RING: usize = 4096;
/// Entries of the log ring.
const LOG_RING: usize = 8192;
/// Presses that can wait for the next block.
const HAND_RING: usize = 64;
/// Events the sequencer hands over per compile call.
const PLAN_EVENTS: usize = 512;
/// The smallest and largest block the engine sizes itself for. A larger callback is rendered in pieces.
const MIN_BLOCK: u32 = 64;
const MAX_BLOCK: u32 = 8192;
/// The step while nothing plays.
pub const STOPPED: i32 = -1;

/// What the audio side did, for the self-test.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Heard {
    /// The output frame, counted from the first one the engine rendered.
    pub frame: u64,
    /// Whether the note began or ended.
    pub on: bool,
    /// The key.
    pub key: u8,
    /// The note's number, or 0 for a key pressed by hand.
    pub note: u32,
}

/// What the audio side has done so far.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Stats {
    /// Frames rendered.
    pub frames: u64,
    /// Notes begun.
    pub notes: u64,
    /// Notes that were stolen from, refused, late, dropped or kept waiting. It should stay 0.
    pub trouble: u64,
    /// The most the limiter has turned the output down, in dB.
    pub reduction_db: f32,
}

#[derive(Debug, Default)]
struct Shared {
    frames: AtomicU64,
    notes: AtomicU64,
    trouble: AtomicU64,
    /// The bits of an `f32` that is never negative, so the largest value has the largest bits.
    reduction_bits: AtomicU32,
}

/// A key pressed by hand, or let go with a velocity of 0.
#[derive(Clone, Copy, Debug)]
struct Press {
    key: u8,
    velocity: u8,
}

/// The control side. Use it from one thread at a time.
pub struct Control {
    rate: u32,
    seq: Sequencer<TempoMap>,
    clip: Clip,
    looping: bool,
    /// How often the way of the playhead changed other than by going on, and the frame of the last time.
    turns: (i32, Frame),
    plan: Plan,
    sent: usize,
    caught_up: bool,
    to_audio: Producer<Event>,
    by_hand: Producer<Press>,
    log: Consumer<Heard>,
    shared: Arc<Shared>,
}

impl std::fmt::Debug for Control {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Control")
            .field("rate", &self.rate)
            .field("clip", &self.clip)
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

    /// The clip last applied.
    pub fn clip(&self) -> &Clip {
        &self.clip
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
        let tick = self.seq.playhead_at(frame)?;
        (tick < self.clip.length()).then_some(tick)
    }

    /// Ticks from one frame to the next.
    pub fn ticks_per_frame(&self) -> f64 {
        f64::from(self.clip.tempo) * PPQ as f64 / (60.0 * f64::from(self.rate))
    }

    /// A number that changes on every half beat, and wherever the playhead jumps or gets another speed. A page that is
    /// told the tick at each change can draw the playhead between them. [`STOPPED`] while nothing plays.
    pub fn step_at(&self, frame: Frame) -> i32 {
        let Some(tick) = self.tick_at(frame) else {
            return STOPPED;
        };
        let (turns, from) = self.turns;
        let turns = if frame >= from { turns } else { turns - 1 };
        let half = 2 * PPQ / Ticks::from(self.clip.unit);
        // A clip has at most 16 bars of 12 beats.
        (turns & 0xF_FFFF) * 1024 + (tick / half) as i32
    }

    /// Press a key, whether the clip plays or not. False when there is no such key or too many presses are waiting.
    pub fn press(&mut self, key: u8, velocity: u8) -> bool {
        let press = Press {
            key,
            velocity: velocity.clamp(1, 127),
        };
        usize::from(key) < KEYS && self.by_hand.push(press).is_ok()
    }

    /// Let a key go that was pressed.
    pub fn let_go(&mut self, key: u8) -> bool {
        usize::from(key) < KEYS && self.by_hand.push(Press { key, velocity: 0 }).is_ok()
    }

    /// Make `next` the clip. Returns the frame from which it is heard, a little ahead of the audio. While it plays, it
    /// plays on from the same place. If that place is gone it goes to the start, or stops if it does not play in a loop.
    pub fn apply(&mut self, next: &Clip) -> Result<Frame, String> {
        if !next.is_sound() {
            return Err("this is not a clip that can be played".into());
        }
        let at = self.earliest();
        let gone = self
            .seq
            .playhead_at(at)
            .is_some_and(|tick| tick >= next.length());
        if gone {
            self.seq.stop(at).map_err(why)?;
        }
        let timing = |clip: &Clip| (clip.tempo, clip.beats, clip.unit);
        if timing(next) != timing(&self.clip) {
            let map = Arc::new(next.tempo_map(self.rate)?);
            self.seq.set_time_map(map, at).map_err(why)?;
        }
        let report = self.seq.set_timeline(&next.timeline(), at).map_err(why)?;
        let other_way = gone || timing(next) != timing(&self.clip);
        let other_length = next.length() != self.clip.length();
        self.clip.clone_from(next);
        if other_length {
            self.set_range(at)?;
        }
        if gone && self.looping {
            self.seq.seek(0, at).map_err(why)?;
            self.seq.play(at).map_err(why)?;
        }
        if other_way {
            self.turn(report.effective);
        }
        self.pump()?;
        Ok(report.effective)
    }

    /// The playhead goes another way from this frame on.
    fn turn(&mut self, from: Frame) {
        self.turns = (self.turns.0 + 1, from);
    }

    fn set_range(&mut self, at: Frame) -> Result<(), String> {
        let whole = LoopRange {
            start: 0,
            end: self.clip.length(),
        };
        let range = self.looping.then_some(whole);
        self.seq.set_loop(range, at).map_err(why)?;
        Ok(())
    }

    /// Whether it begins again at the end. If not, it stops there.
    pub fn set_looping(&mut self, looping: bool) -> Result<(), String> {
        self.looping = looping;
        self.set_range(self.earliest())?;
        self.pump()
    }

    /// Play from a tick, also while it plays. Returns the frame that tick sounds on.
    pub fn play(&mut self, from: Ticks) -> Result<Frame, String> {
        if !(0..self.clip.length()).contains(&from) {
            return Err("it does not play from there".into());
        }
        let at = self.earliest();
        self.seq.seek(from, at).map_err(why)?;
        let report = self.seq.play(at).map_err(why)?;
        self.turn(report.effective);
        self.pump()?;
        Ok(report.effective)
    }

    /// Stop. What sounds falls away. Returns the frame it stops on.
    pub fn stop(&mut self) -> Result<Frame, String> {
        self.stop_at(0)
    }

    /// Stop on output frame `frame`, or as soon as a change can be heard if that is later.
    pub fn stop_at(&mut self, frame: Frame) -> Result<Frame, String> {
        let at = frame.max(self.earliest());
        let report = self.seq.stop(at).map_err(why)?;
        self.pump()?;
        Ok(report.effective)
    }

    /// Compile events up to the lookahead and send them to the audio side.
    ///
    /// Call it every few milliseconds. It never allocates. When the ring is full it stops and carries on at the next
    /// call, in order.
    pub fn pump(&mut self) -> Result<(), String> {
        let now = self.now();
        // Without a loop it runs on into the nothing behind the end, until it is stopped here.
        let next = self.seq.earliest(now);
        let over = |tick| tick >= self.clip.length();
        if !self.looping && self.seq.is_playing() && self.seq.playhead_at(next).is_some_and(over) {
            self.seq.stop(next).map_err(why)?;
        }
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
    pub fn take_log(&mut self, into: &mut Vec<Heard>) {
        while let Some(heard) = self.log.pop() {
            into.push(heard);
        }
    }

    /// What the audio side has done so far.
    pub fn stats(&self) -> Stats {
        let s = &self.shared;
        Stats {
            frames: s.frames.load(Ordering::Acquire),
            notes: s.notes.load(Ordering::Relaxed),
            trouble: s.trouble.load(Ordering::Relaxed),
            reduction_db: f32::from_bits(s.reduction_bits.load(Ordering::Relaxed)),
        }
    }
}

/// A key pressed by hand.
#[derive(Clone, Copy)]
struct Pressed {
    /// The number that the instrument knows its note by.
    id: u64,
    /// The frame it began on, and the one it ends on once it is let go.
    from: u64,
    until: Option<u64>,
}

/// The notes that sound, as the audio side knows them.
struct Voices {
    instrument: Box<dyn Instrument>,
    next: u64,
    /// For each key the note's number in the clip, and the one that the instrument knows it by.
    held: [Option<(u32, u64)>; KEYS],
    /// The keys pressed by hand.
    hand: [Option<Pressed>; KEYS],
    /// How long such a key sounds at least, in frames. A press and its release can come together, before the next block:
    /// a quick tap while the page is busy. Without this it would be silent.
    least: u64,
    log: Option<Producer<Heard>>,
    notes: u64,
    trouble: u64,
}

impl Voices {
    fn start(&mut self, key: u8, velocity: f32, at: usize) -> u64 {
        self.next += 1;
        let begun = self.instrument.note_on(self.next, key, velocity, at);
        self.notes += 1;
        self.trouble += u64::from(!begun);
        self.next
    }

    fn log(&mut self, heard: Heard) {
        if let Some(log) = self.log.as_mut()
            && log.push(heard).is_err()
        {
            self.trouble += 1;
        }
    }

    /// Take a press or a release in at the start of the block that begins with frame `now`.
    fn press(&mut self, press: Press, now: u64) {
        let key = usize::from(press.key);
        if press.velocity == 0 {
            if let Some(pressed) = &mut self.hand[key] {
                pressed.until = Some(now.max(pressed.from + self.least));
            }
            return;
        }
        if let Some(pressed) = self.hand[key].take() {
            self.instrument.note_off(pressed.id, 0);
        }
        // As loud as a note of the clip with this velocity.
        let velocity = f32::from(clip::strength(press.velocity)) / 65_535.0;
        self.hand[key] = Some(Pressed {
            id: self.start(press.key, velocity, 0),
            from: now,
            until: None,
        });
    }

    /// End the keys let go whose time is over in this block.
    fn let_go(&mut self, now: u64, frames: usize) {
        for hand in &mut self.hand {
            let over = |pressed: &mut Pressed| {
                pressed
                    .until
                    .is_some_and(|until| until < now + frames as u64)
            };
            if let Some(Pressed {
                id,
                until: Some(until),
                ..
            }) = hand.take_if(over)
            {
                self.instrument.note_off(id, (until - now) as usize);
            }
        }
    }

    /// The clip begins a note.
    fn on(&mut self, heard: Heard, velocity: f32, at: usize) {
        // The sequencer has ended the note before on this key. If it ever had not, this would.
        if let Some((note, _)) = self.held[usize::from(heard.key)] {
            self.off(
                Heard {
                    on: false,
                    note,
                    ..heard
                },
                at,
            );
            self.trouble += 1;
        }
        let id = self.start(heard.key, velocity, at);
        self.held[usize::from(heard.key)] = Some((heard.note, id));
        self.log(heard);
    }

    /// The clip ends a note.
    fn off(&mut self, heard: Heard, at: usize) {
        let held = &mut self.held[usize::from(heard.key)];
        if let Some((_, id)) = held.take_if(|(note, _)| *note == heard.note) {
            self.instrument.note_off(id, at);
            self.log(heard);
        }
    }
}

/// The audio side: everything the callback touches.
struct Audio {
    from_control: Consumer<Event>,
    by_hand: Consumer<Press>,
    /// An event taken from the ring that the player had no room for yet.
    waiting: Option<Event>,
    player: Player,
    voices: Voices,
    limiter: Limiter,
    left: Vec<f32>,
    right: Vec<f32>,
    frame: u64,
    shared: Arc<Shared>,
}

impl Audio {
    /// Render one block of at most `left.len()` frames into `out` (interleaved, `channels` wide).
    fn block(&mut self, out: &mut [f32], channels: usize) {
        let frames = (out.len() / channels).min(self.left.len());
        let start = self.frame;
        let voices = &mut self.voices;

        // 1. Take what the control side sent. The player sorts it by frame.
        while let Some(event) = self.waiting.take().or_else(|| self.from_control.pop()) {
            if self.player.push(event).is_err() {
                self.waiting = Some(event);
                voices.trouble += 1;
                break;
            }
        }

        // 2. Keys pressed by hand, then the notes that begin or end in this block, each at its offset.
        while let Some(press) = self.by_hand.pop() {
            voices.press(press, start);
        }
        voices.let_go(start, frames);
        self.player
            .render(start, frames as u32, &mut |offset: u32, event: &Event| {
                let at = offset as usize;
                let frame = start + u64::from(offset);
                match event.body {
                    Body::NoteOn {
                        region,
                        key,
                        velocity,
                        ..
                    } => {
                        let heard = Heard {
                            frame,
                            on: true,
                            key,
                            note: region.0,
                        };
                        voices.on(heard, f32::from(velocity) / 65_535.0, at);
                    }
                    Body::NoteOff { lane, region, .. } => {
                        let heard = Heard {
                            frame,
                            on: false,
                            key: lane.0 as u8,
                            note: region.0,
                        };
                        voices.off(heard, at);
                    }
                    _ => {}
                }
            });

        // 3. Let the instrument play, then keep its sound under the ceiling.
        let (l, r) = (&mut self.left[..frames], &mut self.right[..frames]);
        voices.instrument.render(l, r);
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
        shared.notes.store(voices.notes, Ordering::Relaxed);
        shared
            .trouble
            .store(voices.trouble + late, Ordering::Relaxed);
        shared.reduction_bits.fetch_max(
            self.limiter.gain_reduction_db().max(0.0).to_bits(),
            Ordering::Relaxed,
        );
        shared.frames.store(self.frame, Ordering::Release);
    }
}

/// Makes an instrument for a sample rate. It is called before any sound, so it may take its time and allocate.
pub type MakeInstrument = fn(u32) -> Box<dyn Instrument>;

/// The [`Process`] given to the device. It builds the engine when the grant is known.
struct Deferred {
    log: bool,
    make: MakeInstrument,
    ready: mpsc::Sender<Result<Control, String>>,
    audio: Option<Audio>,
}

impl Process for Deferred {
    fn prepare(&mut self, granted: &Granted) {
        // The opening thread, not the audio thread: allocating is fine here.
        let instrument = (self.make)(granted.rate);
        let built = build(
            self.log,
            instrument,
            granted.rate,
            granted.max_frames_per_call,
        );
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
        let most = audio.left.len() * channels;
        for piece in io.output.chunks_mut(most) {
            audio.block(piece, channels);
        }
    }
}

/// A process to open a device with, and the channel the [`Control`] arrives on once the device has granted a rate. With
/// `log`, the audio side writes down every note.
pub fn deferred(log: bool) -> (Box<dyn Process>, mpsc::Receiver<Result<Control, String>>) {
    deferred_with(log, |rate| Box::new(ElectricPiano::new(rate)))
}

/// The same with an instrument of your own.
pub fn deferred_with(
    log: bool,
    make: MakeInstrument,
) -> (Box<dyn Process>, mpsc::Receiver<Result<Control, String>>) {
    let (ready, arrives) = mpsc::channel();
    let process = Deferred {
        log,
        make,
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

/// What the sequencer makes room for: a lane for each key, and a region for each note.
const CAPS: Caps = Caps {
    lanes: KEYS,
    regions: MOST_NOTES,
    clips: 0,
    notes: MOST_NOTES,
    points: 0,
    scenes: 0,
    slots: 0,
    sources: 0,
    pending_launches: 2 * KEYS,
};

fn build(
    log: bool,
    instrument: Box<dyn Instrument>,
    rate: u32,
    max_frames: u32,
) -> Result<(Control, Audio), String> {
    let block = max_frames.clamp(MIN_BLOCK, MAX_BLOCK);
    let clip = Clip::empty();
    // A change takes effect at least three blocks ahead, and events are compiled 100 ms ahead or twice that margin.
    let margin = (3 * Frame::from(block)).max(Frame::from(rate) / 100);
    let config = Config {
        lookahead: (Frame::from(rate) / 10).max(2 * margin),
        margin,
        ..Config::defaults(rate, block, CAPS)
    };
    let map = Arc::new(clip.tempo_map(rate)?);
    let seq = Sequencer::new(config, map).map_err(why)?;

    let (to_audio, from_control) = ring::<Event>(EVENT_RING);
    let (press, by_hand) = ring::<Press>(HAND_RING);
    let (log_in, log_out) = ring::<Heard>(LOG_RING);
    let shared = Arc::new(Shared::default());
    let mut control = Control {
        rate,
        seq,
        clip,
        looping: true,
        turns: (0, 0),
        plan: Plan::with_capacity(PLAN_EVENTS),
        sent: 0,
        caught_up: false,
        to_audio,
        by_hand: press,
        log: log_out,
        shared: Arc::clone(&shared),
    };
    let audio = Audio {
        from_control,
        by_hand,
        waiting: None,
        player: Player::new(PlayerCaps {
            queued_events: EVENT_RING,
            held_notes: KEYS,
            lanes: KEYS,
        }),
        voices: Voices {
            instrument,
            next: 0,
            held: [None; KEYS],
            hand: [None; KEYS],
            least: u64::from(rate) / 50,
            log: log.then_some(log_in),
            notes: 0,
            trouble: 0,
        },
        limiter: Limiter::new(rate, 2, LimiterConfig::SAFETY).map_err(why)?,
        left: vec![0.0; block as usize],
        right: vec![0.0; block as usize],
        frame: 0,
        shared,
    };
    control.set_range(0)?;
    Ok((control, audio))
}
