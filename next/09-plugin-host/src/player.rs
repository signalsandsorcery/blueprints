//! The audio callback. It hands each block of notes (and, for an effect, a plucked sound) to the plug-in's program and
//! plays what came back. It never waits for that program: a plug-in that is late, hung or gone is silence, and the
//! callback goes on.
//!
//! The control thread sends it two things, each over a `runecraft-core` ring: notes ([`Cue`]) and the chain to play (a
//! new one after a crash). The chain it no longer needs goes back over a third ring, because freeing memory is not a
//! callback's work.

use std::sync::Arc;
use std::sync::atomic::{AtomicU32, AtomicU64, Ordering};

use aethergate::{Granted, Io, Process};
use runecraft_core::handoff::{Consumer, Producer, ring};
use summoner_rt::rt::{AudioCounters, ChainLink, ChainState, MidiEvent, Tempo, Visit, ring_group};

use crate::phrase::Cue;

/// Notes that may wait at once.
const MOST_CUES: usize = 1024;
/// Messages one block may carry; the rest follows in the next block.
const MOST_EVENTS: usize = 256;
/// Strings of the plucked sound.
const STRINGS: usize = 8;

/// The plug-in's chain as the callback plays it.
pub struct Chain {
    link: Arc<ChainLink>,
    state: ChainState,
}

impl Chain {
    /// A chain for calls of at most `most_frames` frames, at `rate`. Control side: it allocates.
    pub fn new(link: Arc<ChainLink>, most_frames: u32, rate: u32) -> Box<Chain> {
        let state = ChainState::new(
            link.region.instance_id(),
            link.depth,
            link.param_ids.len(),
            most_frames as usize,
            // A short fade wherever the sound has to stop or start again: 3 ms.
            (0.003 * f64::from(rate)).round() as u32,
        );
        Box::new(Chain { link, state })
    }
}

/// What the callback tells the rest of the program.
#[derive(Default)]
pub struct Meter {
    /// The largest sample since the last look, as bits.
    peak: AtomicU32,
    /// Calls so far.
    pub calls: AtomicU64,
    /// Notes with no room left.
    pub notes_lost: AtomicU64,
    /// Summoner's own counts: `late` is the one to show.
    pub exchange: AudioCounters,
}

impl Meter {
    /// The largest sample since the last call of this.
    pub fn take_peak(&self) -> f32 {
        f32::from_bits(self.peak.swap(0, Ordering::Relaxed))
    }

    fn heard(&self, peak: f32) {
        // Positive floats order as their bits do.
        self.peak.fetch_max(peak.to_bits(), Ordering::Relaxed);
    }
}

/// The control thread's ends.
pub struct Wires {
    /// Notes to play.
    pub cues: Producer<Cue>,
    /// The chain to play from now on.
    pub chains: Producer<Box<Chain>>,
    /// Chains the callback has finished with.
    pub finished: Consumer<Box<Chain>>,
    /// What the callback counts.
    pub meter: Arc<Meter>,
}

/// One string of the plucked sound: a resonance that dies away.
#[derive(Clone, Copy, Default)]
struct Pluck {
    turn: f32,
    decay: f32,
    y1: f32,
    y2: f32,
}

impl Pluck {
    fn of(key: u8, rate: u32) -> Pluck {
        let hz = 440.0 * 2f64.powf((f64::from(key) - 69.0) / 12.0);
        let w = std::f64::consts::TAU * hz / f64::from(rate);
        // Down by 60 dB in 0.8 s.
        let r = 0.001f64.powf(1.0 / (0.8 * f64::from(rate)));
        Pluck {
            turn: (2.0 * r * w.cos()) as f32,
            decay: (r * r) as f32,
            y1: 0.0,
            // The first output is then 0.2 sin w: a sine that begins at zero, so no click.
            y2: (-0.2 * w.sin() / (r * r)) as f32,
        }
    }

    fn next(&mut self) -> f32 {
        let y = self.turn * self.y1 - self.decay * self.y2;
        self.y2 = self.y1;
        self.y1 = y;
        y
    }
}

/// The plucked sound an effect works on: a new string for every note, the oldest one replaced.
#[derive(Clone, Default)]
pub struct Plucks {
    strings: [Pluck; STRINGS],
    next: usize,
}

impl Plucks {
    /// The next `out.len()` frames, with these messages (frame in the block, bytes) in time order.
    pub fn play(
        &mut self,
        out: &mut [f32],
        rate: u32,
        events: impl Iterator<Item = (usize, [u8; 3])>,
    ) {
        let mut events = events.peekable();
        for (i, sample) in out.iter_mut().enumerate() {
            while let Some((_, bytes)) = events.next_if(|(at, _)| *at <= i) {
                if bytes[0] & 0xF0 == 0x90 && bytes[2] > 0 {
                    self.strings[self.next] = Pluck::of(bytes[1], rate);
                    self.next = (self.next + 1) % STRINGS;
                }
            }
            *sample = self.strings.iter_mut().map(Pluck::next).sum();
        }
    }
}

/// The callback (see the module).
pub struct Player {
    cues: Consumer<Cue>,
    chains: Consumer<Box<Chain>>,
    finished: Producer<Box<Chain>>,
    meter: Arc<Meter>,
    chain: Option<Box<Chain>>,
    /// Whether the plug-in is an effect: then it gets the plucked sound.
    effect: bool,
    /// Messages still to come, by frame.
    waiting: Vec<MidiEvent>,
    /// This block's.
    now: Vec<MidiEvent>,
    plucks: Plucks,
    left: Vec<f32>,
    right: Vec<f32>,
    rate: u32,
    frame: u64,
}

/// A player and the control thread's ends.
pub fn player(effect: bool) -> (Player, Wires) {
    let (cues_in, cues) = ring(MOST_CUES);
    let (chains_in, chains) = ring(4);
    let (finished, finished_out) = ring(4);
    let meter = Arc::new(Meter::default());
    let player = Player {
        cues,
        chains,
        finished,
        meter: meter.clone(),
        chain: None,
        effect,
        waiting: Vec::with_capacity(MOST_CUES),
        now: Vec::with_capacity(MOST_EVENTS),
        plucks: Plucks::default(),
        left: Vec::new(),
        right: Vec::new(),
        rate: 48_000,
        frame: 0,
    };
    let wires = Wires {
        cues: cues_in,
        chains: chains_in,
        finished: finished_out,
        meter,
    };
    (player, wires)
}

impl Player {
    /// New notes, sorted into the waiting ones. A list that arrived together starts together, at this block.
    fn take_cues(&mut self) {
        while let Some(cue) = self.cues.pop() {
            if self.waiting.len() == self.waiting.capacity() {
                self.meter.notes_lost.fetch_add(1, Ordering::Relaxed);
                continue;
            }
            let at = self.frame + u64::from(cue.wait);
            let place = self.waiting.partition_point(|e| e.frame <= at);
            self.waiting.insert(place, MidiEvent::new(at, cue.bytes));
        }
    }

    /// A new chain, if there is one and room to give the old one back.
    fn take_chain(&mut self) {
        while self.finished.has_room()
            && let Some(mut new) = self.chains.pop()
        {
            // The same region under a new link (its delay changed): what sounds goes on, only the link is exchanged.
            let old = match self.chain.as_mut() {
                Some(now) if now.link.region.instance_id() == new.link.region.instance_id() => {
                    std::mem::swap(&mut now.link, &mut new.link);
                    Some(new)
                }
                _ => self.chain.replace(new),
            };
            if let Some(old) = old {
                // There is room: asked above, and only this side pushes.
                let _ = self.finished.push(old);
            }
        }
    }
}

impl Process for Player {
    fn prepare(&mut self, granted: &Granted) {
        self.rate = granted.rate;
        self.left = vec![0.0; granted.max_frames_per_call as usize];
        self.right = self.left.clone();
    }

    fn process(&mut self, io: &mut Io<'_>) {
        self.meter.calls.fetch_add(1, Ordering::Relaxed);
        self.take_cues();
        self.take_chain();
        let n = io.frames.min(self.left.len());
        let end = self.frame + n as u64;
        let due = self
            .waiting
            .partition_point(|e| e.frame < end)
            .min(MOST_EVENTS);
        self.now.clear();
        for event in self.waiting.drain(..due) {
            // One that had no room in an earlier block sounds at this one's start.
            self.now
                .push(MidiEvent::new(event.frame.max(self.frame), event.bytes));
        }
        let (left, right) = (&mut self.left[..n], &mut self.right[..n]);
        left.fill(0.0);
        if self.effect {
            let from = self.frame;
            let events = self
                .now
                .iter()
                .map(|e| ((e.frame - from) as usize, e.bytes));
            self.plucks.play(left, self.rate, events);
        }
        right.copy_from_slice(left);
        if let Some(chain) = self.chain.as_mut() {
            if chain.state.clock_tag() == ChainState::FRESH_TAG {
                chain.state.set_clock_tag(1);
            }
            let visit = Visit {
                block: end,
                offset: 0,
                len: n,
                total: n,
                pos: self.frame,
                block_pos: self.frame,
                loop_frames: 0,
                loop_start: 0,
                sample_rate: f64::from(self.rate),
                tempo: Tempo::default(),
                playing: true,
                release: false,
            };
            let counters = &self.meter.exchange;
            if chain.state.visit(
                &chain.link,
                &visit,
                [&mut *left, &mut *right],
                &self.now,
                &[],
                counters,
            ) {
                ring_group(
                    &chain.link.page,
                    usize::from(chain.link.group),
                    end,
                    counters,
                );
            }
        } else {
            left.fill(0.0);
            right.fill(0.0);
        }
        io.output.fill(0.0);
        let channels = io.channels.max(1);
        let mut peak = 0.0f32;
        for (i, out) in io.output.chunks_exact_mut(channels).take(n).enumerate() {
            let pair = [left[i], right[i]];
            peak = peak.max(pair[0].abs()).max(pair[1].abs());
            if channels == 1 {
                out[0] = 0.5 * (pair[0] + pair[1]);
            } else {
                out[..2].copy_from_slice(&pair);
            }
        }
        self.meter.heard(peak);
        self.frame = end;
    }
}
