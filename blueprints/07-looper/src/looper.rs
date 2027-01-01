//! The loop itself: what is played goes onto a tape, and the tape comes round again on its bar. This is the app's own part.
//!
//! ```text
//!              bar r                           bar r+1                          bar r+2
//!  tape    10 ms│ what was played ............. │+4
//!               ▼                               ▼                                ▼
//!  round 1 ─────│ it is written, and heard as it is played            old: ───────╲
//!  round 2                                 new: ╱──────────────────────────────── ╱─────
//!                                          the 10 ms from before the bar
//! ```
//!
//! **A round is read by its position from its own bar.** The clock gives the frame of every bar anew, so a layer is never
//! more than one frame away from the true tempo, after one round or after a million.
//!
//! **One frame too many or too few.** At 97 beats a minute one bar has 118 762 frames and another 118 763. So a layer is
//! sometimes played in a round that is one frame longer or shorter than the one it was recorded in. The join takes care of
//! it. A tape also has the 10 ms before its first frame and a few frames behind its last. In the last 10 ms of a round the
//! old round fades out and the 10 ms from before the bar fade in. The two gains always add up to 1. When the bar begins, the
//! old round is silent, so the frame that is missing or too many is one that nobody hears.
//!
//! **The join lies before the bar, not behind it.** So a drum on the first beat keeps the whole of its attack.
//!
//! **A file** is made by a second engine, which gets copies of the tapes ([`Tape::copy`], [`Looper::lay`]). So the sound goes
//! on meanwhile, and the audio side has no work with it.
//!
//! **The first round.** A layer begins to sound while the last 10 ms of it are still being recorded. Nothing behind them is
//! there yet, and nothing of it is needed: there is no old round to fade out, because it was heard as it was played. What
//! fades in are the 10 ms from before the first bar, and they were on the tape before the first round began.
//!
//! Nothing here allocates, frees, locks or waits. Tapes are made by the control side and go back to it.

use std::sync::Arc;
use std::sync::atomic::{AtomicU32, AtomicU64, Ordering};

use cantrips::join::Join;
use cantrips_synth::Glide;
use runecraft_core::handoff::Producer;

use crate::clock::{Clock, JOIN_MS, STEPS, join};

/// How many layers there can be.
pub const LAYERS: usize = 4;
/// How many bars a layer can last.
pub const LENGTHS: [u32; 3] = [1, 2, 4];
/// Columns of the picture of a layer.
pub const COLUMNS: usize = 96;
/// The bars are counted from here when Play is pressed: a whole number of the longest layers, so that every layer has a bar
/// before it in which its round can have begun.
pub const FIRST: u64 = 4;
/// Frames that a tape keeps behind its last one. One is needed.
const PAST: usize = 4;
/// Layers that can fade out at once after they have gone from their place.
const LEAVING: usize = 2 * LAYERS;

/// The memory for one layer.
///
/// The audio side writes it, and the control side keeps a handle, so that it can read a layer for a file at any time. So
/// each sample is an atomic number: neither side waits for the other. The machine moves it as it moves any number.
#[derive(Debug)]
pub struct Tape {
    /// Another one for each tape, from 1 up.
    id: u64,
    sides: [Vec<AtomicU32>; 2],
    /// Frames before position 0.
    lead: usize,
    bars: u32,
    /// Its rounds begin on the bars `begins`, `begins + bars` and so on.
    begins: AtomicU64,
}

impl Tape {
    /// An empty tape for a number of bars. Two rounds differ by one frame at most.
    pub fn new(clock: &Clock, bars: u32, id: u64) -> Tape {
        let lead = join(clock.rate());
        let frames = lead + clock.bar(u64::from(bars)) as usize + 1 + PAST;
        let empty = || (0..frames).map(|_| AtomicU32::new(0)).collect();
        Tape {
            id,
            sides: [empty(), empty()],
            lead,
            bars,
            begins: AtomicU64::new(0),
        }
    }

    /// The number it was made with.
    pub fn id(&self) -> u64 {
        self.id
    }

    /// How many bars a round of it lasts.
    pub fn bars(&self) -> u32 {
        self.bars
    }

    /// The first bar on which a round of it begins, from 0 and less than [`Tape::bars`].
    pub fn begins(&self) -> u64 {
        self.begins.load(Ordering::Relaxed) % u64::from(self.bars)
    }

    /// All its frames, with those before position 0 and behind its last one.
    pub fn frames(&self) -> usize {
        self.sides[0].len()
    }

    /// Copy one side from frame `from` on into `out`, as far as there is any. Returns how many frames that were.
    pub fn copy(&self, side: usize, from: usize, out: &mut [f32]) -> usize {
        let cells = self.sides.get(side).and_then(|side| side.get(from..));
        let cells = cells.unwrap_or_default();
        for (out, cell) in out.iter_mut().zip(cells) {
            *out = f32::from_bits(cell.load(Ordering::Relaxed));
        }
        cells.len().min(out.len())
    }

    /// Write on one side from frame `from` on. What finds no room is left out.
    fn put(&self, side: usize, from: usize, samples: &[f32]) {
        for (cell, sample) in self.sides[side].iter().skip(from).zip(samples) {
            cell.store(sample.to_bits(), Ordering::Relaxed);
        }
    }

    /// The same frames as [`Tape::copy`] gave, on a new tape. An error if they are not as many as it has.
    pub fn fill(&self, begins: u64, sides: [&[f32]; 2]) -> Result<(), String> {
        if sides.iter().any(|side| side.len() != self.frames()) {
            return Err(format!(
                "a layer of this length has {} frames",
                self.frames()
            ));
        }
        self.begins.store(begins, Ordering::Relaxed);
        for (n, side) in sides.into_iter().enumerate() {
            self.put(n, 0, side);
        }
        Ok(())
    }

    /// Frames from position 0 on.
    fn room(&self) -> i64 {
        (self.frames() - self.lead) as i64
    }

    #[inline]
    fn read(&self, position: i64) -> [f32; 2] {
        let at = usize::try_from(position + self.lead as i64).unwrap_or(usize::MAX);
        [0, 1].map(|side| {
            let cell = self.sides[side].get(at);
            cell.map_or(0.0, |cell| f32::from_bits(cell.load(Ordering::Relaxed)))
        })
    }
}

/// What happened.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum What {
    /// The loop runs. Its first bar begins on this frame.
    Begins,
    /// A sixteenth begins, counted from 0, and lasts this many frames. Every sixteenth of them is a bar.
    Step(u64, u64),
    /// Recording will begin on the next bar that is free for it.
    Waits,
    /// Nothing waits any more, and nothing was recorded.
    Left,
    /// A layer is recorded from this frame on, for this many frames.
    Records(usize, u64),
    /// A layer goes round: a new round begins, and lasts this many frames.
    Round(usize, u64),
    /// What was being recorded was thrown away.
    Thrown(usize),
    /// The last layer was taken off.
    Undone(usize),
    /// It is back.
    Redone(usize),
    /// Every layer is gone.
    Cleared,
    /// What you pressed changes nothing now.
    Nothing,
    /// Everything is silent.
    Rest,
}

/// Something happened on this output frame.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Report {
    /// The output frame, counted from the first one that was rendered.
    pub frame: u64,
    /// What happened.
    pub what: What,
}

/// What the control side can see of the layers: for each column of a picture the largest sample, which the audio side draws
/// while it records, and which tape a layer is on.
#[derive(Debug)]
pub struct Pictures {
    columns: [[AtomicU32; COLUMNS]; LAYERS],
    /// The number of its tape, or 0. It stays when the layer goes: [`Pictures::tape`] is for a layer that is there.
    tapes: [AtomicU64; LAYERS],
}

impl Default for Pictures {
    fn default() -> Pictures {
        Pictures {
            columns: [const { [const { AtomicU32::new(0) }; COLUMNS] }; LAYERS],
            tapes: [const { AtomicU64::new(0) }; LAYERS],
        }
    }
}

impl Pictures {
    /// The largest sample in a column of a layer.
    pub fn column(&self, layer: usize, column: usize) -> f32 {
        let cell = self.columns.get(layer).and_then(|layer| layer.get(column));
        cell.map_or(0.0, |cell| f32::from_bits(cell.load(Ordering::Relaxed)))
    }

    /// The number of the tape that a layer is on.
    pub fn tape(&self, layer: usize) -> u64 {
        let tape = self.tapes.get(layer);
        tape.map_or(0, |tape| tape.load(Ordering::Relaxed))
    }

    fn put(&self, layer: usize, column: usize, value: f32) {
        self.columns[layer][column].store(value.to_bits(), Ordering::Relaxed);
    }
}

struct Layer {
    tape: Arc<Tape>,
    /// Its rounds begin on the bars `begins`, `begins + bars` and so on.
    begins: u64,
    /// The output frame on which its recording began, and the one on which it ended or will end.
    start: i64,
    ends: i64,
    /// Frames from position 0 on that are on the tape.
    written: i64,
    /// It is heard in full from this output frame on, and fades in before it.
    full: i64,
    /// It has not been taken off.
    on: bool,
    mute: bool,
    level: f32,
    gain: Glide,
}

impl Layer {
    fn target(&self) -> f32 {
        if self.on && !self.mute {
            self.level
        } else {
            0.0
        }
    }

    /// The bar on which the round begins that bar `bar` is in.
    fn round(&self, bar: u64) -> u64 {
        let bars = u64::from(self.tape.bars);
        bar - (bar + bars - self.begins) % bars
    }

    fn silent(&self) -> bool {
        self.gain.value() == 0.0 && !self.gain.is_moving()
    }
}

/// The audio side of the loop.
pub struct Looper {
    clock: Option<Arc<Clock>>,
    /// A new tempo waits for the next bar.
    next_clock: Option<Arc<Clock>>,
    running: bool,
    /// Play was pressed.
    again: bool,
    stopping: bool,
    /// Bar 0 is on this output frame. It can lie before the first one.
    origin: i64,
    /// The sixteenth that plays, counted like the bars.
    step: u64,
    layers: [Option<Layer>; LAYERS],
    /// How many of them are not taken off.
    count: usize,
    leaving: [Option<Layer>; LEAVING],
    /// An empty tape, and the first bar on which it can begin.
    waiting: Option<(Arc<Tape>, u64)>,
    /// The last frames of what was played, for the 10 ms before a bar.
    before: [Vec<f32>; 2],
    /// How the end of a round goes over into the beginning of the next one.
    join: Join,
    /// The fall when Stop is pressed.
    out: Glide,
    fall: Vec<f32>,
    gone: Producer<Arc<Tape>>,
    reports: Producer<Report>,
    lost: u64,
    pictures: Arc<Pictures>,
}

impl Looper {
    /// A loop with nothing in it. `block` is the most frames that [`Looper::process`] gets at once. Tapes that are not
    /// needed any more go into `gone`, which must have room for all there are.
    pub fn new(
        rate: u32,
        block: usize,
        gone: Producer<Arc<Tape>>,
        reports: Producer<Report>,
        pictures: Arc<Pictures>,
    ) -> Looper {
        let frames = join(rate);
        Looper {
            clock: None,
            next_clock: None,
            running: false,
            again: false,
            stopping: false,
            origin: 0,
            step: 0,
            layers: [const { None }; LAYERS],
            count: 0,
            leaving: [const { None }; LEAVING],
            waiting: None,
            before: [vec![0.0; frames], vec![0.0; frames]],
            join: Join::over(frames),
            out: Glide::new(rate, JOIN_MS as f32 / 1_000.0, 1.0),
            fall: vec![0.0; block],
            gone,
            reports,
            lost: 0,
            pictures,
        }
    }

    /// The output frame on which a bar begins, while the loop runs.
    pub fn frame(&self, bar: u64) -> i64 {
        self.sixteenth(bar * STEPS)
    }

    fn sixteenth(&self, step: u64) -> i64 {
        self.origin + self.clock.as_ref().map_or(0, |clock| clock.sixteenth(step)) as i64
    }

    /// The clock and the output frame of its bar 0, while the loop runs.
    pub fn running(&self) -> Option<(&Clock, i64)> {
        let clock = self.clock.as_deref()?;
        (self.running && !self.stopping).then_some((clock, self.origin))
    }

    /// Reports that found no room. It should stay 0.
    pub fn lost(&self) -> u64 {
        self.lost
    }

    fn tell(&mut self, frame: i64, what: What) {
        let frame = frame as u64;
        self.lost += u64::from(self.reports.push(Report { frame, what }).is_err());
    }

    fn give_back(&mut self, tape: Arc<Tape>) {
        if let Err(tape) = self.gone.push(tape) {
            // There is room for every tape that was made. The control side has a handle until it gets this one, so nothing
            // is freed here even if there were none.
            drop(tape);
        }
    }

    /// A layer goes from its place, and is heard until it has faded out.
    fn leave(&mut self, layer: Layer) {
        let free = self.leaving.iter_mut().find(|slot| slot.is_none());
        match free {
            Some(slot) if self.running && !layer.silent() => {
                *slot = Some(Layer { on: false, ..layer })
            }
            _ => self.give_back(layer.tape),
        }
    }

    /// Use this clock. With layers there it is refused: they were played in the old tempo. The caller keeps a handle to the
    /// old clock, so that it is not freed here.
    pub fn use_clock(&mut self, here: i64, clock: Arc<Clock>) {
        if self.count > 0 || self.waiting.is_some() {
            self.tell(here, What::Nothing);
            return;
        }
        // What was taken off cannot come back in another tempo.
        for n in 0..LAYERS {
            if let Some(layer) = self.layers[n].take() {
                self.leave(layer);
            }
        }
        if self.running {
            self.next_clock = Some(clock);
        } else {
            self.clock = Some(clock);
        }
    }

    /// Run. The first bar begins a join later, so that what comes in then has time for it.
    pub fn play(&mut self) {
        self.again = true;
    }

    /// Fall silent. The layers stay, what waits or is being recorded does not.
    pub fn stop(&mut self, here: i64) {
        self.again = false;
        if self.running && !self.stopping {
            self.stopping = true;
            self.drop_pass(here);
        }
    }

    /// Record on the next free bar. If nothing runs yet, it begins to run, and there is a bar to count in.
    pub fn record(&mut self, here: i64, tape: Arc<Tape>) {
        if self.waiting.is_some() || self.count == LAYERS || self.clock.is_none() {
            self.give_back(tape);
            self.tell(here, What::Nothing);
            return;
        }
        let fresh = !self.running || self.stopping;
        self.again |= fresh;
        self.waiting = Some((tape, if fresh { FIRST + 1 } else { 0 }));
        self.tell(here, What::Waits);
    }

    /// Put a layer in that was recorded before, after the last one that is there. It is heard when Play is pressed. While
    /// the loop runs, or with every place taken, it is refused.
    pub fn lay(&mut self, here: i64, tape: Arc<Tape>) {
        if self.running || self.waiting.is_some() || self.count == LAYERS {
            self.give_back(tape);
            self.tell(here, What::Nothing);
            return;
        }
        let n = self.count;
        if let Some(old) = self.layers[n].take() {
            self.leave(old);
        }
        self.pictures.tapes[n].store(tape.id, Ordering::Relaxed);
        self.layers[n] = Some(Layer {
            begins: tape.begins(),
            start: here,
            ends: here,
            written: tape.room(),
            tape,
            full: here,
            on: true,
            mute: false,
            level: 1.0,
            gain: self.out.clone(),
        });
        self.count += 1;
    }

    /// What waits is let go, and what is being recorded is thrown away. False if there was neither.
    fn drop_pass(&mut self, here: i64) -> bool {
        if let Some((tape, _)) = self.waiting.take() {
            self.give_back(tape);
            self.tell(here, What::Left);
            return true;
        }
        let last = self.count.wrapping_sub(1);
        let Some(place) = self.layers.get_mut(last) else {
            return false;
        };
        if let Some(layer) = place.take_if(|layer| here < layer.ends) {
            self.count = last;
            // If its first round has begun to fade in, it fades out again.
            self.leave(layer);
            self.tell(here, What::Thrown(last));
            return true;
        }
        false
    }

    /// Take the last thing back: what waits, or what is being recorded, or else the last layer.
    pub fn undo(&mut self, here: i64) {
        if self.drop_pass(here) {
            return;
        }
        let Some(layer) = self.count.checked_sub(1) else {
            self.tell(here, What::Nothing);
            return;
        };
        self.count = layer;
        if let Some(layer) = &mut self.layers[layer] {
            layer.on = false;
        }
        self.tell(here, What::Undone(layer));
    }

    /// Bring back the layer that was taken off last. It is where it would be if it had never gone.
    pub fn redo(&mut self, here: i64) {
        let count = self.count;
        match self.layers.get_mut(count) {
            Some(Some(layer)) if self.waiting.is_none() => {
                layer.on = true;
                self.count += 1;
                self.tell(here, What::Redone(count));
            }
            _ => self.tell(here, What::Nothing),
        }
    }

    /// Every layer goes, for good.
    pub fn clear(&mut self, here: i64) {
        self.drop_pass(here);
        for n in 0..LAYERS {
            if let Some(layer) = self.layers[n].take() {
                self.leave(layer);
            }
        }
        self.count = 0;
        self.tell(here, What::Cleared);
    }

    /// How loud a layer is: 1 is as it was played.
    pub fn level(&mut self, layer: usize, level: f32) {
        if let Some(Some(layer)) = self.layers.get_mut(layer) {
            layer.level = if level.is_finite() {
                level.clamp(0.0, 2.0)
            } else {
                1.0
            };
        }
    }

    /// Whether a layer is silent for now.
    pub fn mute(&mut self, layer: usize, mute: bool) {
        if let Some(Some(layer)) = self.layers.get_mut(layer) {
            layer.mute = mute;
        }
    }

    /// Record from `live`, which was played from the output frame `here` on, and add what comes round to `out`.
    pub fn process(&mut self, here: i64, live: [&[f32]; 2], out: [&mut [f32]; 2]) {
        let frames = live[0].len();
        let [left, right] = out;
        let mut done = 0;
        while done < frames {
            let now = here + done as i64;
            self.happen(now, live, done);
            let mut until = here + frames as i64;
            if self.running {
                until = until.min(self.sixteenth(self.step + 1));
            }
            let count = (until - now) as usize;
            let part = done..done + count;
            self.write(now, live.map(|side| &side[part.clone()]));
            self.mix(now, [&mut left[part.clone()], &mut right[part]]);
            done += count;
            if self.stopping && self.out.value() == 0.0 {
                let silent = self.fall[..count].iter().position(|gain| *gain == 0.0);
                self.halt(now + silent.unwrap_or(count) as i64);
            }
        }
        self.remember(live);
    }

    /// Everything that happens on the frame `here`, which is `done` frames into the block.
    fn happen(&mut self, here: i64, live: [&[f32]; 2], done: usize) {
        if self.again && !self.running && self.clock.is_some() {
            self.again = false;
            self.running = true;
            self.step = FIRST * STEPS - 1;
            let start = here + self.join.frames() as i64;
            self.origin += start - self.frame(FIRST);
            for layer in self.layers.iter_mut().flatten() {
                layer.full = start;
                let target = layer.target();
                layer.gain.jump(target);
            }
            self.out.jump(1.0);
            self.tell(start, What::Begins);
        }
        if self.running && here == self.sixteenth(self.step + 1) {
            self.step += 1;
            let bar = self.step / STEPS;
            let turns = self.step.is_multiple_of(STEPS);
            if turns {
                self.retune(here, bar);
            }
            let frames = (self.sixteenth(self.step + 1) - here) as u64;
            self.tell(here, What::Step(self.step - FIRST * STEPS, frames));
            if turns {
                self.turn(here, bar, live, done);
            }
        }
    }

    /// Another tempo begins with a bar.
    fn retune(&mut self, here: i64, bar: u64) {
        // A layer that is still fading out is read by the old clock.
        let still = self.leaving.iter().all(Option::is_none);
        if let Some(clock) = self.next_clock.take_if(|_| still) {
            // The control side keeps a handle to the old one, so this frees nothing.
            self.clock = Some(clock);
            self.origin += here - self.frame(bar);
        }
    }

    /// A bar begins.
    fn turn(&mut self, here: i64, bar: u64, live: [&[f32]; 2], done: usize) {
        let length = |bars: u32| (self.frame(bar + u64::from(bars)) - here) as u64;
        let rounds: [Option<u64>; LAYERS] = std::array::from_fn(|n| {
            let layer = self.layers[n].as_ref()?;
            (here >= layer.ends && layer.round(bar) == bar).then(|| length(layer.tape.bars))
        });
        for (n, frames) in rounds.into_iter().enumerate() {
            if let Some(frames) = frames {
                self.tell(here, What::Round(n, frames));
            }
        }
        let busy = self.layers[..self.count]
            .iter()
            .flatten()
            .any(|layer| here < layer.ends);
        if !busy
            && !self.stopping
            && let Some((tape, _)) = self.waiting.take_if(|(_, first)| bar >= *first)
        {
            self.begin_layer(here, bar, tape, live, done);
        }
    }

    /// A layer is recorded from here on.
    fn begin_layer(
        &mut self,
        here: i64,
        bar: u64,
        tape: Arc<Tape>,
        live: [&[f32]; 2],
        done: usize,
    ) {
        // What was taken off cannot come back now.
        for n in self.count..LAYERS {
            if let Some(layer) = self.layers[n].take() {
                self.leave(layer);
            }
        }
        // The 10 ms before the bar: the end of the last block, and the beginning of this one.
        let from_block = done.min(tape.lead);
        for (side, (live, before)) in live.iter().zip(&self.before).enumerate() {
            tape.put(side, 0, &before[from_block..]);
            tape.put(side, tape.lead - from_block, &live[done - from_block..done]);
        }
        let n = self.count;
        let ends = self.frame(bar + u64::from(tape.bars));
        for column in 0..COLUMNS {
            self.pictures.put(n, column, 0.0);
        }
        let mut gain = self.out.clone();
        gain.jump(1.0);
        let begins = bar % u64::from(tape.bars);
        tape.begins.store(begins, Ordering::Relaxed);
        self.pictures.tapes[n].store(tape.id, Ordering::Relaxed);
        self.layers[n] = Some(Layer {
            begins,
            tape,
            start: here,
            ends,
            written: 0,
            full: ends,
            on: true,
            mute: false,
            level: 1.0,
            gain,
        });
        self.count += 1;
        self.tell(here, What::Records(n, (ends - here) as u64));
    }

    /// Put what was played onto every tape that is not full.
    fn write(&mut self, here: i64, live: [&[f32]; 2]) {
        for (n, layer) in self.layers.iter_mut().enumerate() {
            let Some(layer) = layer else { continue };
            let count = (layer.tape.room() - layer.written).clamp(0, live[0].len() as i64) as usize;
            if count == 0 {
                continue;
            }
            debug_assert_eq!(here - layer.start, layer.written);
            let at = layer.tape.lead + layer.written as usize;
            for (side, live) in live.iter().enumerate() {
                layer.tape.put(side, at, &live[..count]);
            }
            let frames = layer.ends - layer.start;
            for (i, (l, r)) in live[0].iter().zip(live[1]).take(count).enumerate() {
                let column = (layer.written + i as i64) * COLUMNS as i64 / frames;
                if column < COLUMNS as i64 {
                    let most = l.abs().max(r.abs());
                    if most > self.pictures.column(n, column as usize) {
                        self.pictures.put(n, column as usize, most);
                    }
                }
            }
            layer.written += count as i64;
        }
    }

    /// Add what comes round. No bar begins inside.
    fn mix(&mut self, here: i64, out: [&mut [f32]; 2]) {
        if !self.running {
            return;
        }
        let [left, right] = out;
        let fall = &mut self.fall[..left.len()];
        self.out
            .process(if self.stopping { 0.0 } else { 1.0 }, fall);
        let (origin, bar, ramp) = (self.origin, self.step / STEPS, self.join);
        let join = ramp.frames() as i64;
        let Some(clock) = &self.clock else { return };
        let frame = |bar: u64| origin + clock.bar(bar) as i64;
        for layer in self.layers.iter_mut().chain(&mut self.leaving).flatten() {
            let target = layer.target();
            let round = layer.round(bar);
            let (start, end) = (frame(round), frame(round + u64::from(layer.tape.bars)));
            let samples = left.iter_mut().zip(right.iter_mut()).zip(&*fall);
            for (i, ((left, right), fall)) in samples.enumerate() {
                let gain = layer.gain.tick(target) * fall;
                let now = here + i as i64;
                if gain == 0.0 || now < layer.full - join {
                    continue;
                }
                let way = |full: i64| ramp.gain(full - now);
                let [l, r] = if now >= end - join {
                    // The join: this round goes, and the next one comes in with what was before its bar.
                    let (new, old) = (way(end), layer.tape.read(now - end));
                    let last = layer.tape.read(now - start);
                    let stays = if now < layer.full { 0.0 } else { 1.0 - new };
                    [0, 1].map(|side| stays * last[side] + new * old[side])
                } else if now < layer.full {
                    // Play was pressed, and the layer comes in somewhere in its round.
                    layer.tape.read(now - start).map(|x| x * way(layer.full))
                } else {
                    layer.tape.read(now - start)
                };
                *left += gain * l;
                *right += gain * r;
            }
        }
        for n in 0..LEAVING {
            if let Some(layer) = self.leaving[n].take_if(|layer| layer.silent()) {
                self.give_back(layer.tape);
            }
        }
    }

    /// The fall after Stop is over.
    fn halt(&mut self, here: i64) {
        (self.running, self.stopping) = (false, false);
        for n in 0..LEAVING {
            if let Some(layer) = self.leaving[n].take() {
                self.give_back(layer.tape);
            }
        }
        if let Some(clock) = self.next_clock.take() {
            self.clock = Some(clock);
        }
        self.tell(here, What::Rest);
    }

    /// Keep the end of what was played, for a recording that begins on the first frames of the next block.
    fn remember(&mut self, live: [&[f32]; 2]) {
        for (before, live) in self.before.iter_mut().zip(live) {
            let (room, new) = (before.len(), live.len().min(before.len()));
            before.copy_within(new.., 0);
            before[room - new..].copy_from_slice(&live[live.len() - new..]);
        }
    }
}

impl std::fmt::Debug for Looper {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Looper")
            .field("running", &self.running)
            .field("step", &self.step)
            .field("count", &self.count)
            .finish_non_exhaustive()
    }
}
