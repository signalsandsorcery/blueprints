//! The engine: a control side and an audio side, joined by queues that never lock.
//!
//! ```text
//!  control                                   audio (the device's callback)
//!  ───────                                   ─────────────────────────────
//!  pads, Record, Undo ─── ring ──►  the instrument ──┬───────────────► + ──► limiter ──► device
//!  an empty tape      ─── ring ──►                   └──► the looper ──┤
//!  a used tape        ◄── ring ───                        the beat ────┘
//!  what happened      ◄── ring ───
//! ```
//!
//! The looper gets what the instrument plays, before anything else is added. So the beat is never recorded, and neither is
//! a layer that comes round while you play the next one.
//!
//! The audio side never allocates, frees, locks or waits. The memory for a layer is made by `Control::record`, sent as an
//! empty [`Tape`], and comes back when nothing needs it any more. Until then the control side has a handle to it too, and
//! can copy a layer for a file.

use std::sync::Arc;
use std::sync::atomic::{AtomicI64, AtomicU32, AtomicU64, Ordering};
use std::sync::mpsc;

use aethergate::{Granted, Io, Offline, Process};
use cantrips::limiter::{Limiter, LimiterConfig};
use cantrips_synth::{Instrument, NoteId};
use runecraft_core::handoff::{Consumer, Producer, ring};

use crate::clock::{Clock, STEPS, join};
use crate::looper::{FIRST, LENGTHS, Looper, Pictures, Report, Tape};
use crate::voice::{Note, PADS, Sound, TABLE};

/// The tempo until another one is set.
pub const TEMPO: f64 = 97.0;
/// Orders that can wait for the next block.
const ORDERS: usize = 512;
/// Reports that can wait to be read.
const REPORTS: usize = 1024;
/// Tapes that can be on their way or in use at once.
const TAPES: usize = 16;
/// Notes at once, for each sound.
const NOTES: usize = 8;
/// The smallest and largest block the engine sizes itself for. A larger callback is rendered in pieces.
const MIN_BLOCK: u32 = 64;
const MAX_BLOCK: u32 = 8192;

/// The beat: the pad of the drums for each eighth of a bar, and how hard. Quiet, and the same all the time.
const BEAT: [&[(usize, f32)]; 8] = [
    &[(0, 0.45), (2, 0.25)],
    &[(2, 0.16)],
    &[(7, 0.30), (2, 0.25)],
    &[(2, 0.16)],
    &[(0, 0.42), (2, 0.25)],
    &[(2, 0.16)],
    &[(7, 0.30), (2, 0.25)],
    &[(2, 0.16)],
];

enum Order {
    NoteOn {
        sound: Sound,
        id: u64,
        key: f32,
        velocity: f32,
        at: u64,
    },
    NoteOff {
        sound: Sound,
        id: u64,
        at: u64,
    },
    Play,
    Stop,
    Record(Arc<Tape>),
    Lay(Arc<Tape>),
    Undo,
    Redo,
    Clear,
    Level(usize, f32),
    Mute(usize, bool),
    Beat(bool),
    Use(Arc<Clock>),
}

/// What you can press besides the pads.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Act {
    /// Run. The first bar begins 10 ms later.
    Play,
    /// Fall silent. The layers stay.
    Stop,
    /// Record a layer of so many bars, from the next free bar on.
    Record(u32),
    /// Take back what waits, what is being recorded, or the last layer.
    Undo,
    /// Bring the layer back that was taken off last.
    Redo,
    /// Every layer goes.
    Clear,
}

#[derive(Debug, Default)]
struct Shared {
    frames: AtomicU64,
    lost: AtomicU64,
    /// The output frame of bar 0, and whether the loop runs.
    origin: AtomicI64,
    running: AtomicU32,
    pictures: Arc<Pictures>,
}

/// The control side. Use it from one thread at a time.
pub struct Control {
    orders: Producer<Order>,
    reports: Consumer<Report>,
    gone: Consumer<Arc<Tape>>,
    /// Tapes that have not come back, and the number of the last one that was made.
    tapes: Vec<Arc<Tape>>,
    made: u64,
    /// Every clock the audio side may still hold. The last one is in use, or will be on the next bar.
    clocks: Vec<Arc<Clock>>,
    shared: Arc<Shared>,
}

impl std::fmt::Debug for Control {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Control")
            .field("tapes", &self.tapes.len())
            .finish_non_exhaustive()
    }
}

impl Control {
    /// The clock that was set last.
    pub fn clock(&self) -> &Clock {
        &self.clocks[self.clocks.len() - 1]
    }

    /// Frames the audio side has rendered.
    pub fn now(&self) -> u64 {
        self.shared.frames.load(Ordering::Acquire)
    }

    /// Orders and reports that were lost because nobody read in time. It should stay 0.
    pub fn lost(&self) -> u64 {
        self.shared.lost.load(Ordering::Relaxed)
    }

    /// The output frame on which a sixteenth begins, counted from the first bar. `None` while the loop does not run.
    pub fn sixteenth(&self, step: u64) -> Option<u64> {
        if self.shared.running.load(Ordering::Acquire) == 0 {
            return None;
        }
        let frame = self.clock().sixteenth(FIRST * STEPS + step) as i64;
        u64::try_from(self.shared.origin.load(Ordering::Relaxed) + frame).ok()
    }

    /// The pictures of the layers.
    pub fn pictures(&self) -> &Pictures {
        &self.shared.pictures
    }

    fn order(&mut self, order: Order) -> Result<(), String> {
        self.orders
            .push(order)
            .map_err(|_| "too many orders at once".into())
    }

    /// Free the tapes that are not needed any more. [`Control::act`] does it too.
    pub fn tend(&mut self) {
        while let Some(tape) = self.gone.pop() {
            self.tapes.retain(|kept| kept.id() != tape.id());
        }
    }

    /// Another tempo, from the next bar on. While there are layers it is refused, with a report: they were played in the old
    /// one.
    pub fn tempo(&mut self, tempo: f64) -> Result<(), String> {
        let clock = Arc::new(Clock::new(self.clock().rate(), tempo)?);
        self.order(Order::Use(Arc::clone(&clock)))?;
        // Freed here, once the audio side has let go of it: one handle left is this one.
        self.clocks.retain(|clock| Arc::strong_count(clock) > 1);
        self.clocks.push(clock);
        Ok(())
    }

    /// Press something. What it does comes back as a report.
    pub fn act(&mut self, act: Act) -> Result<(), String> {
        self.tend();
        let order = match act {
            Act::Play => Order::Play,
            Act::Stop => Order::Stop,
            Act::Undo => Order::Undo,
            Act::Redo => Order::Redo,
            Act::Clear => Order::Clear,
            Act::Record(bars) => {
                let tape = self.new_tape(bars)?;
                return self.send_tape(tape, Order::Record);
            }
        };
        self.order(order)
    }

    fn new_tape(&mut self, bars: u32) -> Result<Tape, String> {
        if !LENGTHS.contains(&bars) {
            return Err(format!("a layer lasts 1, 2 or 4 bars, not {bars}"));
        }
        if self.tapes.len() == TAPES {
            return Err("too many tapes are on their way".into());
        }
        self.made += 1;
        Ok(Tape::new(self.clock(), bars, self.made))
    }

    fn send_tape(&mut self, tape: Tape, order: fn(Arc<Tape>) -> Order) -> Result<(), String> {
        let tape = Arc::new(tape);
        self.order(order(Arc::clone(&tape)))?;
        self.tapes.push(tape);
        Ok(())
    }

    /// The tape of a layer that was reported as recorded and is still there. Every frame of it is on it once the layer goes
    /// round.
    pub fn tape(&mut self, layer: usize) -> Option<&Tape> {
        self.tend();
        let id = self.shared.pictures.tape(layer);
        let tape = self.tapes.iter().find(|tape| tape.id() == id);
        tape.map(Arc::as_ref)
    }

    /// Put a layer in before the first Play, from what [`Tape::copy`] gave: of an engine with this sample rate, at the tempo
    /// that is set. `begins` is [`Tape::begins`].
    pub fn lay(&mut self, bars: u32, begins: u64, sides: [&[f32]; 2]) -> Result<(), String> {
        self.tend();
        let tape = self.new_tape(bars)?;
        tape.fill(begins, sides)?;
        self.send_tape(tape, Order::Lay)
    }

    /// Where the layers that [`Control::lay`] put in go round together, once they have been heard for a while: an output frame
    /// if Play is pressed on the first one, and how many frames the round has. It is a round of the longest layer. `None`
    /// without layers.
    pub fn round(&self) -> Option<(u64, u64)> {
        // Of several that are as long, the one that was recorded first: the last maximum from behind.
        let longest = self.tapes.iter().rev().max_by_key(|tape| tape.bars())?;
        let bars = u64::from(longest.bars());
        // The bars are counted from FIRST, a multiple of every length. One round goes by first.
        let bar = FIRST + bars + longest.begins();
        let clock = self.clock();
        let begin = join(clock.rate()) as u64 + clock.bar(bar) - clock.bar(FIRST);
        Some((begin, clock.bar(bar + bars) - clock.bar(bar)))
    }

    /// A pad goes down on output frame `at`. A frame that has passed means now. The same `id` lets it go.
    pub fn pad_down(
        &mut self,
        sound: Sound,
        id: u64,
        pad: usize,
        velocity: f32,
        at: u64,
    ) -> Result<(), String> {
        let key = sound.key(pad % PADS);
        self.order(Order::NoteOn {
            sound,
            id,
            key,
            velocity,
            at,
        })
    }

    /// A pad goes up on output frame `at`.
    pub fn pad_up(&mut self, sound: Sound, id: u64, at: u64) -> Result<(), String> {
        self.order(Order::NoteOff { sound, id, at })
    }

    /// How loud a layer is: 1 is as it was played.
    pub fn level(&mut self, layer: usize, level: f32) -> Result<(), String> {
        self.order(Order::Level(layer, level))
    }

    /// Whether a layer is silent for now. It goes round all the same.
    pub fn mute(&mut self, layer: usize, mute: bool) -> Result<(), String> {
        self.order(Order::Mute(layer, mute))
    }

    /// Whether the beat is heard.
    pub fn beat(&mut self, on: bool) -> Result<(), String> {
        self.order(Order::Beat(on))
    }

    /// The next report the audio side has made, in order.
    pub fn report(&mut self) -> Option<Report> {
        self.reports.pop()
    }
}

type Sides = [Vec<f32>; 2];

/// The audio side: everything the callback touches.
struct Audio {
    orders: Consumer<Order>,
    /// One for each sound.
    band: [Instrument<Note>; 4],
    beat: Instrument<Note>,
    beat_on: bool,
    looper: Looper,
    limiter: Limiter,
    /// What is played, what the loop adds to it, and room for one instrument.
    live: Sides,
    mix: Sides,
    one: Sides,
    /// The first output frame of this block.
    frame: u64,
    refused: u64,
    shared: Arc<Shared>,
}

impl Audio {
    fn obey(&mut self, order: Order) {
        let here = self.frame as i64;
        let ahead = |at: u64| at.saturating_sub(self.frame) as usize;
        let taken = match order {
            Order::NoteOn {
                sound,
                id,
                key,
                velocity,
                at,
            } => self.band[sound as usize].note_on(NoteId(id), key, velocity, ahead(at)),
            Order::NoteOff { sound, id, at } => {
                self.band[sound as usize].note_off(NoteId(id), ahead(at))
            }
            order => {
                match order {
                    Order::Play => self.looper.play(),
                    Order::Stop => {
                        self.looper.stop(here);
                        self.band.iter_mut().for_each(Instrument::all_sound_off);
                        self.beat.all_sound_off();
                    }
                    Order::Record(tape) => self.looper.record(here, tape),
                    Order::Lay(tape) => self.looper.lay(here, tape),
                    Order::Undo => self.looper.undo(here),
                    Order::Redo => self.looper.redo(here),
                    Order::Clear => self.looper.clear(here),
                    Order::Level(layer, level) => self.looper.level(layer, level),
                    Order::Mute(layer, mute) => self.looper.mute(layer, mute),
                    Order::Beat(on) => self.beat_on = on,
                    Order::Use(clock) => self.looper.use_clock(here, clock),
                    Order::NoteOn { .. } | Order::NoteOff { .. } => {}
                }
                true
            }
        };
        self.refused += u64::from(!taken);
    }

    /// The notes of the beat that begin in the next `frames` frames.
    fn plan_beat(&mut self, frames: usize) {
        let Some((clock, origin)) = self.looper.running().filter(|_| self.beat_on) else {
            return;
        };
        let here = self.frame as i64;
        // An eighth lasts 30 / tempo seconds: look from a little before the one that is near.
        let eighth = |n: u64| origin + clock.sixteenth(2 * n) as i64;
        let near = (here - origin) as f64 * clock.tempo() / 30.0 / f64::from(clock.rate());
        let from = (near as u64).saturating_sub(1).max(8 * FIRST);
        for n in from.. {
            let at = eighth(n);
            if at >= here + frames as i64 {
                break;
            }
            if at < here {
                continue;
            }
            for (pad, velocity) in BEAT[(n % 8) as usize] {
                let (id, ahead) = (NoteId(*pad as u64), (at - here) as usize);
                let key = Sound::Drums.key(*pad);
                let taken = self.beat.note_on(id, key, *velocity, ahead)
                    && self.beat.note_off(id, ahead + 1);
                self.refused += u64::from(!taken);
            }
        }
    }

    /// Render one block of at most `one[0].len()` frames into `out` (interleaved, `channels` wide).
    fn block(&mut self, out: &mut [f32], channels: usize) {
        let frames = (out.len() / channels).min(self.one[0].len());

        // 1. What the control side asked for.
        while let Some(order) = self.orders.pop() {
            self.obey(order);
        }

        // 2. What is played by hand.
        let [live_l, live_r] = self.live.each_mut().map(|side| &mut side[..frames]);
        let [one_l, one_r] = self.one.each_mut().map(|side| &mut side[..frames]);
        live_l.fill(0.0);
        live_r.fill(0.0);
        for instrument in &mut self.band {
            instrument.process(one_l, one_r);
            add(live_l, one_l);
            add(live_r, one_r);
        }

        // 3. It goes onto the tape, and what is on the tapes comes round.
        let live = self.live.each_ref().map(|side| &side[..frames]);
        let mut mix = self.mix.each_mut().map(|side| &mut side[..frames]);
        for (mix, live) in mix.iter_mut().zip(live) {
            mix.copy_from_slice(live);
        }
        self.looper.process(self.frame as i64, live, mix);

        // 4. The beat. It is planned now, because the loop may have begun to run in this block: then its first bar is still
        //    ahead.
        self.plan_beat(frames);
        let [one_l, one_r] = self.one.each_mut().map(|side| &mut side[..frames]);
        self.beat.process(one_l, one_r);
        let [l, r] = self.mix.each_mut().map(|side| &mut side[..frames]);
        add(l, one_l);
        add(r, one_r);
        // On an error the limiter has silenced the buffers, which is the safe output.
        let _ = self.limiter.process(&mut [&mut *l, &mut *r]);

        // 5. Hand the block to the device in its layout.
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

        // 6. Publish.
        self.frame += frames as u64;
        let shared = &self.shared;
        let faults: u64 = self.band.iter().map(Instrument::faults).sum();
        shared.lost.store(
            self.looper.lost() + self.refused + faults + self.beat.faults(),
            Ordering::Relaxed,
        );
        let running = self.looper.running().map(|(_, origin)| origin);
        shared.origin.store(running.unwrap_or(0), Ordering::Relaxed);
        shared
            .running
            .store(u32::from(running.is_some()), Ordering::Release);
        shared.frames.store(self.frame, Ordering::Release);
    }
}

fn add(to: &mut [f32], from: &[f32]) {
    for (to, from) in to.iter_mut().zip(from) {
        *to += from;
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
        self.audio = None;
        if let Ok((control, audio)) = build(granted.rate, granted.max_frames_per_call) {
            self.audio = Some(audio);
            let _ = self.ready.send(control);
        }
    }

    fn process(&mut self, io: &mut Io<'_>) {
        let channels = io.channels.max(1);
        let Some(audio) = self.audio.as_mut() else {
            io.output.fill(0.0);
            return;
        };
        // A callback larger than the size the device promised is rendered in pieces.
        let most = audio.one[0].len() * channels;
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
        .map_err(|_| format!("the engine does not run at {rate} Hz"))?;
    Ok((renderer, control))
}

fn build(rate: u32, max_frames: u32) -> Result<(Control, Audio), String> {
    let block = max_frames.clamp(MIN_BLOCK, MAX_BLOCK) as usize;
    let clock = Arc::new(Clock::new(rate, TEMPO)?);
    let limiter = Limiter::new(rate, 2, LimiterConfig::SAFETY).map_err(|e| e.to_string())?;
    let (order, orders) = ring::<Order>(ORDERS);
    let (report, reports) = ring::<Report>(REPORTS);
    let (tape, gone) = ring::<Arc<Tape>>(TAPES);
    let shared = Arc::new(Shared::default());
    let mut looper = Looper::new(rate, block, tape, report, Arc::clone(&shared.pictures));
    looper.use_clock(0, Arc::clone(&clock));
    let instrument = |sound: Sound| {
        Instrument::new(rate, &TABLE, NOTES, |number| Note::new(rate, sound, number))
            .map_err(|e| e.to_string())
    };
    let [one, two, three, four] = Sound::ALL.map(instrument);
    let sides = || [vec![0.0; block], vec![0.0; block]];
    let control = Control {
        orders: order,
        reports,
        gone,
        tapes: Vec::with_capacity(TAPES),
        made: 0,
        clocks: vec![clock],
        shared: Arc::clone(&shared),
    };
    let audio = Audio {
        orders,
        band: [one?, two?, three?, four?],
        beat: instrument(Sound::Drums)?,
        beat_on: true,
        looper,
        limiter,
        live: sides(),
        mix: sides(),
        one: sides(),
        frame: 0,
        refused: 0,
        shared,
    };
    Ok((control, audio))
}
