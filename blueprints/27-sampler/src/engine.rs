//! The engine: a control side and an audio side, joined by queues that never lock.
//!
//! ```text
//!  control                                 audio (the device's callback)
//!  ───────                                 ─────────────────────────────
//!  Control ─── keys, sounds, patches ─ ring ─► sampler Pool ──► Limiter ──► device
//!          ◄── which keys the tune holds ─ ring ───
//! ```
//!
//! A key becomes a note of the `cantrips` sampler, which gives it a voice and does everything else. The audio side never
//! allocates, frees, locks or waits. Sounds are shared handles: [`Control`] keeps one of each, so when the audio side lets
//! go of its own, no memory is freed there.

use std::sync::Arc;
use std::sync::atomic::{AtomicU32, AtomicU64, Ordering};
use std::sync::mpsc;

use aethergate::{Granted, Io, Offline, Process};
use cantrips::limiter::{Limiter, LimiterConfig};
use cantrips::sampler::{NoteId, NoteOn, Pool, SamplerConfig};
use runecraft_core::handoff::{Consumer, Producer, ring};

use crate::patch::Patch;
use crate::sound::Sound;
use crate::tune::{self, Event, HAND};

/// Orders that can wait for the next block.
const ORDERS: usize = 256;
/// Reports that can wait to be read.
const REPORTS: usize = 1024;
/// Notes that ring at once. Beyond that the oldest is faded out.
pub const VOICES: usize = 48;
/// How hard the tune strikes.
const TUNE_VELOCITY: f32 = 0.7;
/// The tune's notes have other numbers than the hand's, so that both can hold one key.
const TUNE_IDS: u64 = 1_000;
/// The smallest and largest block the engine sizes itself for. A larger callback is rendered in pieces.
const MIN_BLOCK: u32 = 64;
const MAX_BLOCK: u32 = 8192;

/// What the control side asks for. It happens at the start of the next block.
#[derive(Debug)]
enum Order {
    /// Play this sound from now on. Notes that sound go on with their own.
    Sound(Arc<Sound>, Patch),
    /// The next notes are played like this.
    Patch(Patch),
    Down(u8, f32),
    Up(u8),
    /// Play the tune, again and again.
    Play,
    Stop,
}

/// What the tune holds from an output frame on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Report {
    /// The output frame, counted from the first one the engine rendered.
    pub frame: u64,
    /// The place in the tune, counted in changes, or −1 when it stops.
    pub step: i32,
    /// The keys that are down, and then zeros.
    pub keys: [u8; HAND],
}

/// What the audio side has done so far.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Stats {
    /// Frames rendered.
    pub frames: u64,
    /// Notes begun.
    pub notes: u64,
    /// Notes that could not begin, and reports nobody read in time. It should stay 0.
    pub trouble: u64,
    /// Notes that sound now.
    pub sounding: u32,
}

#[derive(Debug, Default)]
struct Shared {
    frames: AtomicU64,
    notes: AtomicU64,
    trouble: AtomicU64,
    sounding: AtomicU32,
}

/// The control side. Use it from one thread at a time.
pub struct Control {
    rate: u32,
    orders: Producer<Order>,
    reports: Consumer<Report>,
    /// Every sound the audio side may still hold.
    held: Vec<Arc<Sound>>,
    shared: Arc<Shared>,
}

impl std::fmt::Debug for Control {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Control")
            .field("rate", &self.rate)
            .field("held", &self.held.len())
            .finish_non_exhaustive()
    }
}

impl Control {
    /// The sample rate the device granted. The sound can have any other: the sampler converts it.
    pub fn rate(&self) -> u32 {
        self.rate
    }

    /// How many sounds are kept, because the audio side may still play them.
    pub fn sounds_kept(&self) -> usize {
        self.held.len()
    }

    fn order(&mut self, order: Order) -> Result<(), String> {
        self.orders
            .push(order)
            .map_err(|_| "too many orders at once".into())
    }

    /// Play this sound from now on.
    pub fn set_sound(&mut self, sound: Arc<Sound>, patch: Patch) -> Result<(), String> {
        let patch = patch.settled(&sound);
        self.order(Order::Sound(Arc::clone(&sound), patch))?;
        // Freed here, once the audio side has let go of it: one handle left is this one.
        self.held.retain(|held| Arc::strong_count(held) > 1);
        // One handle to each is enough, also of one that is shown again.
        if !self.held.iter().any(|held| Arc::ptr_eq(held, &sound)) {
            self.held.push(sound);
        }
        Ok(())
    }

    /// Play the next notes like this. `patch` has to be [settled](Patch::settled) for the sound that plays.
    pub fn set_patch(&mut self, patch: Patch) -> Result<(), String> {
        self.order(Order::Patch(patch))
    }

    /// A key goes down. `velocity` is 0 to 1. If it is down already it begins again.
    pub fn press(&mut self, key: u8, velocity: f32) -> Result<(), String> {
        self.order(Order::Down(key, velocity))
    }

    /// A key goes up.
    pub fn let_go(&mut self, key: u8) -> Result<(), String> {
        self.order(Order::Up(key))
    }

    /// Play the tune from its beginning, again and again.
    pub fn play(&mut self) -> Result<(), String> {
        self.order(Order::Play)
    }

    /// Stop the tune. What it holds is let go.
    pub fn stop(&mut self) -> Result<(), String> {
        self.order(Order::Stop)
    }

    /// The next report the audio side has made, in order.
    pub fn report(&mut self) -> Option<Report> {
        self.reports.pop()
    }

    /// What the audio side has done so far.
    pub fn stats(&self) -> Stats {
        let s = &self.shared;
        Stats {
            frames: s.frames.load(Ordering::Acquire),
            notes: s.notes.load(Ordering::Relaxed),
            trouble: s.trouble.load(Ordering::Relaxed),
            sounding: s.sounding.load(Ordering::Relaxed),
        }
    }
}

/// A key a hand has pressed.
#[derive(Clone, Copy)]
struct Pressed {
    /// The frame it went down on, and the one its note ends on once it is let go.
    from: u64,
    until: Option<u64>,
}

/// The tune while it plays.
struct Tune {
    events: Vec<Event>,
    length: usize,
    playing: bool,
    /// The next event, and the frame of the tune that this block begins with.
    next: usize,
    at: usize,
    step: i32,
    down: [u8; HAND],
}

/// The audio side: everything the callback touches.
struct Audio {
    orders: Consumer<Order>,
    reports: Producer<Report>,
    sound: Option<(Arc<Sound>, Patch)>,
    pool: Pool<Arc<Sound>>,
    tune: Tune,
    hand: [Option<Pressed>; 128],
    /// How long a key sounds at least when a hand plays it, in frames. Down and up can come together, before the next
    /// block: a quick tap while the page is busy. Without this it would be silent.
    least: u64,
    limiter: Limiter,
    left: Vec<f32>,
    right: Vec<f32>,
    /// The first output frame of this block.
    frame: u64,
    notes: u64,
    trouble: u64,
    shared: Arc<Shared>,
}

impl Audio {
    fn down(&mut self, id: u64, key: u8, velocity: f32, offset: usize) {
        let Some((sound, patch)) = &self.sound else {
            return;
        };
        let note = patch.note(key.min(127), velocity);
        // What comes back from a note that did not begin is a handle to a sound the control side keeps, so dropping it
        // frees nothing.
        let begun = self
            .pool
            .note_on(NoteId(id), Arc::clone(sound), &note, offset);
        match begun {
            Ok(NoteOn::Started(_)) => self.notes += 1,
            Ok(NoteOn::Silent(_)) => {}
            Err(_) => self.trouble += 1,
        }
    }

    fn obey(&mut self, order: Order) {
        match order {
            // The sound before is dropped here. The control side keeps a handle to it.
            Order::Sound(sound, patch) => self.sound = Some((sound, patch)),
            Order::Patch(patch) => {
                if let Some((_, now)) = &mut self.sound {
                    *now = patch;
                }
            }
            Order::Down(key, velocity) => {
                let key = key.min(127);
                self.down(key.into(), key, velocity, 0);
                self.hand[usize::from(key)] = Some(Pressed {
                    from: self.frame,
                    until: None,
                });
            }
            Order::Up(key) => {
                if let Some(pressed) = &mut self.hand[usize::from(key.min(127))] {
                    pressed.until = Some(self.frame.max(pressed.from + self.least));
                }
            }
            Order::Play => {
                self.stop();
                (self.tune.next, self.tune.at, self.tune.step) = (0, 0, 0);
                self.tune.playing = true;
            }
            Order::Stop if self.tune.playing => {
                self.stop();
                self.tune.playing = false;
                self.tell(0, -1);
            }
            Order::Stop => {}
        }
    }

    /// End the notes of keys that were let go, if their time is over in this block.
    fn let_go(&mut self, frames: usize) {
        let (now, end) = (self.frame, self.frame + frames as u64);
        for (key, hand) in (0..).zip(&mut self.hand) {
            let over = |pressed: &mut Pressed| pressed.until.is_some_and(|until| until < end);
            if let Some(until) = hand.take_if(over).and_then(|pressed| pressed.until) {
                self.pool.note_off(NoteId(key), (until - now) as usize);
            }
        }
    }

    /// Let go of what the tune holds.
    fn stop(&mut self) {
        for key in self.tune.down.iter_mut().filter(|key| **key > 0) {
            self.pool.note_off(NoteId(TUNE_IDS + u64::from(*key)), 0);
            *key = 0;
        }
    }

    fn tell(&mut self, offset: usize, step: i32) {
        let report = Report {
            frame: self.frame + offset as u64,
            step,
            keys: self.tune.down,
        };
        self.trouble += u64::from(self.reports.push(report).is_err());
    }

    /// Everything of the tune that falls into this block, each on its frame.
    fn play_tune(&mut self, frames: usize) {
        if !self.tune.playing {
            return;
        }
        // Where the tune's first frame lies in this block. It is before it, except when the tune begins again.
        let mut begin = -(self.tune.at as isize);
        loop {
            let event = self.tune.events.get(self.tune.next).copied();
            let frame = event.map_or(self.tune.length, |event| event.frame);
            let offset = begin + frame as isize;
            if offset >= frames as isize {
                break;
            }
            let Some(Event { down, key, .. }) = event else {
                (begin, self.tune.next, self.tune.step) = (offset, 0, 0);
                continue;
            };
            let offset = offset.unsigned_abs();
            let id = TUNE_IDS + u64::from(key);
            // The place of this key, or a free one.
            let looked_for = if down { 0 } else { key };
            let place = self.tune.down.iter_mut().find(|held| **held == looked_for);
            if let Some(place) = place {
                *place = if down { key } else { 0 };
            }
            if down {
                self.down(id, key, TUNE_VELOCITY, offset);
            } else {
                self.pool.note_off(NoteId(id), offset);
            }
            self.tune.next += 1;
            // One report for all that happens on this frame.
            let more = self.tune.events.get(self.tune.next);
            if more.is_none_or(|more| more.frame != frame) {
                self.tell(offset, self.tune.step);
                self.tune.step += 1;
            }
        }
        self.tune.at = (frames as isize - begin).unsigned_abs();
    }

    /// Render one block of at most `left.len()` frames into `out` (interleaved, `channels` wide).
    fn block(&mut self, out: &mut [f32], channels: usize) {
        let frames = (out.len() / channels).min(self.left.len());

        // 1. What the control side asked for, and then the tune.
        while let Some(order) = self.orders.pop() {
            self.obey(order);
        }
        self.let_go(frames);
        self.play_tune(frames);

        // 2. Mix the voices, then keep the sum under the ceiling.
        let (l, r) = (&mut self.left[..frames], &mut self.right[..frames]);
        if self.pool.process(&mut [&mut *l, &mut *r]).is_err() {
            l.fill(0.0);
            r.fill(0.0);
        }
        // The control side keeps a handle to every sound, so letting go of a finished note's frees nothing.
        self.pool.try_drain_finished(|sound| {
            drop(sound);
            Ok(())
        });
        // On an error the limiter has silenced the buffers, which is the safe output.
        let _ = self.limiter.process(&mut [&mut *l, &mut *r]);

        // 3. Hand the block to the device in its layout.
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

        // 4. Publish.
        self.frame += frames as u64;
        let shared = &self.shared;
        shared.notes.store(self.notes, Ordering::Relaxed);
        shared.trouble.store(self.trouble, Ordering::Relaxed);
        let sounding = self.pool.active_voices() as u32;
        shared.sounding.store(sounding, Ordering::Relaxed);
        shared.frames.store(self.frame, Ordering::Release);
    }
}

/// The [`Process`] given to the device. It builds the engine when the grant is known.
struct Deferred {
    ready: mpsc::Sender<Result<Control, String>>,
    audio: Option<Audio>,
}

impl Process for Deferred {
    fn prepare(&mut self, granted: &Granted) {
        // The opening thread, not the audio thread: allocating is fine here.
        let (control, audio) = match build(granted.rate, granted.max_frames_per_call) {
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

/// A process to open a device with, and the channel the [`Control`] arrives on once the device has granted a rate.
pub fn deferred() -> (Box<dyn Process>, mpsc::Receiver<Result<Control, String>>) {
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
        .map_err(|_| "the engine was not prepared".to_string())??;
    Ok((renderer, control))
}

fn build(rate: u32, max_frames: u32) -> Result<(Control, Audio), String> {
    let block = max_frames.clamp(MIN_BLOCK, MAX_BLOCK) as usize;
    let (order, orders) = ring::<Order>(ORDERS);
    let (report, reports) = ring::<Report>(REPORTS);
    let shared = Arc::new(Shared::default());
    let control = Control {
        rate,
        orders: order,
        reports,
        held: Vec::new(),
        shared: Arc::clone(&shared),
    };
    let (events, length) = tune::events(rate);
    let audio = Audio {
        orders,
        reports: report,
        sound: None,
        pool: Pool::new(rate, VOICES, SamplerConfig::DEFAULT),
        tune: Tune {
            events,
            length,
            playing: false,
            next: 0,
            at: 0,
            step: 0,
            down: [0; HAND],
        },
        hand: [None; 128],
        least: u64::from(rate) / 50,
        limiter: Limiter::new(rate, 2, LimiterConfig::SAFETY).map_err(|e| format!("{e:?}"))?,
        left: vec![0.0; block],
        right: vec![0.0; block],
        frame: 0,
        notes: 0,
        trouble: 0,
        shared,
    };
    Ok((control, audio))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_is_given_again_and_again_is_held_once() {
        let (mut renderer, mut control) = offline(48_000, 128).unwrap();
        let make = || {
            let mut sound = Sound::with_room(48_000, 1, 64);
            sound.push([&[0.1; 64], &[0.1; 64]]);
            Arc::new(sound)
        };
        let (one, other) = (make(), make());
        let mut give = |what: &Arc<Sound>| {
            let patch = Patch::whole(what);
            control.set_sound(Arc::clone(what), patch).unwrap();
            renderer.render(&mut [0.0; 256]);
            control.sounds_kept()
        };
        assert!((0..50).all(|_| give(&one) == 1));
        // Once nobody else has the first one, it is freed.
        let first = Arc::downgrade(&one);
        drop(one);
        for _ in 0..50 {
            give(&other);
        }
        assert_eq!((give(&other), first.strong_count()), (1, 0));
    }
}
