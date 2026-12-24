//! The engine: a control side and an audio side, joined by queues that never lock.
//!
//! ```text
//!  control                                   audio (the device's callback)
//!  ───────                                   ─────────────────────────────
//!  Control ──── orders, edits ──── ring ───► Audio ──► Edit::read ──► device
//!          ◄─── what plays from where ─ ring ───
//! ```
//!
//! The audio side reads the same [`Edit`] that is saved, sample for sample. Only where the playing itself jumps (a start in
//! the middle, a stop, the turn of a loop, an edit under the playhead) do the old place and the new one fade into each
//! other, for five milliseconds. A file played from its beginning has no such fade.
//!
//! The audio side never allocates, frees, locks or waits. Edits are shared handles: [`Control`] keeps one of each, so when
//! the audio side lets go of its own, no memory is freed there.

use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc;

use aethergate::{Granted, Io, Offline, Process};
use runecraft_core::handoff::{Consumer, Producer, ring};

use crate::document::Moves;
use crate::edit::Edit;

/// Orders that can wait for the next block.
const ORDERS: usize = 64;
/// Reports that can wait to be read.
const REPORTS: usize = 1024;
/// Places that can fade out at once.
const LEAVING: usize = 8;
/// The smallest and largest block the engine sizes itself for. A larger callback is rendered in pieces.
const MIN_BLOCK: u32 = 64;
const MAX_BLOCK: u32 = 8192;
/// How long two places fade into each other when the playing jumps. A shorter stretch than this is not repeated.
pub const FADE_MS: usize = 5;

/// A stretch to play.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Span {
    /// Its first frame.
    pub from: usize,
    /// The frame after its last one.
    pub to: usize,
    /// Whether it is played again and again, or once.
    pub again: bool,
}

/// What the control side asks for. It happens at the start of the next block.
#[derive(Debug)]
enum Order {
    /// Play this edit from now on. What plays stays at the same sound, wherever the edit moved it.
    Show(Arc<Edit>, Moves),
    Span(Option<Span>),
    Play(usize),
    Stop,
}

/// From this output frame on, this is what is heard. Until the next report the place moves on with the sound.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Report {
    /// The output frame, counted from the first one the engine rendered.
    pub frame: u64,
    /// The frame of the edit.
    pub at: usize,
    /// Whether it plays from here on.
    pub now: Now,
}

/// Why the engine made a [`Report`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Now {
    /// It plays from here on.
    Playing,
    /// It was told to stop.
    Stopped,
    /// The edit, or the stretch to play, is over.
    Ended,
}

#[derive(Debug, Default)]
struct Shared {
    frames: AtomicU64,
    lost: AtomicU64,
}

/// The control side. Use it from one thread at a time.
pub struct Control {
    rate: u32,
    orders: Producer<Order>,
    reports: Consumer<Report>,
    /// Every edit the audio side may still hold.
    held: Vec<Arc<Edit>>,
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
    /// The sample rate the device granted. An edit must have the same: the engine converts nothing.
    pub fn rate(&self) -> u32 {
        self.rate
    }

    /// Frames the audio side has rendered.
    pub fn now(&self) -> u64 {
        self.shared.frames.load(Ordering::Acquire)
    }

    /// Reports nobody read in time. It should stay 0.
    pub fn lost(&self) -> u64 {
        self.shared.lost.load(Ordering::Relaxed)
    }

    fn order(&mut self, order: Order) -> Result<(), String> {
        self.orders
            .push(order)
            .map_err(|_| "too many orders at once".into())
    }

    /// Play this edit from now on. `moves` says where the sound of the one before went, so that what plays, plays on.
    pub fn show(&mut self, edit: Arc<Edit>, moves: Moves) -> Result<(), String> {
        if edit.rate() != self.rate {
            return Err(format!(
                "the edit is at {} Hz and the device at {} Hz",
                edit.rate(),
                self.rate
            ));
        }
        self.order(Order::Show(Arc::clone(&edit), moves))?;
        // Freed here, once the audio side has let go of it: one handle left is this one.
        self.held.retain(|held| Arc::strong_count(held) > 1);
        // One handle to each is enough, also of one that is shown again.
        if !self.held.iter().any(|held| Arc::ptr_eq(held, &edit)) {
            self.held.push(edit);
        }
        Ok(())
    }

    /// The stretch to play, once or again and again. `None` is the whole edit, once.
    pub fn set_span(&mut self, span: Option<Span>) -> Result<(), String> {
        self.order(Order::Span(span))
    }

    /// Play from a frame of the edit, whether it plays already or not.
    pub fn play(&mut self, at: usize) -> Result<(), String> {
        self.order(Order::Play(at))
    }

    /// Stop.
    pub fn stop(&mut self) -> Result<(), String> {
        self.order(Order::Stop)
    }

    /// The next report the audio side has made, in order.
    pub fn report(&mut self) -> Option<Report> {
        self.reports.pop()
    }
}

/// A place that fades out: how many frames of its fade are left.
struct Leaving {
    edit: Arc<Edit>,
    at: usize,
    left: usize,
}

/// The audio side: everything the callback touches.
struct Audio {
    orders: Consumer<Order>,
    reports: Producer<Report>,
    edit: Option<Arc<Edit>>,
    span: Option<Span>,
    playing: bool,
    /// The frame of the edit that is heard next.
    at: usize,
    /// How many frames of its fade the place has risen. At `fade` it is whole.
    risen: usize,
    fade: usize,
    leaving: [Option<Leaving>; LEAVING],
    left: Vec<f32>,
    right: Vec<f32>,
    /// Room to read one place into.
    piece: [Vec<f32>; 2],
    /// The first output frame of this block.
    frame: u64,
    lost: u64,
    shared: Arc<Shared>,
}

/// The level of a fade `step` frames in: the same steps up as down, so that the two sides of a jump add up to one.
fn level(step: usize, fade: usize) -> f32 {
    (2 * step + 1) as f32 / (2 * fade) as f32
}

impl Audio {
    fn tell(&mut self, offset: usize, now: Now) {
        let report = Report {
            frame: self.frame + offset as u64,
            at: self.at,
            now,
        };
        self.lost += u64::from(self.reports.push(report).is_err());
    }

    /// Let go of the place that plays: it fades out from where it is.
    fn leave(&mut self) {
        let (Some(edit), true) = (&self.edit, self.playing && self.risen > 0) else {
            return;
        };
        let leaving = Leaving {
            edit: Arc::clone(edit),
            at: self.at,
            left: self.risen,
        };
        // A free slot, or else the one that is nearly silent.
        let slot = self
            .leaving
            .iter_mut()
            .min_by_key(|slot| slot.as_ref().map_or(0, |l| l.left));
        if let Some(slot) = slot {
            *slot = Some(leaving);
        }
    }

    /// Play from a frame, beginning `offset` frames into this block.
    fn start(&mut self, at: usize, offset: usize) {
        self.leave();
        let silent = self.leaving.iter().all(Option::is_none);
        // The very beginning of a file needs no fade, unless something else is still heard.
        self.risen = if at == 0 && silent { self.fade } else { 0 };
        (self.at, self.playing) = (at, true);
        self.tell(offset, Now::Playing);
    }

    fn stop(&mut self, offset: usize, now: Now) {
        self.leave();
        self.playing = false;
        self.tell(offset, now);
    }

    fn length(&self) -> usize {
        self.edit.as_ref().map_or(0, |edit| edit.frames())
    }

    /// The frame on which what plays is over, and what happens then.
    fn end(&self) -> (usize, Option<usize>) {
        match self.span {
            Some(span) if self.at <= span.to && span.from < span.to => {
                let to = span.to.min(self.length());
                let again = span.again && span.from + self.fade <= to;
                (to, again.then_some(span.from))
            }
            _ => (self.length(), None),
        }
    }

    fn obey(&mut self, order: Order) {
        match order {
            Order::Show(edit, moves) => {
                self.leave();
                self.edit = Some(edit);
                self.at = moves.iter().fold(self.at, |at, moved| moved.place(at));
                if self.playing {
                    self.risen = 0;
                    self.tell(0, Now::Playing);
                }
            }
            Order::Span(span) => {
                self.span = span;
                // What plays behind a loop goes to its beginning.
                if let (true, Some(span)) = (self.playing, span)
                    && span.again
                    && self.at >= span.to
                {
                    self.start(span.from, 0);
                }
            }
            Order::Play(at) if at < self.length() => self.start(at, 0),
            Order::Play(_) => {}
            Order::Stop if self.playing => self.stop(0, Now::Stopped),
            Order::Stop => {}
        }
    }

    /// Render `count` frames from `offset` on. Nothing begins or ends inside.
    fn mix(&mut self, offset: usize, count: usize) {
        let (l, r) = (
            &mut self.left[offset..offset + count],
            &mut self.right[offset..offset + count],
        );
        match self.edit.as_ref().filter(|_| self.playing) {
            Some(edit) => edit.read(self.at, l, r),
            None => {
                l.fill(0.0);
                r.fill(0.0);
            }
        }
        if self.playing {
            for n in 0..count.min(self.fade - self.risen) {
                let level = level(self.risen + n, self.fade);
                l[n] *= level;
                r[n] *= level;
            }
            self.risen = (self.risen + count).min(self.fade);
            self.at += count;
        }
        for slot in &mut self.leaving {
            let Some(place) = slot else { continue };
            let count = count.min(place.left);
            let [a, b] = &mut self.piece;
            place.edit.read(place.at, &mut a[..count], &mut b[..count]);
            for n in 0..count {
                let level = level(place.left - 1 - n, self.fade);
                l[n] += a[n] * level;
                r[n] += b[n] * level;
            }
            place.at += count;
            place.left -= count;
            if place.left == 0 {
                // The control side keeps a handle to every edit, so this frees nothing.
                *slot = None;
            }
        }
    }

    /// Render one block of at most `left.len()` frames into `out` (interleaved, `channels` wide).
    fn block(&mut self, out: &mut [f32], channels: usize) {
        let frames = (out.len() / channels).min(self.left.len());

        // 1. What the control side asked for.
        while let Some(order) = self.orders.pop() {
            self.obey(order);
        }

        // 2. The samples, up to every end that falls into this block.
        let mut done = 0;
        while done < frames {
            let mut count = frames - done;
            if self.playing {
                let (end, again) = self.end();
                if self.at >= end {
                    match again {
                        Some(from) => self.start(from, done),
                        None => self.stop(done, Now::Ended),
                    }
                    continue;
                }
                count = count.min(end - self.at);
            }
            self.mix(done, count);
            done += count;
        }

        // 3. Hand the block to the device in its layout.
        let (l, r) = (&self.left[..frames], &self.right[..frames]);
        if channels == 1 {
            for (o, (a, b)) in out.iter_mut().zip(l.iter().zip(r)) {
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
        self.shared.lost.store(self.lost, Ordering::Relaxed);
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
        held: Vec::new(),
        shared: Arc::clone(&shared),
    };
    let audio = Audio {
        orders,
        reports: report,
        edit: None,
        span: None,
        playing: false,
        at: 0,
        risen: 0,
        fade: (FADE_MS * rate as usize / 1000).max(1),
        leaving: [const { None }; LEAVING],
        left: vec![0.0; block],
        right: vec![0.0; block],
        piece: [vec![0.0; block], vec![0.0; block]],
        frame: 0,
        lost: 0,
        shared,
    };
    (control, audio)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sound::Sound;

    #[test]
    fn what_is_given_again_and_again_is_held_once() {
        let (mut renderer, mut control) = offline(48_000, 128).unwrap();
        let make = || {
            let mut sound = Sound::with_room(0, 48_000, 1, 64);
            sound.push([&[0.1; 64], &[0.1; 64]]);
            Arc::new(Edit::of(Arc::new(sound)))
        };
        let (one, other) = (make(), make());
        let mut give = |what: &Arc<Edit>| {
            control.show(Arc::clone(what), Moves::default()).unwrap();
            renderer.render(&mut [0.0; 256]);
            control.held.len()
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
