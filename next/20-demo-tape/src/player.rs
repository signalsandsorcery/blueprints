//! The audio side: [`Player`] makes the sound, [`Capture`] takes the input in.
//!
//! ```text
//!  beat ───────────────────────────► × beat level ──┐
//!                                                    + ──► out
//!  chosen take ──► fades at its ends ──► × take level ──► pan ──┘
//!
//!  in ──► first channel, in blocks with their device frame ──► ring ──► the control side
//! ```
//!
//! Neither waits for the other or for the control side. They are told what to do through a ring ([`Order`]) and tell
//! what they did through rings ([`Told`], the calls, the input blocks): no lock, no allocation, and no system call
//! except reading the clock where two devices need one.
//!
//! Where the input and the output are one stream (a browser), [`Duplex`] is both in one call. Where they are two
//! streams (a sound card), each is a process of its own, and both stamp their calls with one clock so that
//! `aethergate::align` can line them up.
//!
//! A take is handed over as an [`Arc`] and never copied. The control side keeps its own handle for as long as the
//! player may have one, so the player never frees memory.

use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Instant;

use aethergate::align::{Call, Laid};
use aethergate::{Granted, Io, IoTime, Process};
use cantrips::clip::{Clip, Fade};
use cantrips::gain::{Balance, BalanceConfig, BalanceLaw, Gain, GainConfig, MIN_DB};
use runecraft_core::handoff::{Consumer, Producer, ring};

use crate::beat::Beat;

/// How many takes there is room for.
pub const SLOTS: usize = 3;
/// The most input frames one block carries. A longer call is split into several blocks.
pub const BLOCK_FRAMES: usize = 1024;
/// Input blocks the ring holds: at 48 kHz, 1.3 s that the control side may be late.
const INPUT_BLOCKS: usize = 64;
/// Calls of the output the ring holds.
const OUTPUT_CALLS: usize = 4096;
/// The player works in pieces of at most this many frames, whatever the size of a call.
const PIECE: usize = 256;
/// A change of the mix, a stop and the end of a take fade over this many seconds.
pub const FADE_SECONDS: f32 = 0.01;
/// The beginning of a take fades in over this many seconds: a note that rings over the downbeat does not click, and
/// one that is struck on it keeps its attack.
pub const RISE_SECONDS: f32 = 0.003;
/// The range of the two levels in dB. At the lowest a level is silent.
pub const LEVELS: (f32, f32) = (-48.0, 6.0);

/// What is heard beside the transport: which take, how loud, where, and how loud the beat.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Mix {
    /// The take that is heard, or none. A slot that has no take yet is silent until it has one.
    pub chosen: Option<usize>,
    /// The take's level in dB, within [`LEVELS`].
    pub take_db: f32,
    /// The take's place: −1 is left, 0 the middle, 1 right. In the middle the take is on both sides as it is; to one
    /// side, the other side gets less of it.
    pub pan: f32,
    /// The beat's level in dB, within [`LEVELS`].
    pub beat_db: f32,
}

impl Mix {
    /// The first take that there will be, in the middle, and both levels at 0 dB.
    pub const START: Mix = Mix {
        chosen: None,
        take_db: 0.0,
        pan: 0.0,
        beat_db: 0.0,
    };
}

/// What the control side tells the player.
#[derive(Debug)]
pub enum Order {
    /// Play the loop from its beginning.
    Play,
    /// Count one bar in, then play the loop from its beginning. With a frame, the count-in begins on that device
    /// frame (or at once if it is past); without, as soon as it can.
    Record {
        /// The device frame the count-in begins on.
        at: Option<u64>,
    },
    /// Stop.
    Stop,
    /// A slot's take, or that it has none any more.
    Take {
        /// The slot.
        slot: usize,
        /// Its take.
        take: Option<Arc<Laid>>,
    },
    /// The mix.
    Mix(Mix),
}

/// What the player tells the control side.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Told {
    /// It began on device frame `start`, and the loop begins `lead` frames after that: a bar if it counts in.
    Began {
        /// The first frame of the count-in, or of the loop.
        start: u64,
        /// Frames of count-in before the loop.
        lead: u64,
    },
}

/// One block of the input: its first channel.
#[derive(Clone, Copy)]
pub struct InBlock {
    /// The device frame of its first frame.
    pub frame: u64,
    /// When the call that brought it began, on the clock both sides share. 0 where they are one stream.
    pub ns: u64,
    /// How many frames it has.
    pub frames: u32,
    /// Frames the device says it lost just before it.
    pub lost: u64,
    /// Whether there was an input. Without one the samples are silence and are not laid down.
    pub there: bool,
    /// The samples.
    pub samples: [f32; BLOCK_FRAMES],
}

impl Default for InBlock {
    fn default() -> InBlock {
        InBlock {
            frame: 0,
            ns: 0,
            frames: 0,
            lost: 0,
            there: false,
            samples: [0.0; BLOCK_FRAMES],
        }
    }
}

/// The clock that both callbacks stamp their calls with, where there are two streams.
#[derive(Clone, Copy, Debug)]
pub enum Clock {
    /// The time the backend gives each call: right where both streams are on one host clock.
    Host,
    /// The time since a moment, read in the callback: for backends whose times of two streams cannot be compared.
    Since(Instant),
}

impl Clock {
    fn now(self, time: &IoTime) -> u64 {
        match self {
            Clock::Host => time.host_ns,
            Clock::Since(from) => from.elapsed().as_nanos() as u64,
        }
    }
}

/// What the callbacks count.
#[derive(Debug, Default)]
pub struct Counters {
    /// Input frames that found the ring full: the control side was late.
    pub in_dropped_frames: AtomicU64,
    /// Input samples that were no number, or infinite. They are silence.
    pub in_bad_samples: AtomicU64,
    /// Output calls whose stamp found the ring full.
    pub out_calls_dropped: AtomicU64,
    /// Calls of a player that was made for another sample rate. It stays silent.
    pub wrong_rate_calls: AtomicU64,
}

impl Counters {
    fn add(counter: &AtomicU64, n: u64) {
        counter.fetch_add(n, Ordering::Relaxed);
    }

    /// Read one.
    pub fn read(counter: &AtomicU64) -> u64 {
        counter.load(Ordering::Relaxed)
    }
}

/// The control side's ends of the rings.
pub struct Ends {
    /// Orders to the player.
    pub orders: Producer<Order>,
    /// What the player did.
    pub told: Consumer<Told>,
    /// The output's calls, where there are two streams.
    pub out_calls: Consumer<Call>,
    /// The input.
    pub in_blocks: Consumer<InBlock>,
    /// The callbacks' counts.
    pub counters: Arc<Counters>,
}

/// A player, a capture and the control side's ends, joined by fresh rings. With a clock, both stamp their calls for
/// two streams. Without one they are meant for one stream ([`Duplex`]), and no call is stamped.
pub fn parts(beat: Arc<Beat>, clock: Option<Clock>) -> Result<(Player, Capture, Ends), String> {
    let (orders, taken) = ring(64);
    let (tell, told) = ring(16);
    let (calls, out_calls) = ring(OUTPUT_CALLS);
    let (blocks, in_blocks) = ring(INPUT_BLOCKS);
    let counters = Arc::new(Counters::default());
    let rate = beat.rate;
    let glide_ms = FADE_SECONDS * 1000.0;
    let level = GainConfig {
        level_db: 0.0,
        glide_ms,
    };
    let middle = BalanceConfig {
        law: BalanceLaw::Cut,
        position: 0.0,
        glide_ms,
    };
    let wrong = |error| format!("a sample rate of {rate} Hz: {error:?}");
    let fade = (FADE_SECONDS * rate as f32) as usize;
    let rise = (RISE_SECONDS * rate as f32) as usize;
    let player = Player {
        beat,
        clock,
        orders: taken,
        told: tell,
        calls,
        counters: counters.clone(),
        takes: [None, None, None],
        heard: [0.0; SLOTS],
        mix: Mix::START,
        fade,
        rise,
        beat_gain: Gain::new(rate, 2, level).map_err(wrong)?,
        take_gain: Gain::new(rate, 1, level).map_err(wrong)?,
        pan: Balance::new(rate, middle).map_err(wrong)?,
        right_rate: false,
        running: false,
        start: 0,
        lead: 0,
        closing: 0,
        next: None,
        left: [0.0; PIECE],
        right: [0.0; PIECE],
        take_left: [0.0; PIECE],
        take_right: [0.0; PIECE],
        one: [0.0; PIECE],
    };
    let capture = Capture {
        clock,
        blocks,
        counters: counters.clone(),
        block: Box::default(),
    };
    let ends = Ends {
        orders,
        told,
        out_calls,
        in_blocks,
        counters,
    };
    Ok((player, capture, ends))
}

/// The output callback: the count-in, the beat and the chosen take.
pub struct Player {
    beat: Arc<Beat>,
    clock: Option<Clock>,
    orders: Consumer<Order>,
    told: Producer<Told>,
    calls: Producer<Call>,
    counters: Arc<Counters>,
    takes: [Option<Arc<Laid>>; SLOTS],
    /// How much of each take is in the mix now: 0 to 1, a step nearer to where it should be with every frame.
    heard: [f32; SLOTS],
    mix: Mix,
    /// The frames of [`FADE_SECONDS`] and of [`RISE_SECONDS`].
    fade: usize,
    rise: usize,
    beat_gain: Gain,
    take_gain: Gain,
    pan: Balance,
    right_rate: bool,
    /// Whether it plays, the device frame it began on, and the frames of count-in before the loop.
    running: bool,
    start: u64,
    lead: u64,
    /// While it stops: the frames of the fade that are still to come.
    closing: usize,
    /// What begins when it has stopped: the frames of count-in, and the device frame to wait for.
    next: Option<(u64, Option<u64>)>,
    left: [f32; PIECE],
    right: [f32; PIECE],
    take_left: [f32; PIECE],
    take_right: [f32; PIECE],
    one: [f32; PIECE],
}

impl Player {
    fn obey(&mut self, order: Order) {
        match order {
            Order::Play => self.begin_after(0, None),
            Order::Record { at } => self.begin_after(self.beat.count_in.frames() as u64, at),
            Order::Stop => {
                self.next = None;
                self.close();
            }
            Order::Take { slot, take } => {
                if let Some(place) = self.takes.get_mut(slot) {
                    // The take that was here is let go of. The control side still holds it, so nothing is freed here.
                    *place = take;
                    // Another sound in the same slot does not go on where the last one was.
                    self.heard[slot] = 0.0;
                }
            }
            Order::Mix(mix) => {
                self.mix = mix;
                let silent = |db: f32| if db <= LEVELS.0 { MIN_DB } else { db };
                self.beat_gain.set_level_db(silent(mix.beat_db));
                self.take_gain.set_level_db(silent(mix.take_db));
                self.pan.set_position(mix.pan);
                if !self.running {
                    self.settle();
                }
            }
        }
    }

    /// Stop what plays with a fade, and begin after it.
    fn begin_after(&mut self, lead: u64, at: Option<u64>) {
        self.next = Some((lead, at));
        self.close();
    }

    fn close(&mut self) {
        if self.running && self.closing == 0 {
            self.closing = self.fade.max(1);
        }
    }

    /// Everything that glides is where it should be: nothing is heard to move when it begins.
    fn settle(&mut self) {
        self.beat_gain.reset();
        self.take_gain.reset();
        self.pan.reset();
        for (slot, heard) in self.heard.iter_mut().enumerate() {
            *heard = if self.mix.chosen == Some(slot) {
                1.0
            } else {
                0.0
            };
        }
    }

    /// `n` frames into the scratch buffers: of the count-in from its frame `at`, or of the loop.
    fn piece(&mut self, counting: bool, at: usize, n: usize) {
        let (left, right) = (&mut self.left[..n], &mut self.right[..n]);
        left.fill(0.0);
        right.fill(0.0);
        if counting {
            let clicks = &self.beat.count_in;
            Clip::whole([&clicks.left, &clicks.right]).mix(at as isize, &mut [left, right]);
            return;
        }
        let round = &self.beat.round;
        Clip::whole([&round.left, &round.right]).mix(at as isize, &mut [&mut *left, &mut *right]);
        // The buffers are as long as each other and there are as many as the gain was made for: this cannot fail.
        let _ = self.beat_gain.process(&mut [&mut *left, &mut *right]);

        let (take_left, one) = (&mut self.take_left[..n], &mut self.one[..n]);
        take_left.fill(0.0);
        let mut any = false;
        let step = 1.0 / self.fade.max(1) as f32;
        for slot in 0..SLOTS {
            let wanted = if self.mix.chosen == Some(slot) {
                1.0
            } else {
                0.0
            };
            let Some(take) = self.takes[slot].as_ref() else {
                continue;
            };
            if wanted == 0.0 && self.heard[slot] == 0.0 {
                continue;
            }
            // The take fades at both ends: where it begins, and where what was laid down of it ends. So the loop has
            // no step where it comes round, and a take that is shorter than the loop does not end with a click. The
            // take itself is left as it was recorded.
            let mut clip = Clip::whole(take.samples());
            clip.fade_in = Fade::over(self.rise);
            clip.fade_out = Fade::over(self.fade);
            one.fill(0.0);
            clip.mix(at as isize, &mut [&mut *one]);
            let mut heard = self.heard[slot];
            for (sum, sample) in take_left.iter_mut().zip(one.iter()) {
                if heard < wanted {
                    heard = (heard + step).min(1.0);
                } else if heard > wanted {
                    heard = (heard - step).max(0.0);
                }
                *sum += heard * sample;
            }
            self.heard[slot] = heard;
            any = true;
        }
        if !any {
            return;
        }
        let _ = self.take_gain.process(&mut [&mut *take_left]);
        let take_right = &mut self.take_right[..n];
        take_right.copy_from_slice(take_left);
        let _ = self.pan.process(take_left, take_right);
        for i in 0..n {
            left[i] += take_left[i];
            right[i] += take_right[i];
        }
    }
}

impl Process for Player {
    fn prepare(&mut self, granted: &Granted) {
        self.right_rate = granted.rate == self.beat.rate;
        self.running = false;
        self.closing = 0;
        self.next = None;
    }

    fn process(&mut self, io: &mut Io<'_>) {
        io.output.fill(0.0);
        let now = io.time.device_frame;
        if let Some(clock) = self.clock {
            let call = Call {
                frame: now,
                frames: io.frames as u32,
                ns: clock.now(&io.time),
            };
            if self.calls.push(call).is_err() {
                Counters::add(&self.counters.out_calls_dropped, 1);
            }
        }
        while let Some(order) = self.orders.pop() {
            self.obey(order);
        }
        if !self.right_rate {
            Counters::add(&self.counters.wrong_rate_calls, 1);
            return;
        }
        let channels = io.channels.max(1);
        let round = self.beat.round.frames() as u64;
        let mut done = 0;
        while done < io.frames {
            let frame = now + done as u64;
            if !self.running {
                let Some((lead, at)) = self.next else {
                    break;
                };
                // Silence up to the frame it was asked to begin on.
                let wait = at.map_or(0, |at| at.saturating_sub(frame));
                if wait > 0 {
                    done += (wait.min((io.frames - done) as u64)) as usize;
                    continue;
                }
                self.next = None;
                self.running = true;
                (self.start, self.lead) = (frame, lead);
                self.settle();
                // If this finds the ring full, the control side never learns of the beginning; it has room for
                // sixteen beginnings that nobody read.
                let _ = self.told.push(Told::Began { start: frame, lead });
            }
            // Where this piece is, and how far it may go: to the end of the count-in or of the loop.
            let place = frame.saturating_sub(self.start);
            let (counting, at, until) = if place < self.lead {
                (true, place, self.lead - place)
            } else {
                let at = (place - self.lead) % round;
                (false, at, round - at)
            };
            let mut n = (io.frames - done).min(PIECE).min(until as usize);
            if self.closing > 0 {
                n = n.min(self.closing);
            }
            self.piece(counting, at as usize, n);
            if self.closing > 0 {
                for i in 0..n {
                    let level = (self.closing - 1 - i) as f32 / self.fade.max(1) as f32;
                    self.left[i] *= level;
                    self.right[i] *= level;
                }
                self.closing -= n;
                self.running = self.closing > 0;
            }
            let out = io.output[done * channels..].chunks_exact_mut(channels);
            for (i, frame) in out.take(n).enumerate() {
                if channels == 1 {
                    frame[0] = 0.5 * (self.left[i] + self.right[i]);
                } else {
                    frame[0] = self.left[i];
                    frame[1] = self.right[i];
                }
            }
            done += n;
        }
    }
}

/// The input callback: the first channel into the ring in blocks, each with its device frame.
pub struct Capture {
    clock: Option<Clock>,
    blocks: Producer<InBlock>,
    counters: Arc<Counters>,
    /// The block being filled, kept so that no call builds one on its stack.
    block: Box<InBlock>,
}

impl Capture {
    /// Take in what one call brought: `input` is interleaved with `channels` channels. A sample that is no number, or
    /// infinite, becomes silence and is counted. When the ring is full the block is not written: its frames are
    /// counted, and the next block's device frame shows the gap.
    pub fn hear(&mut self, time: &IoTime, channels: usize, input: &[f32]) {
        let channels = channels.max(1);
        let frames = input.len() / channels;
        let ns = self.clock.map_or(0, |clock| clock.now(time));
        let mut done = 0;
        while done < frames {
            let n = (frames - done).min(BLOCK_FRAMES);
            let block = &mut *self.block;
            block.frame = time.device_frame + done as u64;
            block.ns = ns;
            block.frames = n as u32;
            block.lost = if done == 0 { time.lost_frames } else { 0 };
            block.there = true;
            let mut bad = 0;
            for (i, sample) in block.samples[..n].iter_mut().enumerate() {
                let heard = input[(done + i) * channels];
                bad += u64::from(!heard.is_finite());
                *sample = if heard.is_finite() { heard } else { 0.0 };
            }
            if bad > 0 {
                Counters::add(&self.counters.in_bad_samples, bad);
            }
            if self.blocks.push(*block).is_err() {
                Counters::add(&self.counters.in_dropped_frames, n as u64);
            }
            done += n;
        }
    }

    /// A call of `frames` frames that brought no input: the control side learns how far the time has gone, and lays
    /// nothing down.
    pub fn nothing(&mut self, time: &IoTime, frames: usize) {
        let block = &mut *self.block;
        block.frame = time.device_frame;
        block.ns = 0;
        block.frames = frames as u32;
        block.lost = 0;
        block.there = false;
        // If the ring is full the next block says the same and more.
        let _ = self.blocks.push(*block);
    }
}

impl Process for Capture {
    fn prepare(&mut self, _: &Granted) {}

    fn process(&mut self, io: &mut Io<'_>) {
        self.hear(&io.time, io.channels, io.input);
    }
}

/// One stream that has both: what comes in and what goes out in the same call, on one clock.
pub struct Duplex {
    /// The output's half.
    pub player: Player,
    /// The input's half.
    pub capture: Capture,
}

impl Process for Duplex {
    fn prepare(&mut self, granted: &Granted) {
        self.player.prepare(granted);
    }

    fn process(&mut self, io: &mut Io<'_>) {
        if io.input.is_empty() {
            self.capture.nothing(&io.time, io.frames);
        } else {
            self.capture.hear(&io.time, io.channels, io.input);
        }
        self.player.process(io);
    }
}
