//! The control side: [`Tape`] holds the takes, says what is played, and lays a recording down where it was heard.
//!
//! # Where a take begins
//!
//! A take is the input from one frame on, for as many frames as the loop has.
//!
//! - **One clock** ([`Lineup::OneClock`]): the input and the output are one stream and count the same frames. The
//!   take begins on the frame of the downbeat, plus `late`: how many frames later the sound of the downbeat comes back
//!   in. The app says that number. The frame is known as soon as the count-in begins, and from then on every block
//!   of the input is laid down as the take.
//! - **Two clocks** ([`Lineup::TwoClocks`]): two streams, each counting its own frames. `aethergate::align` finds the
//!   input frame that was captured as the count-in's first frame left the loudspeaker, from the calls of both streams
//!   around that frame and the latencies the devices report. `late` is added to that, for what the devices do not
//!   report. A device knows its latency better after it has run for a while than when it was opened. So the take is
//!   lined up at its END: until then all the input is kept, from the call of [`Tape::record`] on, and when the
//!   take's last frame has been played ([`Tape::due`]) the app reads the streams' facts again and tells them
//!   ([`Tape::facts`]). Then the take is cut out of what was kept.
//!
//! Every block of the input is laid down by its device frame (`aethergate::align::Laid`): frames that never arrived
//! are silence of the same length and are counted, so everything after them is in its place.
//!
//! # Whose memory
//!
//! All the room for takes is made in [`Tape::new`]: one more than there are takes, so that there is room to record
//! into while the player still holds a take that was cleared. A take is shared with the player and never copied, and
//! the tape keeps its handle on every room, so the player never frees one.
//!
//! With two clocks there is one room more, for the input that is kept until a take is cut out: the count-in, the
//! take and [`SPARE_S`] seconds. At 60 beats a minute and 48 kHz that is 22 seconds, 4.2 MB. Input that comes after
//! it is full is not kept.

use std::sync::Arc;

use aethergate::Offline;
use aethergate::align::{Call, Laid, StreamFacts, align};

use crate::beat::{Beat, Sound};
use crate::player::{Ends, LEVELS, Mix, Order, RISE_SECONDS, SLOTS, Told, parts};

/// Gaps that a take has room to list. The count of lost frames is exact up to this many.
const GAPS: usize = 1024;
/// Calls of each stream that are kept for lining up: the last few seconds.
const CALLS: usize = 8192;
/// With two clocks: seconds of input that there is room for besides the count-in and the take. They cover the time
/// from the call of [`Tape::record`] to the count-in, the latency of both devices, and `late`.
pub const SPARE_S: usize = 2;
/// With two clocks: how long after the count-in's first frame calls are still kept for lining up, in nanoseconds.
/// `align` looks a second each way, and the input's calls lie later by the latency.
const CALLS_AFTER_NS: u64 = 2_000_000_000;

/// How the input's frames are told from the output's.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Lineup {
    /// One stream: both count the same frames.
    OneClock,
    /// Two streams, lined up by the times of their calls.
    TwoClocks {
        /// The output's timing facts, from its grant at open. [`Tape::facts`] tells newer ones.
        output: StreamFacts,
        /// The input's.
        input: StreamFacts,
    },
}

/// What the tape does at a frame.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum State {
    /// Nothing.
    Rest,
    /// It counts in.
    CountIn,
    /// It records.
    Records,
    /// It plays.
    Plays,
}

/// The samples of a take that came since they were last asked for.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Fresh<'a> {
    /// The take's slot.
    pub slot: usize,
    /// The take's frame of the first of them.
    pub at: usize,
    /// The samples.
    pub samples: &'a [f32],
    /// Whether the take is complete with these.
    pub complete: bool,
}

struct Recording {
    slot: usize,
    late: i64,
    room: Arc<Laid>,
    /// The output frame of the downbeat, once the player has said when it began.
    downbeat: Option<u64>,
    /// The frames of count-in before it.
    lead: u64,
    /// The input frame that is the take's first.
    first: Option<u64>,
}

/// The tape: three takes over a beat.
pub struct Tape {
    beat: Arc<Beat>,
    ends: Ends,
    lineup: Lineup,
    out_calls: Vec<Call>,
    in_calls: Vec<Call>,
    /// With two clocks: calls that begin after this time are not kept, while a take waits to be lined up.
    calls_until: Option<u64>,
    /// With two clocks: the input since the call of `record`, until the take is cut out of it.
    kept: Option<Laid>,
    /// How far the output has come: the device frame after its last call.
    played_to: u64,
    slots: [Option<Arc<Laid>>; SLOTS],
    /// Slots whose take the player has not been told of yet.
    owed: [bool; SLOTS],
    pool: Vec<Arc<Laid>>,
    mix: Mix,
    /// The frame the player began on and the frames of count-in, while it plays.
    run: Option<(u64, u64)>,
    recording: Option<Recording>,
    /// The take that is reported as it grows, and how many of its frames have been.
    fresh: Option<(usize, usize)>,
    /// How far the input has come: the device frame after its last block.
    reached: u64,
    peak: f32,
    lost: u64,
    problem: Option<String>,
}

fn name(slot: usize) -> char {
    (b'A' + slot as u8) as char
}

impl Tape {
    /// A tape over `beat`, with the control side's ends of [`parts`]. All room for takes is made here.
    pub fn new(beat: Arc<Beat>, ends: Ends, lineup: Lineup) -> Tape {
        let frames = beat.round.frames();
        let (calls, kept) = match lineup {
            Lineup::OneClock => (0, None),
            Lineup::TwoClocks { .. } => {
                let spare = SPARE_S * beat.rate as usize;
                let room = beat.count_in.frames() + frames + spare;
                (CALLS, Some(Laid::new(room, 1, GAPS)))
            }
        };
        Tape {
            beat,
            ends,
            lineup,
            out_calls: Vec::with_capacity(calls),
            in_calls: Vec::with_capacity(calls),
            calls_until: None,
            kept,
            played_to: 0,
            slots: [None, None, None],
            owed: [false; SLOTS],
            pool: (0..=SLOTS)
                .map(|_| Arc::new(Laid::new(frames, 1, GAPS)))
                .collect(),
            mix: Mix::START,
            run: None,
            recording: None,
            fresh: None,
            reached: 0,
            peak: 0.0,
            lost: 0,
            problem: None,
        }
    }

    /// The beat.
    pub fn beat(&self) -> &Beat {
        &self.beat
    }

    /// How many frames a take has: the loop's length.
    pub fn frames(&self) -> usize {
        self.beat.round.frames()
    }

    /// The mix as it was last set.
    pub fn mixed(&self) -> Mix {
        self.mix
    }

    /// A take's samples: as many as were laid down, at most [`Tape::frames`]. The rest of the take is silence.
    pub fn take(&self, slot: usize) -> Option<&[f32]> {
        self.slots.get(slot)?.as_ref().map(|take| take.samples())
    }

    /// A take as the player gets it: shared, not copied.
    pub fn shared(&self, slot: usize) -> Option<Arc<Laid>> {
        self.slots.get(slot)?.clone()
    }

    /// The callbacks' counts.
    pub fn counters(&self) -> &crate::player::Counters {
        &self.ends.counters
    }

    /// The frame the player began on and the frames of count-in before the loop, while it plays.
    pub fn run(&self) -> Option<(u64, u64)> {
        self.run
    }

    /// The slot of the take whose samples [`Tape::fresh`] still has to give: the one being recorded, or the one that
    /// just was.
    pub fn reported(&self) -> Option<usize> {
        self.fresh.map(|(slot, _)| slot)
    }

    /// The slot that is being recorded.
    pub fn recording(&self) -> Option<usize> {
        self.recording.as_ref().map(|recording| recording.slot)
    }

    /// The output frame of the downbeat of the run that goes on: where the loop began.
    pub fn downbeat(&self) -> Option<u64> {
        self.run.map(|(start, lead)| start + lead)
    }

    /// How many frames the output has rendered since the downbeat of the take being recorded. `None` before the
    /// downbeat.
    pub fn played(&self) -> Option<u64> {
        let downbeat = self.recording.as_ref()?.downbeat?;
        self.played_to.checked_sub(downbeat)
    }

    /// With two clocks: whether the last frame of the take being recorded has been played, and the take waits to be
    /// lined up. Read the streams' grants then, as they are now, and tell them with [`Tape::facts`].
    pub fn due(&self) -> bool {
        let waits = self
            .recording
            .as_ref()
            .is_some_and(|recording| recording.first.is_none());
        let over = self
            .played()
            .is_some_and(|played| played >= self.frames() as u64);
        self.kept.is_some() && waits && over
    }

    /// With two clocks: the streams' facts as they are now. A take that is [`Tape::due`] is lined up with them, and
    /// cut out of the input that was kept as soon as its last frame has come in. A take that is stopped early is
    /// lined up with the facts that were told last. With one clock nothing happens.
    pub fn facts(&mut self, output: StreamFacts, input: StreamFacts) {
        if self.kept.is_none() {
            return;
        }
        self.lineup = Lineup::TwoClocks { output, input };
        if self.due() {
            self.line_up();
            self.pump();
        }
    }

    /// Frames of the take being recorded, or of the last one, whose time has passed and that did not arrive. They are
    /// silence. With two clocks this is known when the take is cut out, at its end.
    pub fn lost(&self) -> u64 {
        self.lost
    }

    /// The loudest input sample since this was last asked.
    pub fn peak(&mut self) -> f32 {
        std::mem::take(&mut self.peak)
    }

    /// Why the last recording was not kept, once.
    pub fn problem(&mut self) -> Option<String> {
        self.problem.take()
    }

    /// What it does at an output frame.
    pub fn state(&self, frame: u64) -> State {
        match (self.run, self.recording.is_some()) {
            (None, true) => State::CountIn,
            (None, false) => State::Rest,
            (Some((start, lead)), _) if frame < start + lead => State::CountIn,
            (Some(_), true) => State::Records,
            (Some(_), false) => State::Plays,
        }
    }

    fn send(&mut self, order: Order) -> Result<(), String> {
        self.ends
            .orders
            .push(order)
            .map_err(|_| "too much at once: the player has not caught up".to_string())
    }

    /// Set the mix. While it plays, a change is heard over ten milliseconds.
    pub fn mix(&mut self, mix: Mix) -> Result<(), String> {
        if mix.chosen.is_some_and(|slot| slot >= SLOTS) {
            return Err(format!("there are {SLOTS} takes"));
        }
        for (what, db) in [("take's", mix.take_db), ("beat's", mix.beat_db)] {
            if !(db >= LEVELS.0 && db <= LEVELS.1) {
                return Err(format!(
                    "the {what} level goes from {} to {} dB",
                    LEVELS.0, LEVELS.1
                ));
            }
        }
        if !(mix.pan >= -1.0 && mix.pan <= 1.0) {
            return Err("the pan goes from -1 to 1".to_string());
        }
        self.send(Order::Mix(mix))?;
        self.mix = mix;
        Ok(())
    }

    /// Play the loop from its beginning.
    pub fn play(&mut self) -> Result<(), String> {
        if self.recording.is_some() {
            return Err("it records".to_string());
        }
        self.send(Order::Play)
    }

    /// Count one bar in and record the next four into `slot`.
    ///
    /// `late` is in frames: how much later than the tape works out the take begins (see the module's text). With
    /// `at`, the count-in begins on that output frame.
    pub fn record(&mut self, slot: usize, late: i64, at: Option<u64>) -> Result<(), String> {
        if slot >= SLOTS {
            return Err(format!("there are {SLOTS} takes"));
        }
        if self.recording.is_some() {
            return Err("it records already".to_string());
        }
        if self.slots[slot].is_some() {
            return Err(format!("take {} is there: clear it first", name(slot)));
        }
        let room = self.room();
        if let Err(error) = self.send(Order::Record { at }) {
            self.pool.push(room);
            return Err(error);
        }
        self.recording = Some(Recording {
            slot,
            late,
            room,
            downbeat: None,
            lead: 0,
            first: None,
        });
        (self.run, self.fresh, self.lost) = (None, Some((slot, 0)), 0);
        if let Some(kept) = self.kept.as_mut() {
            kept.clear();
        }
        Ok(())
    }

    /// Stop. A recording keeps what is there from the downbeat on; before the downbeat it leaves nothing. With two
    /// clocks, tell the streams' facts first ([`Tape::facts`]): the take is lined up by them.
    pub fn stop(&mut self) -> Result<(), String> {
        self.send(Order::Stop)?;
        self.pump();
        // With two clocks the take is lined up now, by the facts told last, and what is there of it is cut out.
        if self.kept.is_some() {
            self.line_up();
        }
        if let Some(mut recording) = self.recording.take() {
            self.cut(&mut recording);
            if recording.room.samples().is_empty() {
                self.pool.push(recording.room);
                self.fresh = None;
            } else {
                self.keep(recording);
            }
        }
        self.run = None;
        Ok(())
    }

    /// Take a take away. Its slot is free at once.
    pub fn clear(&mut self, slot: usize) -> Result<(), String> {
        if slot >= SLOTS {
            return Err(format!("there are {SLOTS} takes"));
        }
        if self.recording() == Some(slot) {
            return Err("it records".to_string());
        }
        if let Some(take) = self.slots[slot].take() {
            self.pool.push(take);
            self.owed[slot] = true;
            self.settle();
        }
        Ok(())
    }

    /// Put a take that was made elsewhere into a free slot: a file, or a take the app kept. Frame 0 is the downbeat.
    /// Samples that are no number, or infinite, become silence.
    pub fn put(&mut self, slot: usize, samples: &[f32]) -> Result<(), String> {
        if slot >= SLOTS {
            return Err(format!("there are {SLOTS} takes"));
        }
        if self.slots[slot].is_some() || self.recording() == Some(slot) {
            return Err(format!("take {} is there: clear it first", name(slot)));
        }
        if samples.len() > self.frames() {
            return Err(format!(
                "{} frames are more than the four bars have: {}",
                samples.len(),
                self.frames()
            ));
        }
        let mut room = self.room();
        if let Some(laid) = Arc::get_mut(&mut room) {
            let mut clean = [0.0; 1024];
            for (piece, from) in samples
                .chunks(clean.len())
                .zip((0u64..).step_by(clean.len()))
            {
                for (to, sample) in clean.iter_mut().zip(piece) {
                    *to = if sample.is_finite() { *sample } else { 0.0 };
                }
                laid.lay(from, 0, &clean[..piece.len()]);
            }
        }
        self.slots[slot] = Some(room);
        self.owed[slot] = true;
        self.settle();
        Ok(())
    }

    /// Room that nobody else holds, emptied. The pool has one when the player has let go of a cleared take, which it
    /// does in its next call; if it has not yet, new room is made.
    fn room(&mut self) -> Arc<Laid> {
        let free = self
            .pool
            .iter_mut()
            .position(|room| Arc::get_mut(room).is_some());
        let mut room = match free {
            Some(index) => self.pool.swap_remove(index),
            None => Arc::new(Laid::new(self.frames(), 1, GAPS)),
        };
        if let Some(laid) = Arc::get_mut(&mut room) {
            laid.clear();
        }
        room
    }

    /// Tell the player of every slot it has not been told of.
    fn settle(&mut self) {
        for slot in 0..SLOTS {
            if self.owed[slot] {
                let order = Order::Take {
                    slot,
                    take: self.slots[slot].clone(),
                };
                self.owed[slot] = self.ends.orders.push(order).is_err();
            }
        }
    }

    /// With two clocks: copy the take that was lined up out of the input that was kept, into its room. Every gap
    /// inside it is a gap there too. Never allocates.
    fn cut(&self, recording: &mut Recording) {
        let (Some(kept), Some(first)) = (self.kept.as_ref(), recording.first) else {
            return;
        };
        let Some(room) = Arc::get_mut(&mut recording.room) else {
            return;
        };
        // Nothing yet, but from here: what begins later leaves a gap of silence before it.
        room.lay(first, 0, &[]);
        let Some(from) = kept.first() else {
            return;
        };
        let samples = kept.samples();
        let begin = first.max(from);
        let end = (first + self.frames() as u64).min(from + samples.len() as u64);
        let piece = |a: u64, b: u64| &samples[(a - from) as usize..(b - from) as usize];
        let mut at = begin;
        for (after, frames) in kept.gaps_in(begin, end.max(begin)) {
            let gap = begin + after;
            if gap > at {
                room.lay(at, 0, piece(at, gap));
            }
            at = gap + frames;
        }
        if end > at {
            room.lay(at, 0, piece(at, end));
        }
    }

    /// The recording is a take.
    fn keep(&mut self, recording: Recording) {
        self.lost = self.lost_of(&recording);
        self.slots[recording.slot] = Some(recording.room);
        self.owed[recording.slot] = true;
        self.settle();
    }

    /// Frames of a recording whose time has passed and that did not arrive.
    fn lost_of(&self, recording: &Recording) -> u64 {
        let (Some(first), laid) = (recording.first, &recording.room) else {
            return 0;
        };
        let end = first + self.frames() as u64;
        let passed = self.reached.clamp(first, end) - first;
        let silence: u64 = laid.gaps_in(first, end).map(|(_, n)| n).sum();
        let arrived = (laid.samples().len() as u64).min(passed) - silence.min(passed);
        passed - arrived
    }

    /// Take in what the callbacks handed over, and go on with a recording. Call it often: after every call where
    /// there is one stream, every few milliseconds where there are two. Never blocks.
    pub fn pump(&mut self) {
        self.settle();
        let two = self.kept.is_some();
        if self.recording.is_none() {
            self.calls_until = None;
        }
        while let Some(call) = self.ends.out_calls.pop() {
            self.played_to = self.played_to.max(call.end());
            if self.calls_until.is_none_or(|until| call.ns <= until) {
                remember(&mut self.out_calls, call);
            }
        }
        while let Some(Told::Began { start, lead }) = self.ends.told.pop() {
            self.run = Some((start, lead));
            if let Some(recording) = self.recording.as_mut()
                && lead > 0
                && recording.downbeat.is_none()
            {
                (recording.downbeat, recording.lead) = (Some(start + lead), lead);
                // The take is lined up at its end, by the calls around this frame. Calls that begin long after it
                // would push them out of the room for calls.
                let rendered = self.out_calls.iter().rev().find(|c| c.frame <= start);
                self.calls_until = rendered.map(|call| call.ns + CALLS_AFTER_NS);
            }
        }
        while let Some(block) = self.ends.in_blocks.pop() {
            let frames = block.frames as usize;
            let end = block.frame + frames as u64;
            self.reached = self.reached.max(end);
            if !block.there {
                continue;
            }
            let samples = &block.samples[..frames];
            self.peak = samples.iter().fold(self.peak, |peak, x| peak.max(x.abs()));
            if two {
                let call = Call {
                    frame: block.frame,
                    frames: block.frames,
                    ns: block.ns,
                };
                // A long call comes in several blocks: they are one call.
                if self.calls_until.is_none_or(|until| call.ns <= until)
                    && !self
                        .in_calls
                        .last_mut()
                        .is_some_and(|last| last.extend(&call))
                {
                    remember(&mut self.in_calls, call);
                }
            }
            let Some(recording) = self.recording.as_mut() else {
                continue;
            };
            if let Some(kept) = self.kept.as_mut() {
                // Two clocks: where the take begins is found at its end. Until then everything is kept.
                kept.lay(block.frame, block.lost, samples);
                continue;
            }
            let (Some(first), Some(laid)) = (recording.first, Arc::get_mut(&mut recording.room))
            else {
                continue;
            };
            if end > first {
                // Of the block that the take begins in, only what is in the take.
                let before = first.saturating_sub(block.frame) as usize;
                let lost = if before == 0 { block.lost } else { 0 };
                laid.lay(block.frame + before as u64, lost, &samples[before..]);
            }
        }
        if !two {
            self.line_up();
        }
        let frames = self.frames() as u64;
        let Some(recording) = self.recording.as_ref() else {
            return;
        };
        if !two {
            self.lost = self.lost_of(recording);
        }
        let whole = recording
            .first
            .is_some_and(|first| self.reached >= first + frames);
        if whole && let Some(mut recording) = self.recording.take() {
            self.cut(&mut recording);
            self.keep(recording);
        }
    }

    /// Find the input frame that is the take's first. With one clock: once the player has said when it began. With
    /// two: when the take's end has been played, or it is stopped.
    fn line_up(&mut self) {
        let Some(recording) = self.recording.as_mut() else {
            return;
        };
        let (Some(downbeat), None) = (recording.downbeat, recording.first) else {
            return;
        };
        let heard = match self.lineup {
            Lineup::OneClock => Ok(downbeat),
            Lineup::TwoClocks { output, input } => {
                // Asked for the count-in's first frame: the calls around it were kept for this.
                let start = downbeat - recording.lead;
                align(output, input, &self.out_calls, &self.in_calls, start)
                    .map(|lined_up| lined_up.input_frame + recording.lead)
            }
        };
        match heard {
            Ok(frame) => {
                let first = frame.saturating_add_signed(recording.late);
                recording.first = Some(first);
                if self.kept.is_none()
                    && let Some(laid) = Arc::get_mut(&mut recording.room)
                {
                    // Nothing yet, but from here: a block that begins later leaves a gap of silence before it.
                    laid.lay(first, 0, &[]);
                }
            }
            // Only with two clocks, and the downbeat has been played: calls that are not there now never will be.
            Err(error) => {
                self.problem = Some(format!("the take could not be lined up: {error}"));
                if let Some(recording) = self.recording.take() {
                    self.pool.push(recording.room);
                }
                self.fresh = None;
            }
        }
    }

    /// The samples of the take that is being recorded, or was until now, that came since this was last asked. `None`
    /// when there is no such take, and after the last of a complete take have been given.
    pub fn fresh(&mut self) -> Option<Fresh<'_>> {
        let (slot, given) = self.fresh?;
        let (samples, complete) = match self.recording.as_ref() {
            Some(recording) => (recording.room.samples(), false),
            None => (self.slots[slot].as_ref()?.samples(), true),
        };
        self.fresh = (!complete).then_some((slot, samples.len()));
        Some(Fresh {
            slot,
            at: given,
            samples: &samples[given.min(samples.len())..],
            complete,
        })
    }

    /// The four bars once, as they are heard when nothing moves: the beat and the chosen take with the mix as it is.
    /// The same numbers as the player makes.
    pub fn mixdown(&self) -> Result<Sound, String> {
        const BLOCK: usize = 256;
        let (player, _, mut ends) = parts(self.beat.clone(), None)?;
        let mut orders = vec![Order::Mix(self.mix), Order::Play];
        for (slot, take) in self.slots.iter().enumerate() {
            orders.push(Order::Take {
                slot,
                take: take.clone(),
            });
        }
        for order in orders {
            ends.orders
                .push(order)
                .map_err(|_| "the player's ring is too small".to_string())?;
        }
        let mut offline = Offline::new(self.beat.rate, 2, BLOCK as u32, Box::new(player));
        let mut both = vec![0.0; 2 * self.frames()];
        for block in both.chunks_mut(2 * BLOCK) {
            offline.render(block);
        }
        Ok(Sound {
            left: both.iter().step_by(2).copied().collect(),
            right: both.iter().skip(1).step_by(2).copied().collect(),
        })
    }
}

/// Move a take in time, in its room: `later` frames later, or earlier if that is negative. `room` is as long as the
/// four bars, and the take is its first `len` samples. Returns the take's new length. Never allocates.
///
/// This is for a copy: the samples as they came in stay with whoever keeps them, and are moved from there each time.
///
/// What is pushed past the end of the four bars is dropped, and so is what is pushed before their beginning. It is
/// not carried round to the other end: what was played at the end was played after the rest, not before it.
///
/// A take that plays rises over its first [`RISE_SECONDS`], so that it does not begin with a click. A take moved
/// later begins with silence, and that rise would fall on the silence. So here the sound itself rises where it
/// begins. A take moved earlier is shorter by as much, and the player's rise and fall are at its new ends.
pub fn place(room: &mut [f32], len: usize, later: i64, rate: u32) -> usize {
    let len = len.min(room.len());
    if later <= 0 {
        let cut = usize::try_from(later.unsigned_abs()).map_or(len, |cut| cut.min(len));
        room.copy_within(cut..len, 0);
        return len - cut;
    }
    let by = usize::try_from(later).map_or(room.len(), |by| by.min(room.len()));
    let kept = len.min(room.len() - by);
    room.copy_within(..kept, by);
    room[..by].fill(0.0);
    let rise = (RISE_SECONDS * rate as f32) as usize;
    for (at, sample) in room[by..by + kept].iter_mut().take(rise).enumerate() {
        *sample *= (at as f32 + 0.5) / rise as f32;
    }
    by + kept
}

/// Keep a call, and when the room is full let the oldest quarter go. Never allocates.
fn remember(calls: &mut Vec<Call>, call: Call) {
    if calls.capacity() == 0 {
        return;
    }
    if calls.len() == calls.capacity() {
        calls.drain(..calls.capacity() / 4);
    }
    calls.push(call);
}

#[cfg(test)]
mod tests {
    use super::place;

    #[test]
    fn a_take_is_moved_in_its_room_and_what_is_pushed_out_is_dropped() {
        // At 1000 Hz the rise is three frames: a sixth, a half, five sixths.
        let take = [1.0, 2.0, 3.0, 4.0, 5.0, 6.0];
        let room = |len: usize| {
            let mut room = [9.0; 8];
            room[..len].copy_from_slice(&take[..len]);
            room
        };
        // Not moved: as it is.
        let mut it = room(6);
        assert_eq!(place(&mut it, 6, 0, 1_000), 6);
        assert_eq!(it[..6], take);
        // Later by two: it fits, and its beginning rises.
        let mut it = room(6);
        assert_eq!(place(&mut it, 6, 2, 1_000), 8);
        assert_eq!(it, [0.0, 0.0, 1.0 / 6.0, 1.0, 2.5, 4.0, 5.0, 6.0]);
        // Later by four: its last two are pushed past the end and dropped.
        let mut it = room(6);
        assert_eq!(place(&mut it, 6, 4, 1_000), 8);
        assert_eq!(it, [0.0, 0.0, 0.0, 0.0, 1.0 / 6.0, 1.0, 2.5, 4.0]);
        // Later by more than there is: silence.
        let mut it = room(6);
        assert_eq!(place(&mut it, 6, 100, 1_000), 8);
        assert_eq!(it, [0.0; 8]);
        let mut it = room(6);
        assert_eq!(place(&mut it, 6, i64::MAX, 1_000), 8);
        assert_eq!(it, [0.0; 8]);
        // Earlier by two: its first two are dropped, and it is shorter. Nothing rises: the player does that.
        let mut it = room(6);
        assert_eq!(place(&mut it, 6, -2, 1_000), 4);
        assert_eq!(it[..4], [3.0, 4.0, 5.0, 6.0]);
        // Earlier by more than there is: nothing is left.
        let mut it = room(6);
        assert_eq!(place(&mut it, 6, -7, 1_000), 0);
        assert_eq!(place(&mut it, 6, i64::MIN, 1_000), 0);
        // A length beyond the room is the room.
        let mut it = [1.0; 8];
        assert_eq!(place(&mut it, 100, -3, 1_000), 5);
    }
}
