//! The engine: a control side and an audio side, joined by queues that never lock.
//!
//! ```text
//!  control                                 audio (the device's callback)
//!  ───────                                 ─────────────────────────────
//!  Control ─── what you press ─── ring ──► waits until the bar ──► Clip::mix ──► device
//!          ◄── what waits, begins, ends ── ring ──
//! ```
//!
//! What you press happens on the next bar, and the audio side alone decides on which frame that is. It splits its block
//! there, so a clip begins on exactly that frame, whatever the size of the block and however busy the rest of the program.
//!
//! - The first clip of all begins at once: with nothing playing there is no bar to wait for. The bars are counted from it.
//! - A clip that has to go falls silent in the five milliseconds before the bar. So the next one begins on its bar at full
//!   level, and nothing clicks. If you press in the last five milliseconds, the fall ends that much behind the bar.
//! - A loop begins again on the frame that its bar begins on, never "when its sound is over". So loops of different
//!   lengths stay together for ever.
//!
//! The audio side never allocates, frees, locks or waits. A set is a shared handle: [`Control`] keeps one of each, so when
//! the audio side lets go of its own, no memory is freed there.

use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc;

use aethergate::{Granted, Io, Offline, Process};
use cantrips::clip::{Clip, Fade};
use runecraft_core::handoff::{Consumer, Producer, ring};

use crate::set::{BEATS, Cell, SCENES, Set, TRACKS};

/// Orders that can wait for the next block.
const ORDERS: usize = 64;
/// Room for the sets that the audio side may still hold.
const HELD: usize = 16;
/// Reports that can wait to be read.
const REPORTS: usize = 1024;
/// Clips that can fade out behind their bar, or after a halt, at once.
const LEAVING: usize = 2 * TRACKS;
/// The smallest and largest block the engine sizes itself for. A larger callback is rendered in pieces.
const MIN_BLOCK: u32 = 64;
const MAX_BLOCK: u32 = 8192;

/// What you can press. All but [`Act::Halt`] and [`Act::Leave`] happen on the next bar.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Act {
    /// Start one clip. The one that plays on its track ends there.
    Clip {
        /// The column.
        track: usize,
        /// The row.
        scene: usize,
    },
    /// Start a whole row. A track that has nothing in it ends.
    Scene(usize),
    /// End a track. A clip that only waits there is taken back.
    Stop(usize),
    /// End every track.
    StopAll,
    /// Take back what waits on a track: it goes on as it is.
    Leave(usize),
    /// Everything is silent now, not on the bar.
    Halt,
}

#[derive(Debug)]
enum Order {
    /// Use this set from now on. Everything halts.
    Use(Arc<Set>),
    Do(Act),
}

/// Something happened on this output frame.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Report {
    /// The output frame, counted from the first one the engine rendered.
    pub frame: u64,
    /// What happened.
    pub what: What,
}

/// What a [`Report`] tells.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum What {
    /// What you pressed was taken.
    Took(Act),
    /// What you pressed changes nothing. If nothing plays, [`What::Rest`] is told once more. So every press is answered.
    Nothing,
    /// A track waits: for the clip of a scene, or with `None` for its end.
    Waits {
        /// The column.
        track: usize,
        /// The row.
        scene: Option<usize>,
        /// The output frame on which it will happen.
        at: u64,
    },
    /// Nothing waits on this track any more, and nothing happened.
    Left(usize),
    /// A round of a clip begins.
    Began {
        /// The column.
        track: usize,
        /// The row.
        scene: usize,
        /// How long this round is, in frames.
        frames: u64,
        /// The clip was started. If not, it went round.
        first: bool,
    },
    /// The track is silent from here on.
    Ended(usize),
    /// A beat, counted from 0. Every fourth one is a bar.
    Beat(u64),
    /// Nothing plays and nothing waits. The next clip begins at once.
    Rest,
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
    /// Every set the audio side may still hold. The last one is in use.
    held: Vec<Arc<Set>>,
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
    /// The sample rate the device granted. A set has to be made for it.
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

    fn order(&mut self, order: Order) -> Result<(), &'static str> {
        self.orders
            .push(order)
            .map_err(|_| "too many orders at once")
    }

    /// Use this set from now on. What plays, halts.
    pub fn use_set(&mut self, set: Arc<Set>) -> Result<(), String> {
        let rate = set.clock().rate();
        if rate != self.rate {
            let device = self.rate;
            return Err(format!(
                "the set is at {rate} Hz and the device at {device} Hz"
            ));
        }
        self.order(Order::Use(Arc::clone(&set)))?;
        // Freed here, once the audio side has let go of it: one handle left is this one.
        self.held.retain(|held| Arc::strong_count(held) > 1);
        self.held.push(set);
        Ok(())
    }

    /// Press something. Refused if there is nothing in that place of the grid.
    pub fn press(&mut self, act: Act) -> Result<(), &'static str> {
        let set = self.held.last().ok_or("there is no set yet")?;
        let there = match act {
            Act::Clip { track, scene } => set.cell(track, scene).is_some(),
            Act::Scene(scene) => scene < SCENES,
            Act::Stop(track) | Act::Leave(track) => track < TRACKS,
            Act::StopAll | Act::Halt => true,
        };
        if !there {
            return Err("there is no clip");
        }
        self.order(Order::Do(act))
    }

    /// The next report the audio side has made, in order.
    pub fn report(&mut self) -> Option<Report> {
        self.reports.pop()
    }
}

/// A round of a clip.
struct Voice {
    clip: Clip<Cell>,
    /// The output frame of its first frame.
    start: u64,
    /// The bar on which the next round begins.
    until: u64,
    /// It is on its way out.
    leaves: bool,
}

impl Voice {
    fn end(&self) -> u64 {
        self.start + self.clip.frames as u64
    }

    /// Fall silent from here on.
    fn leave(&mut self, here: u64, fade: usize) {
        if self.leaves {
            return;
        }
        let gone = (here - self.start) as usize;
        self.clip.frames = self.clip.frames.min(gone + fade);
        self.clip.fade_out = Fade {
            // The round can be over before the fall is.
            beyond: gone + fade - self.clip.frames,
            ..Fade::over(fade)
        };
        self.leaves = true;
    }
}

/// What a track waits for.
#[derive(Clone, Copy)]
enum Next {
    Scene(usize),
    End,
}

#[derive(Default)]
struct Track {
    voice: Option<Voice>,
    next: Option<Next>,
}

impl Track {
    fn busy(&self) -> bool {
        self.voice.is_some() || self.next.is_some()
    }
}

/// The audio side: everything the callback touches.
struct Audio {
    orders: Consumer<Order>,
    reports: Producer<Report>,
    set: Option<Arc<Set>>,
    tracks: [Track; TRACKS],
    leaving: [Option<Voice>; LEAVING],
    /// The beats are counted, from the output frame `origin` on.
    running: bool,
    origin: u64,
    /// The next beat, and the output frames that it and the next bar begin on.
    beat: u64,
    beat_at: u64,
    bar_at: u64,
    /// [`What::Rest`] is still to be told.
    awake: bool,
    left: Vec<f32>,
    right: Vec<f32>,
    /// The first output frame of this block.
    frame: u64,
    lost: u64,
    shared: Arc<Shared>,
}

impl Audio {
    fn tell(&mut self, frame: u64, what: What) {
        self.lost += u64::from(self.reports.push(Report { frame, what }).is_err());
    }

    fn obey(&mut self, order: Order) {
        let here = self.frame;
        match order {
            Order::Use(set) => {
                self.halt(here);
                // The control side keeps a handle to every set, so this frees nothing.
                self.set = Some(set);
            }
            Order::Do(act) => {
                if !self.does(act) {
                    self.tell(here, What::Nothing);
                    if !self.awake {
                        self.tell(here, What::Rest);
                    }
                    return;
                }
                self.tell(here, What::Took(act));
                match act {
                    Act::Clip { track, scene } => self.wait(here, track, Next::Scene(scene)),
                    Act::Scene(scene) => {
                        for track in 0..TRACKS {
                            if self.has(track, scene) {
                                self.wait(here, track, Next::Scene(scene));
                            } else {
                                self.stop(here, track);
                            }
                        }
                    }
                    Act::Stop(track) => self.stop(here, track),
                    Act::StopAll => (0..TRACKS).for_each(|track| self.stop(here, track)),
                    Act::Leave(track) => self.take_back(here, track),
                    Act::Halt => self.halt(here),
                }
            }
        }
    }

    fn has(&self, track: usize, scene: usize) -> bool {
        self.set
            .as_ref()
            .is_some_and(|set| set.cell(track, scene).is_some())
    }

    /// Whether it changes anything.
    fn does(&self, act: Act) -> bool {
        let busy = |track: usize| self.tracks.get(track).is_some_and(Track::busy);
        match act {
            Act::Clip { track, scene } => self.has(track, scene),
            Act::Scene(scene) => (0..TRACKS).any(|track| self.has(track, scene) || busy(track)),
            Act::Stop(track) => busy(track),
            Act::StopAll | Act::Halt => (0..TRACKS).any(busy),
            Act::Leave(track) => self.can_take_back(track),
        }
    }

    /// What waits can be taken back until the clip that plays begins to fall silent for it.
    fn can_take_back(&self, track: usize) -> bool {
        self.tracks.get(track).is_some_and(|track| {
            track.next.is_some() && !track.voice.as_ref().is_some_and(|voice| voice.leaves)
        })
    }

    fn take_back(&mut self, here: u64, track: usize) {
        if self.can_take_back(track) {
            self.tracks[track].next = None;
            self.tell(here, What::Left(track));
        }
    }

    /// Something happens on this track on the next bar. A bar that begins on this very frame is the next one.
    fn wait(&mut self, here: u64, track: usize, next: Next) {
        if !self.running {
            (self.running, self.awake) = (true, true);
            (self.origin, self.beat) = (here, 0);
            (self.beat_at, self.bar_at) = (here, here);
        }
        self.tracks[track].next = Some(next);
        let scene = match next {
            Next::Scene(scene) => Some(scene),
            Next::End => None,
        };
        let at = self.bar_at;
        self.tell(here, What::Waits { track, scene, at });
    }

    fn stop(&mut self, here: u64, track: usize) {
        if self.tracks[track].voice.is_some() {
            self.wait(here, track, Next::End);
        } else {
            self.take_back(here, track);
        }
    }

    /// Everything falls silent from here on, and the beats are no longer counted.
    fn halt(&mut self, here: u64) {
        let fade = self.fade();
        for track in 0..TRACKS {
            self.take_back(here, track);
            let Track { voice, next } = &mut self.tracks[track];
            *next = None;
            if let Some(mut voice) = voice.take() {
                voice.leave(here, fade);
                self.keep_leaving(voice, here);
                self.tell(here, What::Ended(track));
            }
        }
        self.running = false;
    }

    fn fade(&self) -> usize {
        self.set.as_ref().map_or(1, |set| set.clock().fade())
    }

    /// A clip that has left its track is heard until its fall is over.
    fn keep_leaving(&mut self, voice: Voice, here: u64) {
        if voice.end() <= here {
            return;
        }
        // A free slot, or else the one that is nearly silent.
        let slot = self
            .leaving
            .iter_mut()
            .min_by_key(|slot| slot.as_ref().map_or(0, Voice::end));
        if let Some(slot) = slot {
            *slot = Some(voice);
        }
    }

    /// A round of a clip begins here, on this bar.
    fn begin(&mut self, here: u64, bar: u64, track: usize, scene: usize, first: bool) {
        let Some(set) = &self.set else { return };
        let Some(cell) = set.cell(track, scene) else {
            return;
        };
        let until = bar + u64::from(cell.bars);
        // Not the length of its sound: the next round begins on the frame that its bar begins on.
        let frames = set.clock().bar(until) - set.clock().bar(bar);
        let sound = Cell {
            set: Arc::clone(set),
            track,
            scene,
        };
        self.tracks[track].voice = Some(Voice {
            clip: Clip {
                frames: frames as usize,
                ..Clip::whole(sound)
            },
            start: here,
            until,
            leaves: false,
        });
        let what = What::Began {
            track,
            scene,
            frames,
            first,
        };
        self.tell(here, what);
    }

    /// A bar begins here: what waited happens, and rounds that are over begin again.
    fn turn(&mut self, here: u64, bar: u64) {
        let fade = self.fade();
        for track in 0..TRACKS {
            let Track { voice, next } = &mut self.tracks[track];
            match next.take() {
                Some(next) => {
                    let old = voice.take();
                    let played = old.is_some();
                    if let Some(mut old) = old {
                        // If it was pressed on this very frame, the fall begins only now.
                        old.leave(here, fade);
                        self.keep_leaving(old, here);
                    }
                    match next {
                        Next::Scene(scene) => self.begin(here, bar, track, scene, true),
                        Next::End if played => self.tell(here, What::Ended(track)),
                        Next::End => {}
                    }
                }
                None => {
                    let over = voice.as_ref().filter(|voice| voice.until == bar);
                    if let Some(scene) = over.map(|voice| voice.clip.source.scene) {
                        self.begin(here, bar, track, scene, false);
                    }
                }
            }
        }
    }

    /// Everything that happens on the frame `here`, before it is rendered.
    fn happen(&mut self, here: u64) {
        let Some(set) = self.set.clone().filter(|_| self.running) else {
            return;
        };
        let clock = set.clock();
        let busy = |tracks: &[Track]| tracks.iter().any(Track::busy);
        if here == self.beat_at {
            // The first clip of all can have been taken back at once.
            self.running = busy(&self.tracks);
            if !self.running {
                return;
            }
            let (beat, bar) = (self.beat, self.beat / BEATS);
            self.tell(here, What::Beat(beat));
            if beat.is_multiple_of(BEATS) {
                self.turn(here, bar);
                self.bar_at = self.origin + clock.bar(bar + 1);
                self.running = busy(&self.tracks);
                if !self.running {
                    return;
                }
            }
            self.beat += 1;
            self.beat_at = self.origin + clock.beat(beat + 1);
        }
        // What has to go falls silent before the bar.
        let fade = clock.fade();
        if here + fade as u64 >= self.bar_at {
            for track in &mut self.tracks {
                if let (Some(voice), Some(_)) = (&mut track.voice, track.next) {
                    voice.leave(here, fade);
                }
            }
        }
    }

    /// Render `count` frames from `offset` on. Nothing begins or ends inside.
    fn mix(&mut self, here: u64, offset: usize, count: usize) {
        let (l, r) = (
            &mut self.left[offset..offset + count],
            &mut self.right[offset..offset + count],
        );
        l.fill(0.0);
        r.fill(0.0);
        let playing = self.tracks.iter().filter_map(|track| track.voice.as_ref());
        for voice in playing.chain(self.leaving.iter().flatten()) {
            let from = here as i64 - voice.start as i64;
            voice.clip.mix(from as isize, &mut [&mut *l, &mut *r]);
        }
        for slot in &mut self.leaving {
            // The control side keeps a handle to every set, so this frees nothing.
            drop(slot.take_if(|voice| voice.end() <= here + count as u64));
        }
    }

    /// Render one block of at most `left.len()` frames into `out` (interleaved, `channels` wide).
    fn block(&mut self, out: &mut [f32], channels: usize) {
        let frames = (out.len() / channels).min(self.left.len());

        // 1. What the control side asked for.
        while let Some(order) = self.orders.pop() {
            self.obey(order);
        }

        // 2. The samples, up to every beat and to every fall that begins in this block.
        let mut done = 0;
        while done < frames {
            let here = self.frame + done as u64;
            self.happen(here);
            if self.awake && !self.running && self.leaving.iter().all(Option::is_none) {
                self.awake = false;
                self.tell(here, What::Rest);
            }
            let mut until = self.frame + frames as u64;
            if self.running {
                until = until.min(self.beat_at);
                let fall = self.bar_at.saturating_sub(self.fade() as u64);
                if fall > here {
                    until = until.min(fall);
                }
            } else if self.awake {
                // To the end of the last fall, so that the rest is told on its frame.
                let ends = self.leaving.iter().flatten().map(Voice::end);
                until = until.min(ends.max().unwrap_or(until));
            }
            let count = (until - here) as usize;
            self.mix(here, done, count);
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
        held: Vec::with_capacity(HELD),
        shared: Arc::clone(&shared),
    };
    let audio = Audio {
        orders,
        reports: report,
        set: None,
        tracks: Default::default(),
        leaving: [const { None }; LEAVING],
        running: false,
        origin: 0,
        beat: 0,
        beat_at: 0,
        bar_at: 0,
        awake: false,
        left: vec![0.0; block],
        right: vec![0.0; block],
        frame: 0,
        lost: 0,
        shared,
    };
    (control, audio)
}
