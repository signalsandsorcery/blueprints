//! The engine: a control side and an audio side, joined by queues that never lock.
//!
//! ```text
//!  control                                      audio (the device's callback)
//!  ───────                                      ─────────────────────────────
//!  Song ──► TempoMap ─┐                         ┌─ a note ───────────► Voice ───┐
//!           Timeline ─┴► Sequencer ── ring ──► Player                           + ──► Limiter ──► device
//!  a loop, two levels ─────────────── ring ──►  └─ the loop's place ─► Stretch ─┘
//! ```
//!
//! [`Control`] owns `procession`'s sequencer and gives it the tempo map. The sequencer stamps every event with the
//! frame it is due on, and the audio side takes each event in on that frame. So a block has no say in where a note
//! begins: 1 frame a block or 4096, the same note begins on the same frame.
//!
//! **The notes** need no more than that. A note that lies on a tick sounds on the frame the map gives the tick, at a
//! steady tempo, in the middle of a ramp, and after the tempo line was changed while it plays.
//!
//! **The drum loop** is a recording, so it cannot be moved note by note. The timeline has a second lane for it: its
//! place, in beats since the song's beginning. An event of that lane says "on this frame the song is at beat 9.25, and
//! on frame so-and-so it will be at 9.5". From the two the audio side knows where in the recording it should be on
//! every frame, and how fast the recording has to go. It tells `cantrips`' [`Stretch`] the speed, which plays the
//! recording slower or faster at the pitch it has.
//!
//! The stretch lays pieces of 35 ms, and takes a new speed in with the next piece. So it is never exactly where it
//! should be, and what is left over would add up. Every [`STEP`] frames the audio side therefore looks how far the
//! recording is from its place and adds a little to the speed or takes a little off, so that the distance is made up
//! in [`CATCH_UP`] seconds. If the distance is more than [`FAR`] seconds, after a jump of the tempo line for one, the
//! recording goes to its place at once, over the stretch's own short fade.

use std::sync::Arc;
use std::sync::atomic::{AtomicU32, AtomicU64, Ordering};
use std::sync::mpsc;

use aethergate::{Granted, Io, Offline, Process};
use cantrips::limiter::{Limiter, LimiterConfig};
use cantrips::stretch::Stretch;
use cantrips_synth::{Envelope, Filter, Glide, Oscillator, Shape, hz};
use orrery_time::TempoMap;
use procession::{
    Body, Caps, Config, Event, Frame, LoopRange, NoteId, Plan, Player, PlayerCaps, Ramp, Sequencer,
    Ticks, TransportMark,
};
use runecraft_core::handoff::{Consumer, Producer, ring};

use crate::loops::Loop;
use crate::song::{LENGTH, NOTES, PLACE, PLACE_STEP, Song};

/// How often the audio side looks where the recording is, in frames. It counts from the first frame rendered, not
/// from a block's beginning.
pub const STEP: u64 = 64;
/// In how many seconds a distance between the recording and its place is made up.
pub const CATCH_UP: f64 = 0.1;
/// From which distance on, in seconds, the recording goes to its place at once.
pub const FAR: f64 = 0.05;
/// How long a level takes to get where it was set, and the loop to fade when it stops, in milliseconds.
pub const FADE_MS: f32 = 5.0;
/// How loud the voice of the notes is: about −14 dB.
const VOICE: f32 = 0.2;
/// Events the ring to the audio side holds.
const EVENT_RING: usize = 4096;
/// Orders that can wait for their frame.
const ORDER_RING: usize = 64;
/// Events the sequencer hands over per compile call.
const PLAN_EVENTS: usize = 512;
/// The smallest and largest block the engine sizes itself for. `aethergate` splits a larger callback.
const MIN_BLOCK: u32 = 64;
const MAX_BLOCK: u32 = 8192;

/// What the audio side has done so far.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Stats {
    /// Frames rendered.
    pub frames: u64,
    /// Events that came late, were dropped or kept waiting. It should stay 0.
    pub trouble: u64,
    /// How far the recording was from its place when the audio side last looked, in milliseconds of the recording.
    /// Above nought it is ahead.
    pub off_ms: f32,
    /// How often the recording went to its place at once.
    pub jumps: u32,
}

#[derive(Debug, Default)]
struct Shared {
    frames: AtomicU64,
    trouble: AtomicU64,
    off_bits: AtomicU32,
    jumps: AtomicU32,
}

/// Something the control side asks for, and the frame it happens on.
#[derive(Debug)]
struct Order {
    at: Frame,
    what: What,
}

#[derive(Debug)]
enum What {
    Loop(Arc<Loop>),
    /// How loud the notes are and how loud the loop is, as gains.
    Levels([f32; 2]),
}

/// The control side. Use it from one thread at a time.
pub struct Control {
    rate: u32,
    seq: Sequencer<TempoMap>,
    song: Song,
    plan: Plan,
    sent: usize,
    caught_up: bool,
    to_audio: Producer<Event>,
    orders: Producer<Order>,
    /// The loop, and those before it that the audio side may still hold. One handle of each stays here, so that no
    /// memory is freed on the audio thread.
    loops: Vec<Arc<Loop>>,
    shared: Arc<Shared>,
}

impl std::fmt::Debug for Control {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Control")
            .field("rate", &self.rate)
            .field("song", &self.song)
            .finish_non_exhaustive()
    }
}

fn why(error: impl std::fmt::Debug) -> String {
    format!("{error:?}")
}

impl Control {
    /// The sample rate the device granted.
    pub fn rate(&self) -> u32 {
        self.rate
    }

    /// The song last applied.
    pub fn song(&self) -> &Song {
        &self.song
    }

    /// The loop that plays, or will from the frame its order is due on.
    pub fn drums(&self) -> &Loop {
        self.loops.last().expect("there is always a loop")
    }

    /// Frames the audio side has rendered.
    pub fn now(&self) -> Frame {
        self.shared.frames.load(Ordering::Acquire)
    }

    /// The first output frame a change made now can be heard on.
    pub fn earliest(&self) -> Frame {
        self.seq.earliest(self.now())
    }

    /// Whether it plays.
    pub fn is_playing(&self) -> bool {
        self.seq.is_playing()
    }

    /// The tick that is played on an output frame, or `None` if nothing plays then.
    pub fn tick_at(&self, frame: Frame) -> Option<Ticks> {
        self.seq.playhead_at(frame)
    }

    /// Make `next` the song. Returns the frame from which it is heard, a little ahead of the audio. While it plays,
    /// it plays on from the same place in the bars: the notes and the loop move to where the new tempo line puts
    /// them.
    pub fn apply(&mut self, next: &Song) -> Result<Frame, String> {
        let at = self.earliest();
        let mut effective = at;
        if next.tempos() != self.song.tempos() {
            let map = Arc::new(next.tempo_map(self.rate)?);
            effective = self.seq.set_time_map(map, at).map_err(why)?.effective;
        }
        if next.notes() != self.song.notes() {
            let report = self.seq.set_timeline(&next.timeline(), at).map_err(why)?;
            effective = report.effective;
        }
        self.song.clone_from(next);
        self.pump()?;
        Ok(effective)
    }

    /// Play from a tick, also while it plays. Returns the frame that tick sounds on.
    pub fn play(&mut self, from: Ticks) -> Result<Frame, String> {
        if !(0..LENGTH).contains(&from) {
            return Err("it does not play from there".into());
        }
        let at = self.earliest();
        self.seq.seek(from, at).map_err(why)?;
        let report = self.seq.play(at).map_err(why)?;
        self.pump()?;
        Ok(report.effective)
    }

    /// Stop. The note that sounds dies away, and the loop fades. Returns the frame it stops on.
    pub fn stop(&mut self) -> Result<Frame, String> {
        let report = self.seq.stop(self.earliest()).map_err(why)?;
        self.pump()?;
        Ok(report.effective)
    }

    /// Play this loop from now on, at its place in the bars. Returns the frame from which it is heard.
    ///
    /// It must have the device's sample rate. The stretch plays one frame of a recording for one frame of the device,
    /// so a recording at another rate would sound higher or lower.
    pub fn set_loop(&mut self, drums: Loop) -> Result<Frame, String> {
        if drums.rate() != self.rate {
            return Err(format!(
                "the loop is at {} Hz and the device at {} Hz",
                drums.rate(),
                self.rate
            ));
        }
        self.loops.retain(|held| Arc::strong_count(held) > 1);
        let drums = Arc::new(drums);
        let at = self.order(What::Loop(Arc::clone(&drums)))?;
        self.loops.push(drums);
        Ok(at)
    }

    /// How loud the notes are and how loud the loop is, as gains from 0 to 2. Returns the frame from which it is
    /// heard.
    pub fn set_levels(&mut self, notes: f32, drums: f32) -> Result<Frame, String> {
        if notes.is_nan() || drums.is_nan() {
            return Err("that is not a number".into());
        }
        self.order(What::Levels([notes.clamp(0.0, 2.0), drums.clamp(0.0, 2.0)]))
    }

    fn order(&mut self, what: What) -> Result<Frame, String> {
        let at = self.earliest();
        self.orders
            .push(Order { at, what })
            .map_err(|_| "too many changes are waiting".to_string())?;
        Ok(at)
    }

    /// Compile events up to the lookahead and send them to the audio side.
    ///
    /// Call it every few milliseconds. It never allocates. When the ring is full it stops and carries on at the next
    /// call, in order.
    pub fn pump(&mut self) -> Result<(), String> {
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

    /// What the audio side has done so far.
    pub fn stats(&self) -> Stats {
        let s = &self.shared;
        Stats {
            frames: s.frames.load(Ordering::Acquire),
            trouble: s.trouble.load(Ordering::Relaxed),
            off_ms: f32::from_bits(s.off_bits.load(Ordering::Relaxed)),
            jumps: s.jumps.load(Ordering::Relaxed),
        }
    }
}

/// The voice of the notes: a saw through a low-pass filter, one note at a time.
///
/// While no note sounds it gives exactly nought, and a note begins with the same samples whenever it begins. So a
/// test can read off a recording on which frame a note began.
struct Voice {
    oscillator: Oscillator,
    filter: Filter,
    envelope: Envelope,
    hz: f32,
    sounding: Option<NoteId>,
}

impl Voice {
    fn new(rate: u32) -> Voice {
        let mut envelope = Envelope::new(rate);
        envelope.set(0.002, 0.12, 0.45, 0.05);
        let mut filter = Filter::new(rate);
        filter.set(1400.0, 1.2);
        Voice {
            oscillator: Oscillator::new(rate, Shape::Saw),
            filter,
            envelope,
            hz: 0.0,
            sounding: None,
        }
    }

    fn on(&mut self, note: NoteId, key: u8) {
        if self.envelope.is_idle() {
            self.oscillator.reset();
            self.filter.reset();
        }
        self.hz = hz(f32::from(key));
        self.sounding = Some(note);
        self.envelope.gate(true);
    }

    /// The end of a note. Of one that another has taken over from already, nothing is left to end.
    fn off(&mut self, note: NoteId) {
        if Some(note) == self.sounding {
            self.sounding = None;
            self.envelope.gate(false);
        }
    }

    #[inline]
    fn tick(&mut self) -> f32 {
        if self.envelope.is_idle() {
            return 0.0;
        }
        VOICE * self.filter.tick(self.oscillator.tick(self.hz)) * self.envelope.tick()
    }
}

/// The last event of the loop's place: on frame `from` the song is `beats` in, and `ramp` says how it goes on.
#[derive(Clone, Copy)]
struct Place {
    from: Frame,
    beats: f32,
    ramp: Ramp,
}

impl Place {
    /// How many beats of the song have gone by on a frame.
    fn at(&self, frame: Frame) -> f64 {
        f64::from(self.ramp.value_at(self.from, self.beats, frame))
    }

    /// How many beats go by in one frame.
    fn pace(&self) -> f64 {
        match self.ramp {
            Ramp::Linear { until, to } if until > self.from => {
                f64::from(to - self.beats) / (until - self.from) as f64
            }
            _ => 0.0,
        }
    }
}

/// Everything that makes the frames between two events.
struct Rig {
    rate: f64,
    voice: Voice,
    stretch: Stretch,
    drums: Arc<Loop>,
    place: Place,
    playing: bool,
    /// Whether the stretch runs. It rests while nothing of the loop can be heard: when the song stands still, and when
    /// the loop is turned all the way down. That is decided at a look, so the block has no say in it either.
    running: bool,
    /// The loop begins: it goes to its place without a fade, since nothing sounds that could fade.
    begin: bool,
    /// The place or the loop is another one since the last look.
    turned: bool,
    /// The gains that were asked for, and where they are on their way there: the notes, the loop.
    levels: [f32; 2],
    gains: [Glide; 2],
    /// 1 while it plays, and 0 a few milliseconds after it stopped.
    open: Glide,
    orders: Consumer<Order>,
    /// An order taken from the ring whose frame has not come yet.
    waiting: Option<Order>,
    left: Vec<f32>,
    right: Vec<f32>,
    off_ms: f32,
    jumps: u32,
    trouble: u64,
}

impl Rig {
    /// Make the frames `from..to` of the block that begins with output frame `start`.
    fn run(&mut self, start: Frame, from: usize, to: usize) {
        let mut at = from;
        while at < to {
            let frame = start + at as u64;
            // An order happens on its frame, whatever the block is.
            while let Some(order) = self.waiting.take().or_else(|| self.orders.pop()) {
                if order.at > frame {
                    self.waiting = Some(order);
                    break;
                }
                self.take(order.what);
            }
            if frame.is_multiple_of(STEP) || self.turned {
                self.steer(frame);
            }
            // Up to the next look, or to an order that waits for a frame before it.
            let mut end = to.min(at + (STEP - frame % STEP) as usize);
            if let Some(order) = &self.waiting {
                end = end.min((order.at - start) as usize);
            }
            self.piece(at, end);
            at = end;
        }
    }

    fn take(&mut self, what: What) {
        match what {
            What::Levels(levels) => (self.levels, self.turned) = (levels, true),
            What::Loop(drums) => {
                // The control side keeps a handle of the old loop, so letting go of it here frees nothing.
                self.drums = drums;
                self.fit();
                (self.begin, self.turned) = (true, true);
            }
        }
    }

    /// Tell the stretch where a new loop ends: from there it goes on at the beginning.
    fn fit(&mut self) {
        self.stretch.set_loop(Some((0, self.drums.len())));
    }

    /// Look where the recording is, and set its speed so that it comes to where it should be.
    fn steer(&mut self, frame: Frame) {
        self.turned = false;
        let wanted = self.levels[1] > 0.0 || self.gains[1].value() > 0.0;
        self.running = wanted && (self.playing || self.open.value() > 0.0);
        if !self.playing || !wanted {
            // After a rest it begins anew.
            self.begin |= !self.running;
            return;
        }
        let length = self.drums.len() as f64;
        let a_beat = length / f64::from(self.drums.beats());
        // Where the recording should be on this frame, and how many of its frames go by in one of the device's.
        let due = self.place.at(frame) % f64::from(self.drums.beats()) * a_beat;
        let pace = self.place.pace() * a_beat;
        if self.begin {
            self.begin = false;
            self.stretch.start_at(due as usize);
            self.stretch.set_speed(pace);
            self.off_ms = 0.0;
            return;
        }
        // The distance the nearer way round the loop.
        let mut off = self.stretch.position() - due;
        off -= length * (off / length).round();
        let seconds = off / self.rate;
        self.off_ms = (1000.0 * seconds) as f32;
        if seconds.abs() > FAR {
            self.stretch.seek(due as usize);
            self.stretch.set_speed(pace);
            self.jumps += 1;
        } else {
            self.stretch.set_speed(pace - off / (CATCH_UP * self.rate));
        }
    }

    /// The frames `from..to` of the block: the loop, the voice, and the two levels.
    fn piece(&mut self, from: usize, to: usize) {
        let (left, right) = (&mut self.left[from..to], &mut self.right[from..to]);
        if self.running {
            self.stretch
                .process(&*self.drums, &mut [&mut *left, &mut *right]);
        } else {
            left.fill(0.0);
            right.fill(0.0);
        }
        let open = if self.playing { 1.0 } else { 0.0 };
        for (l, r) in left.iter_mut().zip(right.iter_mut()) {
            let note = self.gains[0].tick(self.levels[0]) * self.voice.tick();
            let drums = self.gains[1].tick(self.levels[1]) * self.open.tick(open);
            (*l, *r) = (drums * *l + note, drums * *r + note);
        }
    }

    /// Take one event of the sequencer in, on the frame it is due.
    fn event(&mut self, event: &Event) {
        match event.body {
            // The player keeps a note back that only goes on where Play begins: no note starts in its middle.
            Body::NoteOn {
                lane, note, key, ..
            } if lane == NOTES => self.voice.on(note, key),
            // The sequencer ends the note that sounds when it stops.
            Body::NoteOff { lane, note, .. } if lane == NOTES => self.voice.off(note),
            Body::Transport(TransportMark::Started { .. }) => {
                (self.playing, self.begin, self.turned) = (true, true, true);
            }
            Body::Transport(TransportMark::Stopped { .. }) => {
                (self.playing, self.turned) = (false, true);
            }
            Body::Param {
                lane, value, ramp, ..
            } if lane == PLACE => {
                // The line counts from the event's own frame, also if the event came late.
                self.place = Place {
                    from: event.frame,
                    beats: value,
                    ramp,
                };
                self.turned = true;
            }
            _ => {}
        }
    }
}

/// The audio side: everything the callback touches.
struct Audio {
    from_control: Consumer<Event>,
    /// An event taken from the ring that the player had no room for yet.
    waiting: Option<Event>,
    player: Player,
    rig: Rig,
    limiter: Limiter,
    frame: u64,
    shared: Arc<Shared>,
}

impl Audio {
    /// Render one block of at most `left.len()` frames into `out` (interleaved, `channels` wide).
    fn block(&mut self, out: &mut [f32], channels: usize) {
        let frames = (out.len() / channels).min(self.rig.left.len());
        let start = self.frame;
        let rig = &mut self.rig;

        // 1. Take what the control side sent. The player sorts it by frame.
        while let Some(event) = self.waiting.take().or_else(|| self.from_control.pop()) {
            if self.player.push(event).is_err() {
                self.waiting = Some(event);
                rig.trouble += 1;
                break;
            }
        }

        // 2. Make the frames up to each event, then take the event in: a note, or where the loop should be.
        let mut done = 0;
        self.player
            .render(start, frames as u32, &mut |offset: u32, event: &Event| {
                let at = offset as usize;
                rig.run(start, done, at);
                done = at;
                rig.event(event);
            });
        rig.run(start, done, frames);

        // 3. Keep the sound under the ceiling.
        let (l, r) = (&mut rig.left[..frames], &mut rig.right[..frames]);
        // On an error the limiter has silenced the buffers, which is the safe output.
        let _ = self.limiter.process(&mut [&mut *l, &mut *r]);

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
        shared.trouble.store(rig.trouble + late, Ordering::Relaxed);
        shared
            .off_bits
            .store(rig.off_ms.to_bits(), Ordering::Relaxed);
        shared.jumps.store(rig.jumps, Ordering::Relaxed);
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
        let built = build(granted.rate, granted.max_frames_per_call);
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
        // No call is larger than the size the device promised: `aethergate` splits one that would be.
        audio.block(io.output, channels);
    }
}

/// A process to open a device with, and the channel the [`Control`] arrives on once the device has granted a rate.
pub fn deferred() -> (Box<dyn Process>, mpsc::Receiver<Result<Control, String>>) {
    let (ready, arrives) = mpsc::channel();
    (Box::new(Deferred { ready, audio: None }), arrives)
}

/// The engine with no device: `aethergate`'s offline renderer runs the same callback on the caller's thread.
///
/// Call [`Control::pump`] before each [`Offline::render`]. The output is stereo, interleaved.
pub fn offline(rate: u32, max_frames: u32) -> Result<(Offline, Control), String> {
    let (process, arrives) = deferred();
    let renderer = Offline::new(rate, 2, max_frames, process);
    let control = arrives
        .try_recv()
        .map_err(|_| "the engine was not prepared".to_string())??;
    Ok((renderer, control))
}

/// What the sequencer makes room for: the lane of the notes and the lane of the loop's place, a region in each.
const CAPS: Caps = Caps {
    lanes: 2,
    regions: 2,
    clips: 0,
    notes: 256,
    points: (LENGTH / PLACE_STEP) as usize + 1,
    scenes: 0,
    slots: 0,
    sources: 0,
    pending_launches: 0,
};

fn build(rate: u32, max_frames: u32) -> Result<(Control, Audio), String> {
    let block = max_frames.clamp(MIN_BLOCK, MAX_BLOCK);
    let song = Song::demo();
    // A change takes effect at least three blocks ahead, and events are compiled 100 ms ahead or twice that margin.
    let margin = (3 * Frame::from(block)).max(Frame::from(rate) / 100);
    let config = Config {
        lookahead: (Frame::from(rate) / 10).max(2 * margin),
        margin,
        ..Config::defaults(rate, block, CAPS)
    };
    let map = Arc::new(song.tempo_map(rate)?);
    let mut seq = Sequencer::new(config, map).map_err(why)?;
    seq.set_timeline(&song.timeline(), 0).map_err(why)?;
    let whole = LoopRange {
        start: 0,
        end: LENGTH,
    };
    seq.set_loop(Some(whole), 0).map_err(why)?;

    let (to_audio, from_control) = ring::<Event>(EVENT_RING);
    let (orders_in, orders_out) = ring::<Order>(ORDER_RING);
    let shared = Arc::new(Shared::default());
    let drums = Arc::new(Loop::built_in(rate));
    let control = Control {
        rate,
        seq,
        song,
        plan: Plan::with_capacity(PLAN_EVENTS),
        sent: 0,
        caught_up: false,
        to_audio,
        orders: orders_in,
        loops: vec![Arc::clone(&drums)],
        shared: Arc::clone(&shared),
    };
    let fade = FADE_MS / 1000.0;
    let mut rig = Rig {
        rate: f64::from(rate),
        voice: Voice::new(rate),
        stretch: Stretch::new(rate),
        drums,
        place: Place {
            from: 0,
            beats: 0.0,
            ramp: Ramp::Step,
        },
        playing: false,
        running: false,
        begin: true,
        turned: false,
        levels: [1.0; 2],
        gains: [Glide::new(rate, fade, 1.0), Glide::new(rate, fade, 1.0)],
        open: Glide::new(rate, fade, 0.0),
        orders: orders_out,
        waiting: None,
        left: vec![0.0; block as usize],
        right: vec![0.0; block as usize],
        off_ms: 0.0,
        jumps: 0,
        trouble: 0,
    };
    rig.fit();
    let audio = Audio {
        from_control,
        waiting: None,
        player: Player::new(PlayerCaps {
            queued_events: EVENT_RING,
            held_notes: 8,
            lanes: 2,
        }),
        rig,
        limiter: Limiter::new(rate, 2, LimiterConfig::SAFETY).map_err(why)?,
        frame: 0,
        shared,
    };
    Ok((control, audio))
}
