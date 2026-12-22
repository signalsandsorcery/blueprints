//! The two callbacks: [`Player`] on the output stream, [`Capture`] on the input stream.
//!
//! An input and an output are two streams, each with its own device clock, called on its own thread. Neither
//! callback waits for the other or for the control thread. Each does a fixed amount of arithmetic and hands what it
//! saw to the control thread over a `runecraft-core` ring: no lock, no allocation, no system call except reading the
//! clock.
//!
//! - **The player** plays the click. The first beat sounds a quarter of a second after its first call, so the input
//!   stream (opened first) is already running. It publishes that frame (the *origin*) once, and every call's device
//!   frame and time.
//! - **The capture** copies the input, up to two channels, into fixed-size blocks stamped with the device frame and
//!   the time. When the ring is full the block is not written: its frames are counted as dropped, and the next block's
//!   device frame shows the gap. Nothing is lost without being counted.
//!
//! The time each callback stamps is read from one clock both share ([`TimeSource`]), because the device frames of two
//! streams say nothing about each other.

use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Instant;

use aethergate::{DISCONTINUITY, Granted, Io, Process};
use runecraft_core::handoff::{Consumer, Producer, ring};

use crate::click::{Clicks, Grid, Settings};

/// The most input frames one block carries. A longer call is split into several blocks.
pub const BLOCK_FRAMES: usize = 1024;
/// Channels recorded: the input's first two (a mono input is recorded on both).
pub const TAKE_CHANNELS: usize = 2;
/// Blocks the input ring holds: with calls of 480 frames at 48 kHz, 1.3 s that the control thread may be late.
pub const INPUT_BLOCKS: usize = 128;
/// Output stamps the ring holds.
pub const OUTPUT_STAMPS: usize = 4096;
/// The value of the origin before the player's first call.
pub const NO_ORIGIN: u64 = u64::MAX;

/// What the player tells the control thread about one call: where it was on the output device, and when.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct OutStamp {
    /// The device frame of the call's first frame.
    pub frame: u64,
    /// When the call began, in nanoseconds on the [`TimeSource`].
    pub ns: u64,
    /// Frames in the call.
    pub frames: u32,
}

/// Up to [`BLOCK_FRAMES`] input frames, and where and when they came from.
#[derive(Clone, Copy, Debug)]
pub struct InBlock {
    /// The device frame of the block's first frame.
    pub frame: u64,
    /// When the call that carried it began (or, where the backend says so, when its first frame was captured), in
    /// nanoseconds on the [`TimeSource`].
    pub ns: u64,
    /// Frames in the block.
    pub frames: u32,
    /// Frames the device says it lost just before this block.
    pub lost: u64,
    /// The frames, [`TAKE_CHANNELS`] interleaved.
    pub samples: [f32; BLOCK_FRAMES * TAKE_CHANNELS],
}

impl Default for InBlock {
    fn default() -> InBlock {
        InBlock {
            frame: 0,
            ns: 0,
            frames: 0,
            lost: 0,
            samples: [0.0; BLOCK_FRAMES * TAKE_CHANNELS],
        }
    }
}

/// The clock both callbacks stamp their calls with.
#[derive(Clone, Copy, Debug)]
pub enum TimeSource {
    /// The backend's own time for the call ([`aethergate::IoTime::host_ns`]). Right only where both streams' times
    /// are on one clock, as in the self-test's simulated devices.
    Host,
    /// Nanoseconds since this instant, read at the start of each call. What the app uses with real devices.
    Since(Instant),
}

impl TimeSource {
    #[inline]
    fn now(self, host_ns: u64) -> u64 {
        match self {
            TimeSource::Host => host_ns,
            TimeSource::Since(t0) => t0.elapsed().as_nanos() as u64,
        }
    }
}

/// What the callbacks count, for the control thread and the final report.
#[derive(Debug, Default)]
pub struct Counters {
    /// Output calls.
    pub out_calls: AtomicU64,
    /// Output stamps the ring had no room for.
    pub out_stamps_dropped: AtomicU64,
    /// Input calls.
    pub in_calls: AtomicU64,
    /// Input frames the ring had no room for (an overrun of this app, not of the device).
    pub in_dropped_frames: AtomicU64,
    /// Input frames the device reported lost.
    pub in_lost_frames: AtomicU64,
    /// Input calls after which the device said its clock jumped.
    pub in_discontinuities: AtomicU64,
}

impl Counters {
    fn add(counter: &AtomicU64, n: u64) {
        counter.fetch_add(n, Ordering::Relaxed);
    }

    /// One counter's value now.
    pub fn read(counter: &AtomicU64) -> u64 {
        counter.load(Ordering::Relaxed)
    }
}

/// The control thread's ends: what [`crate::recorder::Recorder::new`] takes.
pub struct Wiring {
    /// The player's stamps.
    pub out_stamps: Consumer<OutStamp>,
    /// The captured blocks.
    pub in_blocks: Consumer<InBlock>,
    /// The output device frame of the first beat, or [`NO_ORIGIN`].
    pub origin: Arc<AtomicU64>,
    /// The callbacks' counts.
    pub counters: Arc<Counters>,
}

/// A player, a capture and the control thread's ends, joined by fresh rings.
pub fn parts(settings: Settings, time: TimeSource) -> (Player, Capture, Wiring) {
    let (stamps, out_stamps) = ring(OUTPUT_STAMPS);
    let (blocks, in_blocks) = ring(INPUT_BLOCKS);
    let origin = Arc::new(AtomicU64::new(NO_ORIGIN));
    let counters = Arc::new(Counters::default());
    let player = Player::new(
        settings,
        time,
        Some(stamps),
        origin.clone(),
        counters.clone(),
    );
    let capture = Capture {
        time,
        blocks,
        counters: counters.clone(),
        block: Box::default(),
    };
    let wiring = Wiring {
        out_stamps,
        in_blocks,
        origin,
        counters,
    };
    (player, capture, wiring)
}

/// The output callback: the click on every beat of the count-in and the take, then silence.
pub struct Player {
    settings: Settings,
    time: TimeSource,
    stamps: Option<Producer<OutStamp>>,
    origin: Arc<AtomicU64>,
    counters: Arc<Counters>,
    /// Built in `prepare`, when the rate is known.
    sound: Option<(Grid, Clicks)>,
    /// Frames from the first call to the first beat.
    lead: u64,
    /// The first beat whose click may still sound.
    next: usize,
    first: u64,
}

impl Player {
    /// A player of `settings`. With no stamp ring (a render), it only plays.
    pub fn new(
        settings: Settings,
        time: TimeSource,
        stamps: Option<Producer<OutStamp>>,
        origin: Arc<AtomicU64>,
        counters: Arc<Counters>,
    ) -> Player {
        Player {
            settings,
            time,
            stamps,
            origin,
            counters,
            sound: None,
            lead: 0,
            next: 0,
            first: NO_ORIGIN,
        }
    }
}

impl Process for Player {
    fn prepare(&mut self, granted: &Granted) {
        // Settings are checked before a stream is opened, so `Grid::new` refuses nothing here; if it did, the player
        // would play silence and the recorder would find no origin.
        self.sound = Grid::new(&self.settings, granted.rate)
            .ok()
            .map(|grid| (grid, Clicks::new(granted.rate)));
        self.lead = u64::from(granted.rate) / 4;
        self.next = 0;
        self.first = NO_ORIGIN;
    }

    fn process(&mut self, io: &mut Io<'_>) {
        io.output.fill(0.0);
        let at = io.time.device_frame;
        Counters::add(&self.counters.out_calls, 1);
        if self.first == NO_ORIGIN {
            self.first = at + self.lead;
            // Published before the first stamp, so a control thread that has a stamp also has the origin.
            self.origin.store(self.first, Ordering::Release);
        }
        if let Some(stamps) = self.stamps.as_mut() {
            let stamp = OutStamp {
                frame: at,
                ns: self.time.now(io.time.host_ns),
                frames: io.frames as u32,
            };
            if stamps.push(stamp).is_err() {
                Counters::add(&self.counters.out_stamps_dropped, 1);
            }
        }
        let Some((grid, clicks)) = self.sound.as_ref() else {
            return;
        };
        let (end, channels) = (at + io.frames as u64, io.channels.max(1));
        // Beats whose click ended before this call are done for good.
        while self.next < grid.beats()
            && self.first + grid.frame(self.next) + clicks.of(grid.accented(self.next)).len() as u64
                <= at
        {
            self.next += 1;
        }
        let mut k = self.next;
        while k < grid.beats() {
            let start = self.first + grid.frame(k);
            if start >= end {
                break;
            }
            let click = clicks.of(grid.accented(k));
            let (from, to) = (start.max(at), (start + click.len() as u64).min(end));
            for frame in from..to {
                let sample = click[(frame - start) as usize];
                let base = (frame - at) as usize * channels;
                for out in &mut io.output[base..base + channels] {
                    *out += sample;
                }
            }
            k += 1;
        }
    }
}

/// The input callback: every frame into the ring, stamped, or counted as dropped.
pub struct Capture {
    time: TimeSource,
    blocks: Producer<InBlock>,
    counters: Arc<Counters>,
    /// The block being filled, kept so that no call builds one on its stack.
    block: Box<InBlock>,
}

impl Process for Capture {
    fn prepare(&mut self, _: &Granted) {}

    fn process(&mut self, io: &mut Io<'_>) {
        Counters::add(&self.counters.in_calls, 1);
        if io.time.lost_frames > 0 {
            Counters::add(&self.counters.in_lost_frames, io.time.lost_frames);
        }
        if io.time.flags & DISCONTINUITY != 0 {
            Counters::add(&self.counters.in_discontinuities, 1);
        }
        let ns = self.time.now(io.time.host_ns);
        let channels = io.channels.max(1);
        let mut done = 0;
        while done < io.frames {
            let n = (io.frames - done).min(BLOCK_FRAMES);
            let block = &mut *self.block;
            block.frame = io.time.device_frame + done as u64;
            block.ns = ns;
            block.frames = n as u32;
            block.lost = if done == 0 { io.time.lost_frames } else { 0 };
            for i in 0..n {
                let base = (done + i) * channels;
                for c in 0..TAKE_CHANNELS {
                    // A backend that hands fewer samples than it says is read as silence, never past the slice.
                    block.samples[i * TAKE_CHANNELS + c] = io
                        .input
                        .get(base + c.min(channels - 1))
                        .copied()
                        .unwrap_or(0.0);
                }
            }
            if self.blocks.push(*block).is_err() {
                Counters::add(&self.counters.in_dropped_frames, n as u64);
            }
            done += n;
        }
    }
}
