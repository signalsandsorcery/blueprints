//! The engine: a control side and an audio side, joined by queues that never lock.
//!
//! ```text
//!  control                                              audio (the device's callback)
//!  ───────                                              ─────────────────────────────
//!  the notes, the beat ──► Timeline ──► Sequencer ─ ring ─►  Player ──► Instrument ──► device
//!  a key goes down, with its time ───────────────── ring ─────────────►
//!  which frame was heard then? ◄──── the calls ──── ring ──── each call: its first frame and its time
//! ```
//!
//! **A key sounds at once**, from the next block on. **Where its note lies** is another matter: on the tick that the
//! player heard when the key went down. [`Control::press`] asks [`Hand`] for that frame and the sequencer for the tick
//! it played there. [`Control::let_go`] gives the note that was played. The app keeps it and gives the notes that
//! sound back with [`Control::apply`].
//!
//! **The round goes round** in the `procession` sequencer, with the beat as notes of its own. The sequencer ends every
//! note at the round's end. A note that goes on over the end is two parts for it, and the audio side lets the tone
//! sound through where the second part takes over from the first on the same frame.

use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc;

use aethergate::align::{Call, StreamFacts};
use aethergate::{Granted, Io, Offline, Process};
use cantrips_synth::{Instrument, NoteId};
use orrery_time::{MeterChange, PPQ, TempoChange, TempoMap};
use procession::{
    Body, Caps, Config, Event, Frame, Lane, LaneId, LaneKind, LoopRange, Plan, Player, PlayerCaps,
    Region, RegionId, Sequencer, Source, Timeline, Window,
};
use runecraft_core::handoff::{Consumer, Producer, ring};

use crate::hand::Hand;
use crate::phrase::{BEATS, MOST_NOTES, Note, ROUND, SHORTEST, Ticks};
use crate::sound::{self, Tone};

/// Keys, and a lane for each.
pub const KEYS: usize = 128;
/// The lane of the beat, after those of the keys.
const BEAT_LANE: usize = KEYS;
const LANES: usize = KEYS + 1;
/// The slowest and the fastest tempo, in quarter notes a minute.
pub const TEMPOS: (u32, u32) = (40, 240);
/// In a region's number: the first part of a note that goes on over the round's end, its rest, and a beat.
const FIRST_PART: u32 = 1 << 30;
const REST: u32 = 1 << 31;
/// A beat's number in the log: this and the beat, from 0.
pub const BEAT: u32 = 1 << 29;
/// The keys of the beat: the one of a bar, and the others.
const BEAT_KEYS: (u8, u8) = (108, 96);
/// Events the ring to the audio side holds.
const EVENT_RING: usize = 4096;
/// Entries of the log ring.
const LOG_RING: usize = 8192;
/// Presses that can wait for the next block.
const HAND_RING: usize = 64;
/// Calls that can wait for the control side.
const CALL_RING: usize = 4096;
/// Events the sequencer hands over per compile call.
const PLAN_EVENTS: usize = 512;
/// The smallest and largest block the engine sizes itself for. A larger callback is rendered in pieces.
const MIN_BLOCK: u32 = 64;
const MAX_BLOCK: u32 = 8192;

/// What the audio side did, for the self-test.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Heard {
    /// The output frame, counted from the first one the engine rendered.
    pub frame: u64,
    /// Whether the note began or ended.
    pub on: bool,
    /// The key.
    pub key: u8,
    /// The note's number, [`BEAT`] and its number for a beat, or 0 for a key pressed by hand.
    pub note: u32,
}

/// A note as it was played: what [`Control::let_go`] gives.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Played {
    /// The tick that was heard as the key went down.
    pub start: Ticks,
    /// How long the key was down, in ticks: at least the shortest note, at most the round.
    pub length: Ticks,
    /// The key.
    pub key: u8,
    /// How hard it was struck.
    pub velocity: u8,
}

/// What the audio side has done so far.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Stats {
    /// Frames rendered.
    pub frames: u64,
    /// Notes begun.
    pub notes: u64,
    /// Notes that were refused, late, dropped or kept waiting. It should stay 0.
    pub trouble: u64,
}

#[derive(Debug, Default)]
struct Shared {
    frames: AtomicU64,
    notes: AtomicU64,
    trouble: AtomicU64,
}

/// A key pressed by hand, or let go with a velocity of 0.
#[derive(Clone, Copy, Debug)]
struct Press {
    key: u8,
    velocity: u8,
}

/// A key that is down: the frame and the tick that were heard as it went down.
#[derive(Clone, Copy, Debug)]
struct Down {
    frame: u64,
    tick: Ticks,
    velocity: u8,
}

/// The control side. Use it from one thread at a time.
pub struct Control {
    rate: u32,
    tempo: u32,
    map: Arc<TempoMap>,
    seq: Sequencer<TempoMap>,
    notes: Vec<Note>,
    beat: bool,
    /// The frame on which the round began to play, while it plays.
    began: Option<Frame>,
    hand: Hand,
    /// Whether the platform says which frame is at the loudspeaker: then the callback's calls are not asked.
    told: bool,
    down: [Option<Down>; KEYS],
    /// Keys whose release found the ring full: it is sent as soon as there is room, so that none hangs.
    owed: [bool; KEYS],
    plan: Plan,
    sent: usize,
    caught_up: bool,
    to_audio: Producer<Event>,
    by_hand: Producer<Press>,
    calls: Consumer<Call>,
    log: Consumer<Heard>,
    shared: Arc<Shared>,
}

impl std::fmt::Debug for Control {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Control")
            .field("rate", &self.rate)
            .field("tempo", &self.tempo)
            .finish_non_exhaustive()
    }
}

fn why(error: impl std::fmt::Debug) -> String {
    format!("{error:?}")
}

/// Four quarters in a bar at a tempo, as a map between ticks and frames.
fn tempo_map(rate: u32, tempo: u32) -> Result<TempoMap, String> {
    TempoMap::new(
        rate,
        &[TempoChange::new(0, tempo * 1_000)],
        &[MeterChange::new(0, 4, 4)],
    )
    .map_err(why)
}

/// A velocity from 1 to 127 on the sequencer's scale, which ends at 65,535.
fn strength(velocity: u8) -> u16 {
    u16::from(velocity.min(127)) * 516
}

fn region(id: u32, start: Ticks, length: Ticks, key: u8, velocity: u8) -> Region {
    let inside = procession::Note::new(procession::NoteId(0), 0, length, key, strength(velocity));
    Region::new(
        RegionId(id),
        start,
        length,
        Source::Notes {
            notes: vec![inside],
            len: length,
            window: Window::at(0),
        },
    )
}

/// The notes and the beat as a timeline: a lane for each key and one for the beat, and a region for each note.
///
/// The sequencer ends a note at the round's end. So a note that goes on over it is two regions: up to the end, and its
/// rest from the beginning.
fn timeline(notes: &[Note], beat: bool) -> Timeline {
    let mut lanes: Vec<Lane> = (0..LANES as u32)
        .map(|lane| Lane::new(LaneId(lane), LaneKind::Notes))
        .collect();
    for note in notes {
        let regions = &mut lanes[usize::from(note.key)].regions;
        let over = note.start + note.length - ROUND;
        if over <= 0 {
            regions.push(region(
                note.id,
                note.start,
                note.length,
                note.key,
                note.velocity,
            ));
        } else {
            let first = note.id | FIRST_PART;
            regions.push(region(
                first,
                note.start,
                ROUND - note.start,
                note.key,
                note.velocity,
            ));
            regions.push(region(note.id | REST, 0, over, note.key, note.velocity));
        }
    }
    if beat {
        for number in 0..BEATS {
            let key = if number % 4 == 0 {
                BEAT_KEYS.0
            } else {
                BEAT_KEYS.1
            };
            let start = Ticks::from(number) * PPQ;
            lanes[BEAT_LANE]
                .regions
                .push(region(BEAT | number, start, PPQ / 8, key, 100));
        }
    }
    for lane in &mut lanes {
        lane.regions.sort_by_key(|region| region.start);
    }
    Timeline {
        lanes,
        ..Timeline::default()
    }
}

impl Control {
    /// The sample rate the device granted.
    pub fn rate(&self) -> u32 {
        self.rate
    }

    /// Quarter notes a minute.
    pub fn tempo(&self) -> u32 {
        self.tempo
    }

    /// Frames the audio side has rendered.
    pub fn now(&self) -> Frame {
        self.shared.frames.load(Ordering::Acquire)
    }

    /// Whether the round goes.
    pub fn is_playing(&self) -> bool {
        self.began.is_some()
    }

    /// The frame from which a change can be heard: a little ahead of the audio.
    pub fn earliest(&self) -> Frame {
        self.seq.earliest(self.now())
    }

    /// The quarter note of the round that is played on a frame, from 0, or −1 if the round does not go then.
    pub fn beat_at(&self, frame: Frame) -> i32 {
        self.tick_at(frame).map_or(-1, |tick| (tick / PPQ) as i32)
    }

    /// The tick that was heard as a key went down, while it is down and the round goes.
    pub fn pressed_at(&self, key: u8) -> Option<Ticks> {
        self.down.get(usize::from(key))?.map(|down| down.tick)
    }

    /// The frame on which a tick of the first round is played, if the round began on frame 0.
    pub fn frame_of(&self, tick: Ticks) -> Frame {
        self.map.frame_at(tick)
    }

    /// The tick that is played on an output frame, or `None` if the round does not go then.
    pub fn tick_at(&self, frame: Frame) -> Option<Ticks> {
        let began = self.began.filter(|began| frame >= *began)?;
        let tick = self.seq.playhead_at(frame.max(began))?;
        (tick < ROUND).then_some(tick)
    }

    /// What the device says about its output: how long a frame waits before it is heard.
    pub fn facts(&mut self, facts: StreamFacts) {
        self.hand.facts(facts);
    }

    /// The platform itself says that an output frame was at the loudspeaker at the moment `ns`, as a browser does.
    /// From the first such pair on a press is placed by these pairs alone: the callback's own calls are not asked, and
    /// no wait of the device is added.
    pub fn at_the_device(&mut self, frame: Frame, ns: u64) {
        if !self.told {
            self.told = true;
            self.hand.told(self.rate);
        }
        self.take_calls();
        self.hand.call(Call {
            frame,
            frames: 0,
            ns,
        });
    }

    /// By ear: the notes lie this many milliseconds late, so take every press that much earlier.
    pub fn offset(&mut self, ms: f64) -> bool {
        self.hand.offset(ms)
    }

    /// Another tempo. Only while there are no notes: they were played to this one.
    pub fn set_tempo(&mut self, tempo: u32) -> Result<(), String> {
        if !(TEMPOS.0..=TEMPOS.1).contains(&tempo) {
            return Err(format!("the tempo is from {} to {}", TEMPOS.0, TEMPOS.1));
        }
        if !self.notes.is_empty() {
            return Err("the notes were played to this tempo: clear them first".into());
        }
        if tempo != self.tempo {
            let map = Arc::new(tempo_map(self.rate, tempo)?);
            let at = self.seq.earliest(self.now());
            self.seq.set_time_map(Arc::clone(&map), at).map_err(why)?;
            (self.map, self.tempo) = (map, tempo);
            // The keys that are down were pressed to the other tempo.
            self.down = [None; KEYS];
            self.pump()?;
        }
        Ok(())
    }

    /// Make these the notes that sound, a little ahead of the audio. A note that sounds and was not changed sounds on.
    pub fn apply(&mut self, notes: &[Note]) -> Result<Frame, String> {
        let fine = |n: &Note| {
            (0..ROUND).contains(&n.start)
                && (1..=ROUND).contains(&n.length)
                && usize::from(n.key) < KEYS
                && (1..BEAT).contains(&n.id)
        };
        if notes.len() > MOST_NOTES || !notes.iter().all(fine) {
            return Err("these are not notes of the round".into());
        }
        self.notes.clear();
        self.notes.extend_from_slice(notes);
        self.set_timeline()
    }

    /// The beat, or none.
    pub fn set_beat(&mut self, beat: bool) -> Result<Frame, String> {
        self.beat = beat;
        self.set_timeline()
    }

    fn set_timeline(&mut self) -> Result<Frame, String> {
        let at = self.seq.earliest(self.now());
        let timeline = timeline(&self.notes, self.beat);
        let report = self.seq.set_timeline(&timeline, at).map_err(why)?;
        self.pump()?;
        Ok(report.effective)
    }

    /// Let the round go, from its beginning. Returns the frame its first tick sounds on.
    pub fn play(&mut self) -> Result<Frame, String> {
        let at = self.seq.earliest(self.now());
        self.seq.seek(0, at).map_err(why)?;
        let report = self.seq.play(at).map_err(why)?;
        self.began = Some(report.effective);
        // A key that went down before this beginning is not of this round.
        self.down = [None; KEYS];
        self.pump()?;
        Ok(report.effective)
    }

    /// Stop. What sounds falls away, and a key that is still down is not written: while the round does not go, no
    /// frame has a tick, and the next Play forgets the keys that were down. Returns the frame it stops on.
    pub fn stop(&mut self) -> Result<Frame, String> {
        let at = self.seq.earliest(self.now());
        let report = self.seq.stop(at).map_err(why)?;
        self.began = None;
        self.pump()?;
        Ok(report.effective)
    }

    /// The frame and the tick that were heard at a moment.
    fn heard(&self, ns: u64) -> Option<(Frame, Ticks)> {
        let frame = self.hand.heard(ns)?;
        Some((frame, self.tick_at(frame)?))
    }

    /// A key went down at the moment `ns`, on the clock of the calls. It sounds from the next block on. False when
    /// there is no such key or too many presses are waiting.
    pub fn press(&mut self, key: u8, velocity: u8, ns: u64) -> bool {
        let (index, velocity) = (usize::from(key), velocity.clamp(1, 127));
        if index >= KEYS || self.by_hand.push(Press { key, velocity }).is_err() {
            return false;
        }
        self.take_calls();
        // Where its note will lie, if the round goes.
        self.down[index] = self.heard(ns).map(|(frame, tick)| Down {
            frame,
            tick,
            velocity,
        });
        true
    }

    /// The key went up at the moment `ns`. Returns the note that was played, if the round went all the while.
    pub fn let_go(&mut self, key: u8, ns: u64) -> Option<Played> {
        let index = usize::from(key);
        if index >= KEYS {
            return None;
        }
        self.owed[index] = self.by_hand.push(Press { key, velocity: 0 }).is_err();
        self.take_calls();
        let down = self.down[index].take()?;
        let (frame, _) = self.heard(ns)?;
        // How long it was down, as ticks of this tempo.
        let length = self.map.tick_at_or_after(frame.saturating_sub(down.frame));
        Some(Played {
            start: down.tick,
            length: length.clamp(SHORTEST, ROUND),
            key,
            velocity: down.velocity,
        })
    }

    fn take_calls(&mut self) {
        while let Some(call) = self.calls.pop() {
            // Told from outside which frame is at the loudspeaker, the callback's calls are only taken away.
            if !self.told {
                self.hand.call(call);
            }
        }
    }

    /// Compile events up to the lookahead and send them to the audio side, and take in the calls it reports.
    ///
    /// Call it every few milliseconds. It never allocates. When the ring is full it stops and carries on at the next
    /// call, in order.
    pub fn pump(&mut self) -> Result<(), String> {
        self.take_calls();
        for key in 0..KEYS {
            if self.owed[key] {
                let release = Press {
                    key: key as u8,
                    velocity: 0,
                };
                self.owed[key] = self.by_hand.push(release).is_err();
            }
        }
        let now = self.now();
        loop {
            while self.sent < self.plan.len() {
                if self.to_audio.push(self.plan.events()[self.sent]).is_err() {
                    return Ok(());
                }
                self.sent += 1;
            }
            self.plan.clear();
            self.sent = 0;
            if self.caught_up {
                self.caught_up = false;
                return Ok(());
            }
            let until = self.seq.horizon(now).max(self.seq.compiled_until());
            let compiled = self.seq.compile(until, &mut self.plan).map_err(why)?;
            self.caught_up = compiled.complete;
        }
    }

    /// Move the log so far into `into`. Empty unless the engine was built with a log.
    pub fn take_log(&mut self, into: &mut Vec<Heard>) {
        while let Some(heard) = self.log.pop() {
            into.push(heard);
        }
    }

    /// What the audio side has done so far.
    pub fn stats(&self) -> Stats {
        let s = &self.shared;
        Stats {
            frames: s.frames.load(Ordering::Acquire),
            notes: s.notes.load(Ordering::Relaxed),
            trouble: s.trouble.load(Ordering::Relaxed),
        }
    }
}

/// A key pressed by hand.
#[derive(Clone, Copy)]
struct Pressed {
    /// The number that the instrument knows its note by.
    id: u64,
    /// The frame it began on, and the one it ends on once it is let go.
    from: u64,
    until: Option<u64>,
}

/// A note that sounds from the round: the region that began it, and the number the instrument knows it by.
#[derive(Clone, Copy)]
struct Sounding {
    region: u32,
    id: u64,
}

/// The notes that sound, as the audio side knows them.
struct Voices {
    synth: Instrument<Tone>,
    next: u64,
    /// For each lane the note of the round that sounds.
    held: [Option<Sounding>; LANES],
    /// For each lane a first part that has ended at the round's end, and where in the block: its rest may take over.
    over: [Option<(Sounding, usize)>; LANES],
    waiting: usize,
    /// The keys pressed by hand.
    hand: [Option<Pressed>; KEYS],
    /// How long such a key sounds at least, in frames. A press and its release can come together, before the next
    /// block: a quick tap. Without this it would be silent.
    least: u64,
    log: Option<Producer<Heard>>,
    notes: u64,
    trouble: u64,
}

impl Voices {
    fn start(&mut self, key: u8, velocity: f32, at: usize) -> u64 {
        self.next += 1;
        let begun = self
            .synth
            .note_on(NoteId(self.next), f32::from(key), velocity, at);
        self.notes += 1;
        self.trouble += u64::from(!begun);
        self.next
    }

    fn end(&mut self, id: u64, at: usize) {
        self.trouble += u64::from(!self.synth.note_off(NoteId(id), at));
    }

    fn log(&mut self, heard: Heard) {
        if let Some(log) = self.log.as_mut()
            && log.push(heard).is_err()
        {
            self.trouble += 1;
        }
    }

    /// Take a press or a release in at the start of the block that begins with frame `now`.
    fn press(&mut self, press: Press, now: u64) {
        let key = usize::from(press.key);
        if press.velocity == 0 {
            if let Some(pressed) = &mut self.hand[key] {
                pressed.until = Some(now.max(pressed.from + self.least));
            }
            return;
        }
        if let Some(pressed) = self.hand[key].take() {
            self.end(pressed.id, 0);
        }
        let velocity = f32::from(press.velocity) / 127.0;
        self.hand[key] = Some(Pressed {
            id: self.start(press.key, velocity, 0),
            from: now,
            until: None,
        });
        self.log(Heard {
            frame: now,
            on: true,
            key: press.key,
            note: 0,
        });
    }

    /// End the keys let go whose time is over in this block.
    fn let_go(&mut self, now: u64, frames: usize) {
        for key in 0..KEYS {
            let over = |pressed: &mut Pressed| {
                pressed
                    .until
                    .is_some_and(|until| until < now + frames as u64)
            };
            if let Some(Pressed {
                id,
                until: Some(until),
                ..
            }) = self.hand[key].take_if(over)
            {
                self.end(id, (until - now) as usize);
                self.log(Heard {
                    frame: until,
                    on: false,
                    key: key as u8,
                    note: 0,
                });
            }
        }
    }

    /// The round begins a note on a lane, `at` frames into the block.
    fn on(&mut self, lane: usize, region: u32, heard: Heard, velocity: f32, at: usize) {
        if region & REST != 0 {
            // The rest of a note that went over the round's end. If its first part sounded up to this very frame, the
            // tone goes on. A rest alone is silent: a note sounds only if its beginning was played.
            let same = |(first, off): &mut (Sounding, usize)| {
                first.region == region ^ REST ^ FIRST_PART && *off == at
            };
            if let Some((first, _)) = self.over[lane].take_if(same) {
                self.waiting -= 1;
                self.held[lane] = Some(Sounding {
                    region,
                    id: first.id,
                });
            }
            return;
        }
        self.settle(lane, heard.frame - at as u64);
        // The sequencer has ended the note before on this lane. If it ever had not, this would.
        if let Some(before) = self.held[lane].take() {
            self.end(before.id, at);
            self.trouble += 1;
        }
        let id = self.start(heard.key, velocity, at);
        self.held[lane] = Some(Sounding { region, id });
        self.log(heard);
    }

    /// The round ends a note on a lane.
    fn off(&mut self, lane: usize, region: u32, heard: Heard, at: usize) {
        let Some(sounding) = self.held[lane].take_if(|sounding| sounding.region == region) else {
            return;
        };
        if region & FIRST_PART != 0 {
            // Its rest may begin on this frame: wait for it until the block's events are through.
            self.settle(lane, heard.frame - at as u64);
            self.over[lane] = Some((sounding, at));
            self.waiting += 1;
        } else {
            self.end(sounding.id, at);
            self.log(heard);
        }
    }

    /// End a first part whose rest did not take over. `block` is the frame the block begins with.
    fn settle(&mut self, lane: usize, block: u64) {
        if let Some((first, at)) = self.over[lane].take() {
            self.waiting -= 1;
            self.end(first.id, at);
            self.log(Heard {
                frame: block + at as u64,
                on: false,
                key: lane as u8,
                note: first.region & !(FIRST_PART | REST),
            });
        }
    }
}

/// The audio side: everything the callback touches.
struct Audio {
    from_control: Consumer<Event>,
    by_hand: Consumer<Press>,
    calls: Producer<Call>,
    /// An event taken from the ring that the player had no room for yet.
    waiting: Option<Event>,
    player: Player,
    voices: Voices,
    left: Vec<f32>,
    right: Vec<f32>,
    frame: u64,
    shared: Arc<Shared>,
}

impl Audio {
    /// Render one block of at most `left.len()` frames into `out` (interleaved, `channels` wide).
    fn block(&mut self, out: &mut [f32], channels: usize) {
        let frames = (out.len() / channels).min(self.left.len());
        let start = self.frame;
        let voices = &mut self.voices;

        // 1. Take what the control side sent. The player sorts it by frame.
        while let Some(event) = self.waiting.take().or_else(|| self.from_control.pop()) {
            if self.player.push(event).is_err() {
                self.waiting = Some(event);
                voices.trouble += 1;
                break;
            }
        }

        // 2. Keys pressed by hand, then the notes of the round that begin or end in this block, each at its offset.
        while let Some(press) = self.by_hand.pop() {
            voices.press(press, start);
        }
        voices.let_go(start, frames);
        self.player
            .render(start, frames as u32, &mut |offset: u32, event: &Event| {
                let at = offset as usize;
                let frame = start + u64::from(offset);
                match event.body {
                    Body::NoteOn {
                        lane,
                        region,
                        key,
                        velocity,
                        ..
                    } => {
                        let heard = Heard {
                            frame,
                            on: true,
                            key,
                            note: region.0 & !(FIRST_PART | REST),
                        };
                        let velocity = f32::from(velocity) / 65_535.0;
                        voices.on(lane.0 as usize % LANES, region.0, heard, velocity, at);
                    }
                    Body::NoteOff { lane, region, .. } => {
                        let lane = lane.0 as usize % LANES;
                        let heard = Heard {
                            frame,
                            on: false,
                            key: lane as u8,
                            note: region.0 & !(FIRST_PART | REST),
                        };
                        voices.off(lane, region.0, heard, at);
                    }
                    _ => {}
                }
            });
        // A first part whose rest did not come ends where it ended.
        for lane in 0..LANES {
            if voices.waiting == 0 {
                break;
            }
            voices.settle(lane, start);
        }

        // 3. The instrument plays, and keeps its sound under its ceiling.
        let (l, r) = (&mut self.left[..frames], &mut self.right[..frames]);
        voices.synth.process(l, r);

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
        let played = self.player.stats();
        let late = played.late_events + played.late_splices + played.overflowed;
        let shared = &self.shared;
        shared.notes.store(voices.notes, Ordering::Relaxed);
        shared.trouble.store(
            voices.trouble + late + voices.synth.faults(),
            Ordering::Relaxed,
        );
        shared.frames.store(self.frame, Ordering::Release);
    }
}

/// The [`Process`] given to the device. It builds the engine when the grant is known.
struct Deferred {
    log: bool,
    ready: mpsc::Sender<Result<Control, String>>,
    audio: Option<Audio>,
}

impl Process for Deferred {
    fn prepare(&mut self, granted: &Granted) {
        // The opening thread, not the audio thread: allocating is fine here.
        let built = build(self.log, granted.rate, granted.max_frames_per_call);
        let (control, audio) = match built {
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
        // The call's first frame and its time: what the control side finds a press's place from.
        let call = Call {
            frame: audio.frame,
            frames: (io.output.len() / channels) as u32,
            ns: io.time.host_ns,
        };
        // If the ring is full this call is lost. The line is found from the others.
        let _ = audio.calls.push(call);
        // A callback larger than the size the device promised is rendered in pieces.
        let most = audio.left.len() * channels;
        for piece in io.output.chunks_mut(most) {
            audio.block(piece, channels);
        }
    }
}

/// A process to open a device with, and the channel the [`Control`] arrives on once the device has granted a rate. With
/// `log`, the audio side writes down every note.
pub fn deferred(log: bool) -> (Box<dyn Process>, mpsc::Receiver<Result<Control, String>>) {
    let (ready, arrives) = mpsc::channel();
    let process = Deferred {
        log,
        ready,
        audio: None,
    };
    (Box::new(process), arrives)
}

/// The engine with no device: `aethergate`'s offline renderer runs the same callback on the caller's thread.
///
/// Call [`Control::pump`] before each [`Offline::render`]. The output is stereo, interleaved.
pub fn offline(log: bool, rate: u32, max_frames: u32) -> Result<(Offline, Control), String> {
    let (process, arrives) = deferred(log);
    let renderer = Offline::new(rate, 2, max_frames, process);
    let control = arrives
        .try_recv()
        .map_err(|_| "the engine was not prepared".to_string())??;
    Ok((renderer, control))
}

/// What the sequencer makes room for: a lane for each key and one for the beat, and up to two regions for each note.
const CAPS: Caps = Caps {
    lanes: LANES,
    regions: 2 * MOST_NOTES + BEATS as usize,
    clips: 0,
    notes: 2 * MOST_NOTES + BEATS as usize,
    points: 0,
    scenes: 0,
    slots: 0,
    sources: 0,
    pending_launches: 2 * LANES,
};

fn build(log: bool, rate: u32, max_frames: u32) -> Result<(Control, Audio), String> {
    let block = max_frames.clamp(MIN_BLOCK, MAX_BLOCK);
    let tempo = 100;
    // A change takes effect at least three blocks ahead, and events are compiled 100 ms ahead or twice that margin.
    let margin = (3 * Frame::from(block)).max(Frame::from(rate) / 100);
    let config = Config {
        lookahead: (Frame::from(rate) / 10).max(2 * margin),
        margin,
        ..Config::defaults(rate, block, CAPS)
    };
    let map = Arc::new(tempo_map(rate, tempo)?);
    let mut seq = Sequencer::new(config, Arc::clone(&map)).map_err(why)?;
    let whole = LoopRange {
        start: 0,
        end: ROUND,
    };
    seq.set_loop(Some(whole), 0).map_err(why)?;

    let (to_audio, from_control) = ring::<Event>(EVENT_RING);
    let (press, by_hand) = ring::<Press>(HAND_RING);
    let (call_in, call_out) = ring::<Call>(CALL_RING);
    let (log_in, log_out) = ring::<Heard>(LOG_RING);
    let shared = Arc::new(Shared::default());
    let mut control = Control {
        rate,
        tempo,
        map,
        seq,
        notes: Vec::with_capacity(MOST_NOTES),
        beat: true,
        began: None,
        hand: Hand::new(rate),
        told: false,
        down: [None; KEYS],
        owed: [false; KEYS],
        plan: Plan::with_capacity(PLAN_EVENTS),
        sent: 0,
        caught_up: false,
        to_audio,
        by_hand: press,
        calls: call_out,
        log: log_out,
        shared: Arc::clone(&shared),
    };
    let audio = Audio {
        from_control,
        by_hand,
        calls: call_in,
        waiting: None,
        player: Player::new(PlayerCaps {
            queued_events: EVENT_RING,
            held_notes: LANES,
            lanes: LANES,
        }),
        voices: Voices {
            synth: sound::instrument(rate).map_err(|e| e.to_string())?,
            next: 0,
            held: [None; LANES],
            over: [None; LANES],
            waiting: 0,
            hand: [None; KEYS],
            least: u64::from(rate) / 50,
            log: log.then_some(log_in),
            notes: 0,
            trouble: 0,
        },
        left: vec![0.0; block as usize],
        right: vec![0.0; block as usize],
        frame: 0,
        shared,
    };
    control.set_timeline()?;
    Ok((control, audio))
}
