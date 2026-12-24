//! The engine: a control side and an audio side, joined by queues that never lock.
//!
//! ```text
//!  control                                        audio (the device's callback)
//!  ───────                                        ─────────────────────────────
//!  Song ──► Timeline ──► Sequencer ─── ring ───►  Player ──► sampler Pool ──► Limiter ──► device
//!  a chord pressed by hand ─────────── ring ──────────────►
//! ```
//!
//! [`Control`] owns the `procession` sequencer. [`Control::pump`] compiles the next stretch of events, each stamped with
//! the frame it must sound on. The audio side plays them with a `cantrips` sampler. It never allocates, locks or waits.
//!
//! **A change while it plays** is asked for a little ahead of the audio. Every bar is a region of its own, so a change of
//! one bar does not touch the chord that sounds in another.

use std::sync::Arc;
use std::sync::atomic::{AtomicU32, AtomicU64, Ordering};
use std::sync::mpsc;

use aethergate::{Granted, Io, Offline, Process};
use cantrips::limiter::{Limiter, LimiterConfig};
use cantrips::sampler::{Allocation, Envelope, Note, NoteId, NoteOn, Pool, SamplerConfig};
use orrery_time::TempoMap;
use procession::{
    Body, Caps, Config, Event, Frame, LoopRange, Plan, Player, PlayerCaps, Sequencer, Ticks,
};
use runecraft_core::handoff::{Consumer, Producer, ring};

use crate::song::{CHORDS, MAX_BARS, NOTES, REGIONS, STRONG, Song};
use crate::sound::Sounds;

/// Events the ring to the audio side holds.
const EVENT_RING: usize = 2048;
/// Entries of the log ring.
const LOG_RING: usize = 8192;
/// Presses that can wait for the next block.
const HAND_RING: usize = 32;
/// Events the sequencer hands over per compile call.
const PLAN_EVENTS: usize = 256;
/// Notes that ring at once. Beyond that the oldest is faded out.
const VOICES: usize = 64;
/// The smallest and largest block the engine sizes itself for. A larger callback is rendered in pieces.
const MIN_BLOCK: u32 = 64;
const MAX_BLOCK: u32 = 8192;
/// The most keys one press can strike.
pub const HAND: usize = 5;

/// How the sampler plays a chord's tone: from its start, and when the key is let go it falls away over a third of a
/// second.
pub const TONE: Note = Note {
    envelope: Envelope {
        release_ms: 350.0,
        ..Envelope::GATE
    },
    ..Note::DEFAULT
};

/// How it plays a click: to its end.
pub const CLICK: Note = Note {
    one_shot: true,
    ..Note::DEFAULT
};

/// What the audio side did, for the self-test.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Heard {
    /// The output frame, counted from the first one the engine rendered.
    pub frame: u64,
    /// Whether the note began or was let go.
    pub on: bool,
    /// Whether it is a click.
    pub click: bool,
    /// The key, or the click's number.
    pub key: u8,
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

/// Keys struck by hand at the start of the next block, in place of those struck before. The first `count` count.
#[derive(Clone, Copy, Debug)]
struct Press {
    keys: [u8; HAND],
    count: usize,
}

/// The control side. Use it from one thread at a time.
pub struct Control {
    rate: u32,
    seq: Sequencer<TempoMap>,
    song: Song,
    installed: bool,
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

    /// The beat that sounds on an output frame while it plays, counted through all bars from 0.
    pub fn beat_at(&self, frame: Frame) -> Option<usize> {
        // The last tick at or before this frame is the one before the first tick after it. At a slow tempo some frames
        // have no tick of their own, and then both questions have the same answer.
        let first = self.seq.playhead_at(frame)?;
        let next = self.seq.playhead_at(frame + 1).unwrap_or(first + 1);
        let tick: Ticks = if next < first {
            first // The loop starts again on the next frame, and `first` still sounds on this one.
        } else if next == 0 {
            self.song.ticks() - 1
        } else {
            next - 1
        };
        Some(self.song.beat_of(tick))
    }

    /// Strike these keys now, playing or not, and let go of those struck before. At most [`HAND`] keys. False when there
    /// are more or too many presses are waiting.
    pub fn press(&mut self, keys: &[u8]) -> bool {
        let mut press = Press {
            keys: [0; HAND],
            count: keys.len(),
        };
        let Some(room) = press.keys.get_mut(..keys.len()) else {
            return false;
        };
        room.copy_from_slice(keys);
        self.by_hand.push(press).is_ok()
    }

    /// Make `next` the song, from a frame a little ahead of the audio. While it plays, it plays on from the same place,
    /// or from the first bar if that place is gone.
    pub fn apply(&mut self, next: &Song) -> Result<(), String> {
        let next = next.in_range();
        let first = !self.installed;
        if !first && next == self.song {
            return Ok(());
        }
        let at = self.seq.earliest(self.now());
        let was_playing = self.seq.is_playing();
        let gone = self
            .seq
            .playhead_at(at)
            .is_some_and(|tick| tick >= next.ticks());
        if gone {
            self.seq.stop(at).map_err(why)?;
        }
        let map = Arc::new(next.tempo_map(self.rate)?);
        self.seq.set_time_map(map, at).map_err(why)?;
        self.seq.set_timeline(&next.timeline(), at).map_err(why)?;
        if first || gone || !was_playing {
            self.seq.seek(0, at).map_err(why)?;
        }
        if first || next.ticks() != self.song.ticks() {
            let whole = LoopRange {
                start: 0,
                end: next.ticks(),
            };
            self.seq.set_loop(Some(whole), at).map_err(why)?;
        }
        if gone && was_playing {
            self.seq.play(at).map_err(why)?;
        }
        self.song = next;
        self.installed = true;
        self.pump()
    }

    /// Play from the first bar. Returns the frame its first beat sounds on.
    pub fn play(&mut self) -> Result<Frame, String> {
        if !self.installed {
            let song = self.song;
            self.apply(&song)?;
        }
        let at = self.seq.earliest(self.now());
        let report = self.seq.play(at).map_err(why)?;
        self.pump()?;
        Ok(report.effective)
    }

    /// Stop and go back to the first bar. What sounds falls away.
    pub fn stop(&mut self) -> Result<(), String> {
        self.stop_at(0)
    }

    /// Stop on output frame `frame`, or as soon as a change can be heard if that is later.
    pub fn stop_at(&mut self, frame: Frame) -> Result<(), String> {
        let at = frame.max(self.seq.earliest(self.now()));
        self.seq.stop(at).map_err(why)?;
        self.seq.seek(0, at).map_err(why)?;
        self.pump()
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

/// The voices that sound, as the audio side knows them.
struct Voices {
    pool: Pool<Arc<[f32]>>,
    next: u64,
    /// The voice of each note of each region that is held.
    held: [[Option<NoteId>; NOTES]; REGIONS],
    /// The voices of the last press.
    hand: [Option<NoteId>; HAND],
    log: Option<Producer<Heard>>,
    notes: u64,
    trouble: u64,
}

impl Voices {
    fn start(&mut self, sound: Option<Arc<[f32]>>, note: &Note, at: usize) -> Option<NoteId> {
        let id = NoteId(self.next);
        self.next += 1;
        let started = match self.pool.note_on(id, sound?, note, at) {
            Ok(NoteOn::Started(Allocation::Free)) => true,
            Ok(NoteOn::Started(_)) => {
                self.trouble += 1;
                true
            }
            // What comes back is a handle to a sound the engine keeps, so dropping it frees nothing.
            _ => false,
        };
        self.notes += u64::from(started);
        self.trouble += u64::from(!started);
        started.then_some(id)
    }

    fn note(&mut self, heard: Heard) {
        if let Some(log) = self.log.as_mut()
            && log.push(heard).is_err()
        {
            self.trouble += 1;
        }
    }

    fn press(&mut self, sounds: &Sounds, press: &Press) {
        for voice in self.hand.iter_mut().filter_map(Option::take) {
            self.pool.note_off(voice, 0);
        }
        let how = Note {
            velocity: f32::from(STRONG) / 65_535.0,
            ..TONE
        };
        for (n, key) in press.keys[..press.count].iter().enumerate() {
            self.hand[n] = self.start(sounds.tone(*key), &how, 0);
        }
    }
}

/// The audio side: everything the callback touches.
struct Audio {
    sounds: Sounds,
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
        let (sounds, voices) = (&self.sounds, &mut self.voices);

        // 1. Take what the control side sent. The player sorts it by frame.
        while let Some(event) = self.waiting.take().or_else(|| self.from_control.pop()) {
            if self.player.push(event).is_err() {
                self.waiting = Some(event);
                voices.trouble += 1;
                break;
            }
        }

        // 2. Chords struck by hand, then the notes that begin or end in this block, each at its offset.
        while let Some(press) = self.by_hand.pop() {
            voices.press(sounds, &press);
        }
        self.player
            .render(start, frames as u32, &mut |offset: u32, event: &Event| {
                let at = offset as usize;
                let frame = start + u64::from(offset);
                match event.body {
                    Body::NoteOn {
                        lane,
                        region,
                        note,
                        key,
                        velocity,
                        ..
                    } => {
                        let click = lane != CHORDS;
                        let (sound, how) = match click {
                            false => (sounds.tone(key), TONE),
                            true => (sounds.click(key), CLICK),
                        };
                        let how = Note {
                            velocity: f32::from(velocity) / 65_535.0,
                            ..how
                        };
                        let voice = voices.start(sound, &how, at);
                        voices.held[region.0 as usize][note.0 as usize] = voice;
                        voices.note(Heard {
                            frame,
                            on: true,
                            click,
                            key,
                        });
                    }
                    Body::NoteOff {
                        lane, region, note, ..
                    } if lane == CHORDS => {
                        let held = &mut voices.held[region.0 as usize][note.0 as usize];
                        if let Some(voice) = held.take() {
                            voices.pool.note_off(voice, at);
                            voices.note(Heard {
                                frame,
                                on: false,
                                click: false,
                                key: 0,
                            });
                        }
                    }
                    _ => {}
                }
            });

        // 3. Mix the voices, then keep the sum under the ceiling.
        let (l, r) = (&mut self.left[..frames], &mut self.right[..frames]);
        if voices.pool.process(&mut [&mut *l, &mut *r]).is_err() {
            l.fill(0.0);
            r.fill(0.0);
        }
        // The engine keeps a handle to every sound, so letting go of a finished voice's frees nothing.
        voices.pool.try_drain_finished(|sound| {
            drop(sound);
            Ok(())
        });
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
        let most = audio.left.len() * channels;
        for piece in io.output.chunks_mut(most) {
            audio.block(piece, channels);
        }
    }
}

/// A process to open a device with, and the channel the [`Control`] arrives on once the device has granted a rate. With
/// `log`, the audio side writes down every note.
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

fn build(log: bool, rate: u32, max_frames: u32) -> Result<(Control, Audio), String> {
    let block = max_frames.clamp(MIN_BLOCK, MAX_BLOCK);
    let song = Song::demo();
    // A change takes effect at least three blocks ahead, and events are compiled 100 ms ahead or twice that margin.
    let margin = (3 * Frame::from(block)).max(Frame::from(rate) / 100);
    let config = Config {
        lookahead: (Frame::from(rate) / 10).max(2 * margin),
        margin,
        ..Config::defaults(rate, block, Caps::fitting(&Song::fullest().timeline()))
    };
    let seq = Sequencer::new(config, Arc::new(song.tempo_map(rate)?)).map_err(why)?;

    let (to_audio, from_control) = ring::<Event>(EVENT_RING);
    let (press, by_hand) = ring::<Press>(HAND_RING);
    let (log_in, log_out) = ring::<Heard>(LOG_RING);
    let shared = Arc::new(Shared::default());
    let control = Control {
        rate,
        seq,
        song,
        installed: false,
        plan: Plan::with_capacity(PLAN_EVENTS),
        sent: 0,
        caught_up: false,
        to_audio,
        by_hand: press,
        log: log_out,
        shared: Arc::clone(&shared),
    };
    let audio = Audio {
        sounds: Sounds::new(rate),
        from_control,
        by_hand,
        waiting: None,
        player: Player::new(PlayerCaps {
            queued_events: EVENT_RING,
            held_notes: REGIONS * NOTES,
            lanes: 2 * MAX_BARS,
        }),
        voices: Voices {
            pool: Pool::new(rate, VOICES, SamplerConfig::DEFAULT),
            next: 0,
            held: [[None; NOTES]; REGIONS],
            hand: [None; HAND],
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
    Ok((control, audio))
}
