//! The engine: a control side and an audio side, joined by a queue that never locks.
//!
//! ```text
//!  control thread                                 audio thread (the device's callback)
//!  ──────────────                                 ───────────────────────────────────
//!  Pattern ──► Timeline ──► Sequencer             Player ──► sampler Pool ──► Limiter ──► device
//!                              │ events with                ▲
//!                              │ exact frames               │
//!                              └──────── ring ──────────────┘
//!  pads, choice of sounds ──────────── ring ──────────────► Kit
//! ```
//!
//! **The control side** ([`Control`]) owns the `procession` sequencer. It turns the pattern into a timeline, and every
//! few milliseconds ([`Control::pump`]) it compiles the next stretch of events, each stamped with the output frame it
//! must sound on, and pushes them into a `runecraft-core` ring.
//!
//! **The audio side** runs inside the device callback. It pops the events, hands them to a `procession` player,
//! and for each block asks the player which events fall in it and at which offset. A note-on starts a voice in the
//! `cantrips` sampler at that offset. The mix goes through the `cantrips` limiter and out. Nothing here allocates,
//! locks or waits.
//!
//! **Another sound for a pad.** Every sample is decoded before audio starts, so choosing one sends only its number through
//! a second ring. A voice holds a handle to the samples it plays, so a hit that is ringing keeps its sound.
//!
//! **Who owns what.** The device owns the sample rate: the engine is built in [`Process::prepare`], when the grant is
//! known, and the control half is sent back through a channel. The audio side owns the frame count. The sequencer
//! owns "which frame is this tick". Nothing else computes a frame.
//!
//! **Changes while playing.** An edit or a tempo change is given to the sequencer with a frame a little ahead of the
//! audio ([`Sequencer::earliest`]). The sequencer answers with the frame it takes effect on and takes back the events
//! it had already sent for later frames. Earlier frames play exactly as they would have.

use std::sync::Arc;
use std::sync::atomic::{AtomicU32, AtomicU64, Ordering};
use std::sync::mpsc;

use aethergate::{Granted, Io, Offline, Process};
use cantrips::limiter::{Limiter, LimiterConfig};
use cantrips::sampler::{Allocation, NoteId as VoiceId, NoteOn, Pool, SamplerConfig};
use orrery_time::TempoMap;
use procession::{
    Body, Caps, ChangeReport, Config, Event, Frame, LoopRange, Plan, Player, PlayerCaps, Sequencer,
    Ticks,
};
use runecraft_core::handoff::{Consumer, Producer, ring};

use crate::kit::{BASE_KEY, KITS, Kit, PADS, SAMPLES, Sound, Sounds};
use crate::pattern::{Pattern, Step};

/// Events the ring holds between the two threads.
const EVENT_RING: usize = 4096;
/// Hits the log ring holds until the control side reads them.
const HIT_RING: usize = 8192;
/// Taps and choices of sounds that can wait for the audio side, which takes them at its next block.
const HAND_RING: usize = 64;
/// Events the sequencer hands over per compile call.
const PLAN_EVENTS: usize = 512;
/// The smallest and largest block the engine sizes itself for. A larger callback is rendered in pieces.
const MIN_BLOCK: u32 = 64;
const MAX_BLOCK: u32 = 8192;

/// How the engine is built.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Settings {
    /// Sounds that can ring at once. When all are busy the oldest is faded out and counted as a steal.
    pub voices: usize,
    /// The highest output level, in dBFS.
    pub ceiling_db: f32,
    /// Keep a log of every hit and the frame it sounded on. The self-test reads it; the live app leaves it off.
    pub log_hits: bool,
}

impl Default for Settings {
    fn default() -> Settings {
        Settings {
            voices: 96,
            ceiling_db: LimiterConfig::SAFETY.ceiling_db,
            log_hits: false,
        }
    }
}

/// One hit as the audio side played it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Hit {
    /// The output frame of its first sample, counted from the first frame the engine rendered.
    pub frame: u64,
    /// The pad.
    pub pad: u8,
    /// Which of the pad's sounds: a sample's number, or [`crate::kit::SYNTH`].
    pub sound: u8,
    /// The sequencer velocity.
    pub velocity: u16,
}

/// What the audio side has done so far.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Stats {
    /// Frames rendered.
    pub frames: u64,
    /// Hits started.
    pub hits: u64,
    /// Hits that took a voice from a sound still ringing.
    pub steals: u64,
    /// Hits the sampler refused.
    pub refused: u64,
    /// Events that reached the audio side after their frame.
    pub late_events: u64,
    /// Changes that reached the audio side after the frame they take effect on.
    pub late_changes: u64,
    /// Note starts the player dropped because its tables were full.
    pub overflowed: u64,
    /// Blocks in which the player's queue was full and an event had to wait.
    pub waits: u64,
    /// Hits not logged because the log was full.
    pub log_dropped: u64,
    /// The most the limiter has turned the output down, in dB. 0 means it never acted.
    pub reduction_db: f32,
}

/// Numbers the audio side publishes. Only atomics: reading them never blocks the callback.
#[derive(Debug, Default)]
struct Shared {
    frames: AtomicU64,
    hits: AtomicU64,
    steals: AtomicU64,
    refused: AtomicU64,
    late_events: AtomicU64,
    late_changes: AtomicU64,
    overflowed: AtomicU64,
    waits: AtomicU64,
    log_dropped: AtomicU64,
    /// The bits of an `f32` that is never negative, so the largest value has the largest bits.
    reduction_bits: AtomicU32,
}

/// What [`Control::apply`] changed, and from which frame.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Applied {
    /// The tempo or meter changed.
    pub tempo: Option<ChangeReport>,
    /// The steps, the swing or the meter changed.
    pub steps: Option<ChangeReport>,
    /// The meter changed while playing, so the bar started again.
    pub restarted: bool,
}

/// What is done by hand and has no frame: it counts from the start of the next block.
#[derive(Clone, Copy, Debug)]
enum ByHand {
    /// Strike a pad.
    Tap { pad: u8, velocity: u16 },
    /// Choose the sounds of the hits that follow.
    Choose(Sounds),
}

/// The control side. Use it from one thread at a time (put it in a `Mutex` to share it).
pub struct Control {
    rate: u32,
    seq: Sequencer<TempoMap>,
    map: Arc<TempoMap>,
    pattern: Pattern,
    installed: bool,
    version: u32,
    plan: Plan,
    sent: usize,
    caught_up: bool,
    to_audio: Producer<Event>,
    by_hand: Producer<ByHand>,
    sounds: Sounds,
    hits: Consumer<Hit>,
    shared: Arc<Shared>,
}

impl std::fmt::Debug for Control {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Control")
            .field("rate", &self.rate)
            .field("pattern", &self.pattern)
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

    /// The pattern last applied.
    pub fn pattern(&self) -> &Pattern {
        &self.pattern
    }

    /// The tempo map in use.
    pub fn map(&self) -> &Arc<TempoMap> {
        &self.map
    }

    /// Frames the audio side has rendered.
    pub fn now(&self) -> Frame {
        self.shared.frames.load(Ordering::Acquire)
    }

    /// The first output frame a change made now can be heard on.
    pub fn earliest(&self) -> Frame {
        self.seq.earliest(self.now())
    }

    /// Whether the transport is running.
    pub fn is_playing(&self) -> bool {
        self.seq.is_playing()
    }

    /// The first tick that sounds at or after an output frame, while playing.
    pub fn playhead_at(&self, frame: Frame) -> Option<Ticks> {
        self.seq.playhead_at(frame)
    }

    /// The step sounding on an output frame, while playing. A step sounds from its own frame until the next one's.
    ///
    /// The frames are the sequencer's: this only asks which tick it plays there. The pattern last applied says which
    /// step that tick is in.
    pub fn step_at(&self, frame: Frame) -> Option<usize> {
        // The last tick at or before this frame is the one before the first tick after it. At a slow tempo some frames
        // have no tick of their own, and then both questions have the same answer.
        let first = self.seq.playhead_at(frame)?;
        let next = self.seq.playhead_at(frame + 1).unwrap_or(first + 1);
        let tick = if next < first {
            first // The bar starts again on the next frame, and `first` still sounds on this one.
        } else if next == 0 {
            self.pattern.meter.bar_ticks() - 1 // The same, but no tick sounds on this one.
        } else {
            next - 1
        };
        Some(self.pattern.step_of(tick))
    }

    /// Strike a pad now, playing or not. It sounds at the start of the next block the device asks for.
    ///
    /// Returns false when that pad does not exist or too many taps are waiting.
    pub fn tap(&mut self, pad: usize, step: Step) -> bool {
        pad < PADS
            && step != Step::Off
            && self
                .by_hand
                .push(ByHand::Tap {
                    pad: pad as u8,
                    velocity: step.velocity(),
                })
                .is_ok()
    }

    /// The sounds last chosen.
    pub fn sounds(&self) -> &Sounds {
        &self.sounds
    }

    /// Choose the sound of every pad, playing or not. Hits from the start of the next block on have the new sounds, and
    /// what is ringing rings out with the old ones. A [`Control::tap`] after this already has the new sound.
    ///
    /// Every sound is in memory from the start, so this sends eight numbers and loads nothing. Returns false when a
    /// number is not a sound's or too much is waiting.
    pub fn choose(&mut self, sounds: Sounds) -> bool {
        let known = sounds.iter().all(|n| usize::from(*n) <= SAMPLES);
        let sent = known && self.by_hand.push(ByHand::Choose(sounds)).is_ok();
        if sent {
            self.sounds = sounds;
        }
        sent
    }

    /// Make `next` the pattern, from a frame a little ahead of the audio.
    ///
    /// Only what differs is sent to the sequencer: a tempo change replaces the tempo map, and a change of steps or
    /// swing replaces the notes. Both keep the bar where it is. A change of meter starts the bar again.
    pub fn apply(&mut self, next: &Pattern) -> Result<Applied, String> {
        let next = next.with_tempo(next.milli_bpm).with_swing(next.swing);
        let at = self.seq.earliest(self.now());
        let first = !self.installed;
        let new_meter = first || next.meter != self.pattern.meter;
        let was_playing = self.seq.is_playing();
        let mut applied = Applied::default();

        if new_meter && was_playing {
            self.seq.stop(at).map_err(why)?;
        }
        if new_meter || next.milli_bpm != self.pattern.milli_bpm {
            let map = Arc::new(next.tempo_map(self.rate)?);
            applied.tempo = Some(self.seq.set_time_map(Arc::clone(&map), at).map_err(why)?);
            self.map = map;
        }
        if new_meter || next.swing != self.pattern.swing || next.steps != self.pattern.steps {
            self.version = self.version.wrapping_add(1);
            let timeline = next.timeline(self.version);
            applied.steps = Some(self.seq.set_timeline(&timeline, at).map_err(why)?);
        }
        if new_meter {
            // The loop is the bar. Go back to its start first: a loop that ends behind the playhead would wait.
            self.seq.seek(0, at).map_err(why)?;
            let bar = LoopRange {
                start: 0,
                end: next.meter.bar_ticks(),
            };
            self.seq.set_loop(Some(bar), at).map_err(why)?;
            if was_playing {
                self.seq.play(at).map_err(why)?;
                applied.restarted = true;
            }
        }
        self.pattern = next;
        self.installed = true;
        self.pump()?;
        Ok(applied)
    }

    /// Start the transport. The report's `effective` is the frame the bar's first tick sounds on.
    pub fn play(&mut self) -> Result<ChangeReport, String> {
        if !self.installed {
            let pattern = self.pattern;
            self.apply(&pattern)?;
        }
        let at = self.seq.earliest(self.now());
        let report = self.seq.play(at).map_err(why)?;
        self.pump()?;
        Ok(report)
    }

    /// Stop the transport and go back to the start of the bar. Sounds already started ring out.
    pub fn stop(&mut self) -> Result<ChangeReport, String> {
        let at = self.seq.earliest(self.now());
        let report = self.seq.stop(at).map_err(why)?;
        self.seq.seek(0, at).map_err(why)?;
        self.pump()?;
        Ok(report)
    }

    /// Stop the transport on output frame `frame`, or as soon as a change can be heard if that is later. An offline
    /// render uses it to end on a bar line.
    pub fn stop_at(&mut self, frame: Frame) -> Result<ChangeReport, String> {
        let at = frame.max(self.seq.earliest(self.now()));
        let report = self.seq.stop(at).map_err(why)?;
        self.pump()?;
        Ok(report)
    }

    /// Compile events up to the lookahead and send them to the audio side.
    ///
    /// Call it every few milliseconds, and after every change. It never allocates. When the ring is full it stops
    /// and carries on at the next call, in order.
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

    /// Move the hits logged so far into `into`, oldest first. Empty unless [`Settings::log_hits`] is on.
    pub fn take_hits(&mut self, into: &mut Vec<Hit>) {
        while let Some(hit) = self.hits.pop() {
            into.push(hit);
        }
    }

    /// What the audio side has done so far.
    pub fn stats(&self) -> Stats {
        let s = &self.shared;
        Stats {
            frames: s.frames.load(Ordering::Acquire),
            hits: s.hits.load(Ordering::Relaxed),
            steals: s.steals.load(Ordering::Relaxed),
            refused: s.refused.load(Ordering::Relaxed),
            late_events: s.late_events.load(Ordering::Relaxed),
            late_changes: s.late_changes.load(Ordering::Relaxed),
            overflowed: s.overflowed.load(Ordering::Relaxed),
            waits: s.waits.load(Ordering::Relaxed),
            log_dropped: s.log_dropped.load(Ordering::Relaxed),
            reduction_db: f32::from_bits(s.reduction_bits.load(Ordering::Relaxed)),
        }
    }
}

/// The audio side: everything the callback touches.
struct Audio {
    kit: Kit,
    from_control: Consumer<Event>,
    by_hand: Consumer<ByHand>,
    /// An event taken from the ring that the player had no room for yet.
    held: Option<Event>,
    player: Player,
    pool: Pool<Sound>,
    limiter: Limiter,
    left: Vec<f32>,
    right: Vec<f32>,
    frame: u64,
    next_voice: u64,
    hit_log: Option<Producer<Hit>>,
    shared: Arc<Shared>,
}

impl Audio {
    /// Render one block of at most `left.len()` frames into `out` (interleaved, `channels` wide).
    fn block(&mut self, out: &mut [f32], channels: usize) {
        let frames = (out.len() / channels.max(1)).min(self.left.len());
        let Audio {
            kit,
            from_control,
            by_hand,
            held,
            player,
            pool,
            limiter,
            left,
            right,
            frame,
            next_voice,
            hit_log,
            shared,
        } = self;

        // 1. Take what the control side sent. The player sorts it by frame.
        while let Some(event) = held.take().or_else(|| from_control.pop()) {
            if player.push(event).is_err() {
                *held = Some(event);
                shared.waits.fetch_add(1, Ordering::Relaxed);
                break;
            }
        }

        // 2. Start a voice for every tap, and for every note-on in this block at its offset.
        let start = *frame;
        let (mut hits, mut steals, mut refused, mut unlogged) = (0u64, 0u64, 0u64, 0u64);
        let mut strike = |kit: &Kit, offset: u32, pad: usize, velocity: u16| {
            // Every hit is its own voice: a new hit never cuts the one before it on the same pad.
            let id = VoiceId(*next_voice);
            *next_voice += 1;
            let started = match pool.note_on(
                id,
                kit.sound(pad),
                &kit.note(pad, velocity),
                offset as usize,
            ) {
                Ok(NoteOn::Started(Allocation::Free)) => true,
                Ok(NoteOn::Started(_)) => {
                    steals += 1;
                    true
                }
                Ok(NoteOn::Silent(sound)) => {
                    drop(sound);
                    false
                }
                Err(rejected) => {
                    refused += 1;
                    drop(rejected);
                    false
                }
            };
            if started {
                hits += 1;
                let hit = Hit {
                    frame: start + u64::from(offset),
                    pad: pad as u8,
                    sound: kit.chosen(pad),
                    velocity,
                };
                if let Some(log) = hit_log.as_mut()
                    && log.push(hit).is_err()
                {
                    unlogged += 1;
                }
            }
        };
        while let Some(done) = by_hand.pop() {
            match done {
                ByHand::Tap { pad, velocity } => strike(kit, 0, usize::from(pad), velocity),
                ByHand::Choose(sounds) => kit.choose(sounds),
            }
        }
        player.render(start, frames as u32, &mut |offset: u32, event: &Event| {
            let Body::NoteOn { key, velocity, .. } = event.body else {
                return;
            };
            let pad = usize::from(key.wrapping_sub(BASE_KEY));
            if pad < PADS {
                strike(kit, offset, pad, velocity);
            }
        });

        // 3. Mix the voices, then keep the sum under the ceiling.
        let (l, r) = (&mut left[..frames], &mut right[..frames]);
        if pool.process(&mut [&mut *l, &mut *r]).is_err() {
            l.fill(0.0);
            r.fill(0.0);
        }
        // A finished voice hands its sound back. The kit keeps one handle to each, so this drop frees nothing.
        pool.try_drain_finished(|sound| {
            drop(sound);
            Ok(())
        });
        // On an error the limiter has silenced the buffers, which is the safe output.
        let _ = limiter.process(&mut [&mut *l, &mut *r]);

        // 4. Hand the block to the device in its layout.
        match channels {
            0 => {}
            1 => {
                for (o, (a, b)) in out.iter_mut().zip(l.iter().zip(r.iter())) {
                    *o = 0.5 * (a + b);
                }
            }
            _ => {
                for (i, f) in out.chunks_exact_mut(channels).take(frames).enumerate() {
                    f[0] = l[i];
                    f[1] = r[i];
                    f[2..].fill(0.0);
                }
            }
        }

        // 5. Publish.
        *frame += frames as u64;
        let played = player.stats();
        shared.hits.fetch_add(hits, Ordering::Relaxed);
        shared.steals.fetch_add(steals, Ordering::Relaxed);
        shared.refused.fetch_add(refused, Ordering::Relaxed);
        shared.log_dropped.fetch_add(unlogged, Ordering::Relaxed);
        shared
            .late_events
            .store(played.late_events, Ordering::Relaxed);
        shared
            .late_changes
            .store(played.late_splices, Ordering::Relaxed);
        shared
            .overflowed
            .store(played.overflowed, Ordering::Relaxed);
        shared.reduction_bits.fetch_max(
            limiter.gain_reduction_db().max(0.0).to_bits(),
            Ordering::Relaxed,
        );
        shared.frames.store(*frame, Ordering::Release);
    }
}

/// The [`Process`] given to the device. It builds the engine when the grant is known.
struct Deferred {
    settings: Settings,
    ready: mpsc::Sender<Result<Control, String>>,
    audio: Option<Audio>,
}

impl Process for Deferred {
    fn prepare(&mut self, granted: &Granted) {
        // The opening thread, not the audio thread: allocating is fine here.
        match build(&self.settings, granted.rate, granted.max_frames_per_call) {
            Ok((control, audio)) => {
                self.audio = Some(audio);
                let _ = self.ready.send(Ok(control));
            }
            Err(error) => {
                self.audio = None;
                let _ = self.ready.send(Err(error));
            }
        }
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

/// A process to open a device with, and the channel the [`Control`] arrives on once the device has granted a rate.
///
/// ```ignore
/// let (process, ready) = drum_machine::engine::deferred(Settings::default());
/// let stream = host.open(&OpenRequest::new(Direction::Output), process)?;
/// let mut control = ready.recv()??;
/// ```
///
/// If the device is granted again later (a new rate), a new `Control` arrives on the same channel and replaces the
/// old one.
pub fn deferred(settings: Settings) -> (Box<dyn Process>, mpsc::Receiver<Result<Control, String>>) {
    let (ready, arrives) = mpsc::channel();
    (
        Box::new(Deferred {
            settings,
            ready,
            audio: None,
        }),
        arrives,
    )
}

/// The engine with no device: `aethergate`'s offline renderer runs the same callback on the caller's thread.
///
/// Call [`Control::pump`] before each [`Offline::render`]. The output is stereo, interleaved.
pub fn offline(
    settings: Settings,
    rate: u32,
    max_frames: u32,
) -> Result<(Offline, Control), String> {
    let (process, arrives) = deferred(settings);
    let renderer = Offline::new(rate, 2, max_frames, process);
    let control = arrives
        .try_recv()
        .map_err(|_| "the engine was not prepared".to_string())??;
    Ok((renderer, control))
}

fn build(settings: &Settings, rate: u32, max_frames: u32) -> Result<(Control, Audio), String> {
    let block = max_frames.clamp(MIN_BLOCK, MAX_BLOCK);
    let pattern = Pattern::empty();
    let map = Arc::new(pattern.tempo_map(rate)?);

    // A change takes effect at least three blocks ahead, and events are compiled 100 ms ahead or twice that margin.
    let margin = (3 * Frame::from(block)).max(Frame::from(rate) / 100);
    let config = Config {
        lookahead: (Frame::from(rate) / 10).max(2 * margin),
        margin,
        ..Config::defaults(rate, block, Caps::fitting(&Pattern::full().timeline(0)))
    };
    let seq = Sequencer::new(config, Arc::clone(&map)).map_err(why)?;

    let (to_audio, from_control) = ring::<Event>(EVENT_RING);
    let (hand, by_hand) = ring::<ByHand>(HAND_RING);
    let (hit_log, hits) = ring::<Hit>(HIT_RING);
    let shared = Arc::new(Shared::default());
    let limiter = Limiter::new(
        rate,
        2,
        LimiterConfig {
            ceiling_db: settings.ceiling_db,
            ..LimiterConfig::SAFETY
        },
    )
    .map_err(why)?;

    let control = Control {
        rate,
        seq,
        map,
        pattern,
        installed: false,
        version: 0,
        plan: Plan::with_capacity(PLAN_EVENTS),
        sent: 0,
        caught_up: false,
        to_audio,
        by_hand: hand,
        sounds: KITS[0].1,
        hits,
        shared: Arc::clone(&shared),
    };
    let audio = Audio {
        kit: Kit::new(rate)?,
        from_control,
        by_hand,
        held: None,
        player: Player::new(PlayerCaps {
            queued_events: EVENT_RING,
            held_notes: 4 * PADS * crate::pattern::MAX_STEPS,
            lanes: 4,
        }),
        pool: Pool::new(rate, settings.voices.max(1), SamplerConfig::DEFAULT),
        limiter,
        left: vec![0.0; block as usize],
        right: vec![0.0; block as usize],
        frame: 0,
        next_voice: 0,
        hit_log: settings.log_hits.then_some(hit_log),
        shared,
    };
    Ok((control, audio))
}
