//! The engine: a control side and an audio side, joined by queues that never lock.
//!
//! ```text
//!  control                                   audio (the device's callback)
//!  ───────                                   ─────────────────────────────
//!  Control ──── orders, tracks ─── ring ───► Audio ──► sampler Pool ──► device
//!          ◄─── what plays from where ─ ring ───
//! ```
//!
//! A track that plays is one note of a `cantrips` sampler, however long it is.
//!
//! - **The next track** starts on the frame after the last one of the track before it. Nothing fades, so two files that
//!   were cut from one recording are one recording again.
//! - **A jump** starts a second note at the new place and lets the first one go. For five milliseconds the two fade into
//!   each other, so there is no click. The new place begins on the exact frame.
//! - **A loop** is a jump that the audio side makes by itself when the end of the stretch is reached.
//!
//! The audio side never allocates, frees, locks or waits. Tracks are shared handles: [`Control`] keeps one of each, so
//! when the audio side lets go of its own, no memory is freed there.

use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc;

use aethergate::{Granted, Io, Offline, Process};
use cantrips::sampler::{Note, NoteId, NoteOn, Pool, Region, SamplerConfig, Source};
use runecraft_core::handoff::{Consumer, Producer, ring};

use crate::track::Track;

/// Orders that can wait for the next block.
const ORDERS: usize = 64;
/// Reports that can wait to be read.
const REPORTS: usize = 1024;
/// Notes at once: one plays, the others are fading out.
const VOICES: usize = 16;
/// The smallest and largest block the engine sizes itself for. A larger callback is rendered in pieces.
const MIN_BLOCK: u32 = 64;
const MAX_BLOCK: u32 = 8192;
/// The shortest stretch that is repeated is a fiftieth of a second. A shorter one is no loop.
const LOOPS_A_SECOND: usize = 50;
/// How long two places fade into each other at a jump.
pub const FADE_MS: f32 = 5.0;

/// The sampler's fades. Both are the same length, so that at a jump one rises exactly as the other falls.
const FADES: SamplerConfig = SamplerConfig {
    edge_fade_ms: FADE_MS,
    steal_fade_ms: FADE_MS,
    min_ramp_ms: 1.0,
};

/// A track, how loud to play it, and the number it is known by.
#[derive(Clone, Debug)]
struct Cue {
    id: u32,
    gain: f32,
    track: Arc<Track>,
}

/// What the control side asks for. It happens at the start of the next block.
#[derive(Debug)]
enum Order {
    /// Make this the track, from this frame of it.
    Switch(Cue, usize),
    /// What comes after the track, with no gap.
    Next(Option<Cue>),
    Play,
    Pause,
    /// Go to a frame of the track.
    Seek(usize),
    /// Repeat from the first frame up to the second.
    Loop(Option<(usize, usize)>),
    /// Play the track at another level.
    Gain(f32),
}

/// Why the engine reported a [`Report`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Now {
    /// It plays from here on.
    Playing,
    /// It stands here.
    Paused,
    /// The last track is over.
    Ended,
}

/// From this output frame on, this is what is heard. Until the next report the place moves on with the sound.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Report {
    /// The output frame, counted from the first one the engine rendered.
    pub frame: u64,
    /// The track's number.
    pub id: u32,
    /// The place in the track, in frames of the track.
    pub at: usize,
    /// Whether it plays.
    pub now: Now,
}

#[derive(Debug, Default)]
struct Shared {
    frames: AtomicU64,
    trouble: AtomicU64,
}

/// The control side. Use it from one thread at a time.
pub struct Control {
    rate: u32,
    orders: Producer<Order>,
    reports: Consumer<Report>,
    shelf: Vec<(u32, Arc<Track>)>,
    /// Tracks taken off the shelf that the audio side may still hold.
    leaving: Vec<Arc<Track>>,
    shared: Arc<Shared>,
}

impl std::fmt::Debug for Control {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Control")
            .field("rate", &self.rate)
            .field("tracks", &self.shelf.len())
            .finish_non_exhaustive()
    }
}

impl Control {
    /// The sample rate the device granted.
    pub fn rate(&self) -> u32 {
        self.rate
    }

    /// Frames the audio side has rendered.
    pub fn now(&self) -> u64 {
        self.shared.frames.load(Ordering::Acquire)
    }

    /// Notes that were refused, and reports nobody read. It should stay 0.
    pub fn trouble(&self) -> u64 {
        self.shared.trouble.load(Ordering::Relaxed)
    }

    /// Put a track on the shelf under a number of your choice. One that has the number is taken off.
    pub fn add(&mut self, id: u32, track: Track) {
        self.remove(id);
        self.shelf.push((id, Arc::new(track)));
    }

    /// Take a track off the shelf. If it plays, it plays on. Its memory is freed here, by a later call, once the audio
    /// side has let go of it.
    pub fn remove(&mut self, id: u32) {
        if let Some(at) = self.shelf.iter().position(|(other, _)| *other == id) {
            self.leaving.push(self.shelf.swap_remove(at).1);
        }
        // One handle left is this one.
        self.leaving.retain(|track| Arc::strong_count(track) > 1);
    }

    fn cue(&self, id: u32, gain: f32) -> Result<Cue, String> {
        let track = self.shelf.iter().find(|(other, _)| *other == id);
        let (_, track) = track.ok_or_else(|| format!("there is no track {id}"))?;
        Ok(Cue {
            id,
            gain,
            track: Arc::clone(track),
        })
    }

    fn order(&mut self, order: Order) -> Result<(), String> {
        self.orders
            .push(order)
            .map_err(|_| "too many orders at once".into())
    }

    /// Make this the track, from frame `at` of it. If something plays, this plays on in its place. The loop and what
    /// was to come next are forgotten.
    pub fn switch(&mut self, id: u32, gain: f32, at: usize) -> Result<(), String> {
        let cue = self.cue(id, gain)?;
        self.order(Order::Switch(cue, at))
    }

    /// Say what comes after the track, with no gap.
    pub fn set_next(&mut self, id: u32, gain: f32) -> Result<(), String> {
        let cue = self.cue(id, gain)?;
        self.order(Order::Next(Some(cue)))
    }

    /// Nothing comes after the track.
    pub fn no_next(&mut self) -> Result<(), String> {
        self.order(Order::Next(None))
    }

    /// Play on from where it stands. After the end, from the beginning.
    pub fn play(&mut self) -> Result<(), String> {
        self.order(Order::Play)
    }

    /// Stand still.
    pub fn pause(&mut self) -> Result<(), String> {
        self.order(Order::Pause)
    }

    /// Go to a frame of the track, playing or not.
    pub fn seek(&mut self, at: usize) -> Result<(), String> {
        self.order(Order::Seek(at))
    }

    /// Repeat the track from frame `from` up to frame `to`, or stop repeating. What plays inside the loop plays on to
    /// its end; what plays after it goes to its beginning at once.
    pub fn set_loop(&mut self, stretch: Option<(usize, usize)>) -> Result<(), String> {
        self.order(Order::Loop(stretch))
    }

    /// Play the track at another level.
    pub fn set_gain(&mut self, gain: f32) -> Result<(), String> {
        self.order(Order::Gain(gain))
    }

    /// The next report the audio side has made, in order.
    pub fn report(&mut self) -> Option<Report> {
        self.reports.pop()
    }
}

/// The audio side: everything the callback touches.
struct Audio {
    rate: u32,
    orders: Consumer<Order>,
    reports: Producer<Report>,
    pool: Pool<Arc<Track>>,
    current: Option<Cue>,
    next: Option<Cue>,
    stretch: Option<(usize, usize)>,
    playing: bool,
    /// The note that plays, the output frame it began on and the frame of the track it began with.
    voice: NoteId,
    began: u64,
    from: usize,
    left: Vec<f32>,
    right: Vec<f32>,
    /// The first output frame of this block.
    frame: u64,
    trouble: u64,
    shared: Arc<Shared>,
}

/// `a × b ÷ c`, rounded up, with no rounding on the way.
fn scale(a: u64, b: u32, c: u32) -> u64 {
    (u128::from(a) * u128::from(b)).div_ceil(u128::from(c)) as u64
}

impl Audio {
    fn length(&self) -> usize {
        self.current.as_ref().map_or(0, |cue| cue.track.frames())
    }

    /// The frame of the track that sounds on an output frame.
    fn place(&self, frame: u64) -> usize {
        let Some(cue) = self.current.as_ref().filter(|_| self.playing) else {
            return self.from;
        };
        let since = u128::from(frame - self.began) * u128::from(cue.track.hertz());
        let place = self.from + (since / u128::from(self.rate)) as usize;
        place.min(cue.track.frames())
    }

    /// The output frame on which the track, or the stretch to repeat, is over.
    fn due(&self) -> u64 {
        let Some(cue) = self.current.as_ref().filter(|_| self.playing) else {
            return u64::MAX;
        };
        let end = match self.stretch {
            Some((_, to)) if self.from < to => to,
            _ => cue.track.frames(),
        };
        self.began + scale((end - self.from) as u64, self.rate, cue.track.hertz())
    }

    fn tell(&mut self, frame: u64, now: Now) {
        let Some(id) = self.current.as_ref().map(|cue| cue.id) else {
            return;
        };
        let report = Report {
            frame,
            id,
            at: self.from,
            now,
        };
        self.trouble += u64::from(self.reports.push(report).is_err());
    }

    /// Play from frame `at` of the track, beginning `offset` frames into this block. What plays now fades out from there.
    fn start(&mut self, at: usize, offset: usize) {
        let Some(cue) = &self.current else { return };
        self.pool.fade_out(self.voice, offset);
        self.voice = NoteId(self.voice.0 + 1);
        self.from = at.min(cue.track.frames() - 1);
        self.began = self.frame + offset as u64;
        self.playing = true;
        let note = Note {
            gain: cue.gain,
            region: Region {
                start: self.from,
                end: None,
            },
            one_shot: true,
            ..Note::DEFAULT
        };
        let started = self
            .pool
            .note_on(self.voice, Arc::clone(&cue.track), &note, offset);
        self.trouble += u64::from(!matches!(started, Ok(NoteOn::Started(_))));
        self.tell(self.began, Now::Playing);
    }

    fn stop(&mut self, at: usize, offset: usize, now: Now) {
        self.pool.fade_out(self.voice, offset);
        self.playing = false;
        self.from = at;
        self.tell(self.frame + offset as u64, now);
    }

    /// Go to a place and stay as it is: playing or not.
    fn go(&mut self, at: usize) {
        if self.playing {
            self.start(at, 0);
        } else {
            self.from = at.min(self.length().saturating_sub(1));
            self.tell(self.frame, Now::Paused);
        }
    }

    fn obey(&mut self, order: Order) {
        let here = self.place(self.frame);
        match order {
            Order::Switch(cue, at) => {
                (self.current, self.next, self.stretch) = (Some(cue), None, None);
                self.go(at);
            }
            Order::Next(cue) => self.next = cue,
            Order::Play if !self.playing => {
                let over = here >= self.length();
                self.start(if over { 0 } else { here }, 0);
            }
            Order::Play => {}
            Order::Pause if self.playing => self.stop(here, 0, Now::Paused),
            Order::Pause => {}
            Order::Seek(at) => self.go(at),
            Order::Loop(stretch) => {
                let shortest = self
                    .current
                    .as_ref()
                    .map_or(1, |cue| cue.track.hertz() as usize / LOOPS_A_SECOND);
                self.stretch = stretch
                    .map(|(from, to)| (from, to.min(self.length())))
                    .filter(|(from, to)| from + shortest <= *to);
                if let Some((from, to)) = self.stretch
                    && here >= to
                {
                    self.go(from);
                }
            }
            Order::Gain(gain) => {
                if let Some(cue) = &mut self.current {
                    cue.gain = gain;
                }
                if self.playing {
                    self.start(here, 0);
                }
            }
        }
    }

    /// The track or the stretch is over, `offset` frames into this block.
    fn turn(&mut self, offset: usize) {
        match self.stretch {
            Some((from, to)) if self.from < to => self.start(from, offset),
            _ => match self.next.take() {
                Some(next) => {
                    (self.current, self.stretch) = (Some(next), None);
                    self.start(0, offset);
                }
                None => self.stop(self.length(), offset, Now::Ended),
            },
        }
    }

    /// Render one block of at most `left.len()` frames into `out` (interleaved, `channels` wide).
    fn block(&mut self, out: &mut [f32], channels: usize) {
        let frames = (out.len() / channels).min(self.left.len());

        // 1. What the control side asked for.
        while let Some(order) = self.orders.pop() {
            self.obey(order);
        }

        // 2. Every end that falls into this block, each on its frame.
        loop {
            let due = self.due().saturating_sub(self.frame);
            if due >= frames as u64 {
                break;
            }
            self.turn(due as usize);
        }

        // 3. The samples.
        let (l, r) = (&mut self.left[..frames], &mut self.right[..frames]);
        if self.pool.process(&mut [&mut *l, &mut *r]).is_err() {
            l.fill(0.0);
            r.fill(0.0);
        }
        // The control side keeps a handle to every track, so letting go of a finished note's frees nothing.
        self.pool.try_drain_finished(|track| {
            drop(track);
            Ok(())
        });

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
        self.shared.trouble.store(self.trouble, Ordering::Relaxed);
        self.shared.frames.store(self.frame, Ordering::Release);
    }
}

/// The [`Process`] given to the device. It builds the engine when the grant is known.
struct Deferred {
    ready: mpsc::Sender<Control>,
    audio: Option<Audio>,
}

impl Process for Deferred {
    fn prepare(&mut self, granted: &Granted) {
        // The opening thread, not the audio thread: allocating is fine here.
        let (control, audio) = build(granted.rate, granted.max_frames_per_call);
        self.audio = Some(audio);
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

/// A process to open a device with, and the channel the [`Control`] arrives on once the device has granted a rate.
pub fn deferred() -> (Box<dyn Process>, mpsc::Receiver<Control>) {
    let (ready, arrives) = mpsc::channel();
    (Box::new(Deferred { ready, audio: None }), arrives)
}

/// The engine with no device: `aethergate`'s offline renderer runs the same callback on the caller's thread. The output is
/// stereo, interleaved.
pub fn offline(rate: u32, max_frames: u32) -> Result<(Offline, Control), String> {
    let (process, arrives) = deferred();
    let renderer = Offline::new(rate, 2, max_frames, process);
    let control = arrives
        .try_recv()
        .map_err(|_| "the engine was not prepared".to_string())?;
    Ok((renderer, control))
}

fn build(rate: u32, max_frames: u32) -> (Control, Audio) {
    let block = max_frames.clamp(MIN_BLOCK, MAX_BLOCK) as usize;
    let (order, orders) = ring::<Order>(ORDERS);
    let (report, reports) = ring::<Report>(REPORTS);
    let shared = Arc::new(Shared::default());
    let control = Control {
        rate,
        orders: order,
        reports,
        shelf: Vec::new(),
        leaving: Vec::new(),
        shared: Arc::clone(&shared),
    };
    let audio = Audio {
        rate,
        orders,
        reports: report,
        pool: Pool::new(rate, VOICES, FADES),
        current: None,
        next: None,
        stretch: None,
        playing: false,
        voice: NoteId(0),
        began: 0,
        from: 0,
        left: vec![0.0; block],
        right: vec![0.0; block],
        frame: 0,
        trouble: 0,
        shared,
    };
    (control, audio)
}
