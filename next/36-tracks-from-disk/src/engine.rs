//! The audio side: all tracks in step, and all of them in step after a jump.
//!
//! ```text
//!  the disk's thread             the device's callback                         control
//!  ─────────────────             ─────────────────────                         ───────
//!  Feeder ─ two seconds ─► Reader ─┐
//!  Feeder ─ two seconds ─► Reader ─┼─► sum ─► fall and rise ─► device
//!  Feeder ─ two seconds ─► Reader ─┘                ▲ ◄──── orders ─── ring ─── Control
//! ```
//!
//! **A jump** goes like this. Every track is asked to prepare the new place, and the old one plays on. When all have it, the
//! sound falls in 5 ms, every reader goes to the new place in one step, and the sound rises again. It rises before the place
//! that was asked for, so that a note there keeps its attack. If a track is not ready within a second the others do not wait
//! any longer: it comes in by itself, where it should be by then.
//!
//! The audio side works in steps of [`STEP`] frames, however large the device's blocks are. It never allocates, frees, locks,
//! waits or reads a file.

use std::sync::Arc;
use std::sync::atomic::{AtomicU32, AtomicU64, Ordering};

use aethergate::{Granted, Io, Offline, Process};
use cantrips::join::Join;
use runecraft_core::handoff::{Consumer, Producer, ring};
use scriptorium_codec::Source;
use scriptorium_stream::{FileFrames, Place, Reader, State as Hears};

use crate::feeding::Feeding;
use crate::track::{MOST_TRACKS, Track};

/// The audio side works in steps of this many frames.
pub const STEP: usize = 64;
/// Orders that can wait for the next step.
const ORDERS: usize = 64;
/// Reports that can wait to be read.
const REPORTS: usize = 256;
/// Reports a second while it plays.
const REPORTS_A_SECOND: u32 = 20;

#[derive(Clone, Copy, Debug)]
enum Order {
    Play(bool),
    Jump(u64),
    Mute(usize, bool),
}

/// From this output frame on, this is what is heard.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Report {
    /// The output frame, counted from the first one the engine rendered.
    pub frame: u64,
    /// The place in the song. It is negative in the moment before its first frame.
    pub at: i64,
    /// Whether it plays.
    pub plays: bool,
}

#[derive(Debug, Default)]
struct Shared {
    /// The rate the device granted, 0 before that.
    granted: AtomicU32,
    unread: AtomicU64,
    /// For each track the frames that were due and not heard, because the disk was late.
    late: [AtomicU64; MOST_TRACKS],
    /// For each track how much of it is there already, in thousandths of a second.
    ahead: [AtomicU32; MOST_TRACKS],
}

/// The control side. Use it from one thread at a time.
pub struct Control {
    rate: u32,
    frames: u64,
    tracks: usize,
    edge: usize,
    orders: Producer<Order>,
    reports: Consumer<Report>,
    shared: Arc<Shared>,
}

impl Control {
    /// The tracks' sample rate.
    pub fn rate(&self) -> u32 {
        self.rate
    }

    /// The length of the longest track.
    pub fn frames(&self) -> u64 {
        self.frames
    }

    /// How many tracks there are.
    pub fn tracks(&self) -> usize {
        self.tracks
    }

    /// For how many frames the sound rises before a place, and falls.
    pub fn edge(&self) -> usize {
        self.edge
    }

    /// The rate that the device granted, once it has. If it is not the tracks' own, the player stays silent.
    pub fn granted(&self) -> Option<u32> {
        Some(self.shared.granted.load(Ordering::Acquire)).filter(|rate| *rate > 0)
    }

    /// How many frames of a track were due and not heard, because the disk was late.
    pub fn late(&self, track: usize) -> u64 {
        let late = self.shared.late.get(track);
        late.map_or(0, |late| late.load(Ordering::Relaxed))
    }

    /// How many seconds of a track are there already.
    pub fn ahead(&self, track: usize) -> f64 {
        let ahead = self.shared.ahead.get(track);
        ahead.map_or(0.0, |ahead| {
            f64::from(ahead.load(Ordering::Relaxed)) / 1_000.0
        })
    }

    /// Reports that found the queue full because nobody read them. It should stay 0.
    pub fn unread(&self) -> u64 {
        self.shared.unread.load(Ordering::Relaxed)
    }

    fn order(&mut self, order: Order) -> Result<(), String> {
        self.orders
            .push(order)
            .map_err(|_| "too many orders at once".into())
    }

    /// Play on from where it stands.
    pub fn play(&mut self) -> Result<(), String> {
        self.order(Order::Play(true))
    }

    /// Stand still.
    pub fn stop(&mut self) -> Result<(), String> {
        self.order(Order::Play(false))
    }

    /// Go to a frame of the song, playing or not.
    pub fn jump(&mut self, to: u64) -> Result<(), String> {
        if to >= self.frames {
            let seconds = self.frames as f64 / f64::from(self.rate);
            return Err(format!("the song is over after {seconds:.3} seconds"));
        }
        self.order(Order::Jump(to))
    }

    /// Hear a track, or do not. It keeps its place.
    pub fn mute(&mut self, track: usize, muted: bool) -> Result<(), String> {
        if track >= self.tracks {
            return Err(format!("there are {} tracks", self.tracks));
        }
        self.order(Order::Mute(track, muted))
    }

    /// The next report the audio side has made, in order.
    pub fn report(&mut self) -> Option<Report> {
        self.reports.pop()
    }
}

/// A track on the audio side.
struct Line {
    reader: Reader,
    frames: u64,
    muted: bool,
    /// Its level now. A mute takes a few milliseconds.
    level: f32,
    /// It is at the place of the jump already, and waits there for the others.
    ahead: bool,
}

impl Line {
    /// A place in this track. Behind its end it is the end.
    fn place(&self, at: u64) -> Place {
        Place {
            frame: at.min(self.frames),
            looped: None,
        }
    }

    /// Ask for a place, while the old one plays on.
    fn prepare(&mut self, at: u64) {
        let place = self.place(at);
        // A track that is not heard has nothing to play on: its file could not be read, or the disk was too late for the jump
        // before this one. Its reader still waits for that place, and until it has it, it prepares no other. So it goes there now.
        self.ahead |= matches!(self.reader.state(), Hears::Loading | Hears::Failed(_));
        // No place is behind the track's end, so none is refused.
        let _ = match self.ahead {
            true => self.reader.seek(place).map(|_| ()),
            false => self.reader.prepare(place),
        };
    }

    /// Whether it has the first samples of the place that was asked for, or there are none.
    fn is_prepared(&self, at: u64) -> bool {
        let place = self.place(at);
        place.frame == self.frames
            || match self.ahead {
                true => self.reader.is_ready(),
                false => self.reader.is_prepared(place),
            }
    }

    /// Be there with the next frame that is read.
    fn land(&mut self, at: u64) {
        let place = self.place(at);
        if !(self.ahead && self.reader.position() == place.frame) {
            // It has been silent, or stands: nothing of the old sound may follow.
            self.reader.paused();
            let _ = self.reader.seek(place);
        }
        self.ahead = false;
    }

    /// Add the next frames to the sum. `slope` is how fast its level can change.
    fn add(&mut self, sum: &mut [[f32; STEP]; 2], from: usize, slope: f32) {
        let mut own = [[0.0; STEP]; 2];
        let mono = self.reader.info().channels == 1;
        let [left, right] = &mut own;
        if mono {
            self.reader.read(&mut [&mut left[from..]]);
            *right = *left;
        } else {
            self.reader
                .read(&mut [&mut left[from..], &mut right[from..]]);
        }
        let wanted = if self.muted { 0.0 } else { 1.0 };
        for n in from..STEP {
            if self.level != wanted {
                let way = (wanted - self.level).clamp(-slope, slope);
                self.level += way;
            }
            for (sum, own) in sum.iter_mut().zip(&own) {
                sum[n] += own[n] * self.level;
            }
        }
    }
}

/// How the sound goes and comes. The numbers are the frames that are left of it, whole steps.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Edge {
    None,
    Falls(usize, Then),
    Rises(usize),
}

/// What happens when it has gone.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Then {
    Stand,
    Land(u64),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum State {
    Stands,
    /// Play was asked for, and the first samples are not there yet. For so many frames until now.
    Waits(u64),
    Plays,
}

/// A place that all tracks prepare, and for how many frames they have.
#[derive(Clone, Copy, Debug)]
struct Jump {
    to: u64,
    waited: u64,
}

/// The audio side: everything the callback touches.
struct Audio {
    rate: u32,
    orders: Consumer<Order>,
    reports: Producer<Report>,
    lines: Vec<Line>,
    length: u64,
    /// The next frame of the song, and how many silent ones come before it.
    at: u64,
    before: usize,
    state: State,
    edge: Edge,
    jump: Option<Jump>,
    /// Whether it should play. The state follows.
    wanted: bool,
    join: Join,
    slope: f32,
    /// How long tracks wait for each other, in frames.
    patience: u64,
    /// The step that is being handed out, and how much of it has been.
    step: [[f32; STEP]; 2],
    used: usize,
    /// The output frame of the next step, and the one of the last report.
    frame: u64,
    reported: u64,
    /// When it last looked how much of each track is there.
    looked: u64,
    every: u64,
    shared: Arc<Shared>,
}

impl Audio {
    fn obey(&mut self, order: Order) {
        match order {
            Order::Play(wanted) => self.wanted = wanted,
            Order::Mute(track, muted) => {
                if let Some(line) = self.lines.get_mut(track) {
                    line.muted = muted;
                }
            }
            Order::Jump(to) if self.state == State::Plays => {
                self.jump = Some(Jump { to, waited: 0 });
                // While the sound falls for the jump before this one, its place must stay prepared.
                if !matches!(self.edge, Edge::Falls(..)) {
                    self.prepare();
                }
            }
            Order::Jump(to) => {
                self.land(to);
                if let State::Waits(waited) = &mut self.state {
                    *waited = 0;
                }
                self.tell();
            }
        }
    }

    /// Where the readers go for a jump: a little before it, so that the sound has risen when it is there.
    fn before(&self, to: u64) -> u64 {
        to.saturating_sub(self.join.frames() as u64)
    }

    /// Ask for the place of the jump, while the old one plays on.
    fn prepare(&mut self) {
        let Some(jump) = self.jump else { return };
        let place = self.before(jump.to);
        for line in &mut self.lines {
            line.prepare(place);
        }
    }

    /// Whether every track has the first samples of this place, or has none there.
    fn prepared(&self, place: u64) -> bool {
        self.lines.iter().all(|line| line.is_prepared(place))
    }

    /// Whether every track can go on from where it is.
    fn ready(&self) -> bool {
        let mut lines = self.lines.iter();
        lines.all(|line| self.at >= line.frames || line.reader.is_ready())
    }

    /// Take all readers to a place at once. A prepared one starts there exactly.
    fn land(&mut self, to: u64) {
        let place = self.before(to);
        for line in &mut self.lines {
            line.land(place);
        }
        self.at = place;
        self.before = self.join.frames() - (to - place) as usize;
    }

    fn tell(&mut self) {
        let report = Report {
            frame: self.frame,
            at: self.at as i64 - self.before as i64,
            plays: self.state == State::Plays,
        };
        self.reported = self.frame;
        if self.reports.push(report).is_err() {
            self.shared.unread.fetch_add(1, Ordering::Relaxed);
        }
    }

    /// What has to begin or end before the next step.
    fn decide(&mut self) {
        // The sound has gone. Now is the time for what it went for.
        if let Edge::Falls(0, then) = self.edge {
            self.edge = Edge::Rises(self.join.frames());
            match then {
                Then::Land(to) => {
                    self.land(to);
                    // Another jump was asked for meanwhile.
                    self.prepare();
                }
                Then::Stand => {
                    self.state = State::Stands;
                    if let Some(jump) = self.jump.take() {
                        self.land(jump.to);
                    }
                }
            }
            self.tell();
        }
        if self.edge == Edge::Rises(0) {
            self.edge = Edge::None;
        }
        match self.state {
            State::Stands if self.wanted => self.state = State::Waits(0),
            State::Waits(_) if !self.wanted => self.state = State::Stands,
            State::Plays if self.at >= self.length => {
                // The song is over. The next Play begins it again.
                (self.state, self.wanted, self.jump) = (State::Stands, false, None);
                self.land(0);
                self.edge = Edge::Rises(self.join.frames());
                self.tell();
            }
            _ => {}
        }
        if let State::Waits(waited) = self.state {
            if self.ready() || waited >= self.patience {
                self.state = State::Plays;
                self.tell();
            } else {
                self.state = State::Waits(waited + STEP as u64);
            }
        }
        if self.state != State::Plays || matches!(self.edge, Edge::Falls(..)) {
            return;
        }
        let place = self.jump.map(|jump| self.before(jump.to));
        let together = place.is_some_and(|place| self.prepared(place));
        let then = match &mut self.jump {
            _ if !self.wanted => Then::Stand,
            Some(jump) if together || jump.waited >= self.patience => {
                let to = jump.to;
                self.jump = None;
                Then::Land(to)
            }
            Some(jump) => {
                jump.waited += STEP as u64;
                return;
            }
            None => return,
        };
        // If it still rises, it falls from where it is.
        let left = match self.edge {
            Edge::Rises(left) => self.join.frames() - left,
            _ => self.join.frames(),
        };
        self.edge = Edge::Falls(left, then);
        if left == 0 {
            self.decide();
        }
    }

    /// Render the next step.
    fn next_step(&mut self) {
        while let Some(order) = self.orders.pop() {
            self.obey(order);
        }
        self.decide();
        self.step = [[0.0; STEP]; 2];
        if self.state == State::Plays {
            let from = self.before.min(STEP);
            self.before -= from;
            if from < STEP {
                for (line, late) in self.lines.iter_mut().zip(&self.shared.late) {
                    if line.ahead {
                        continue;
                    }
                    line.add(&mut self.step, from, self.slope);
                    let counters = line.reader.counters();
                    late.store(
                        counters.late_frames + counters.loading_frames,
                        Ordering::Relaxed,
                    );
                }
                self.at += (STEP - from) as u64;
            }
            for n in 0..STEP {
                let gain = match self.edge {
                    Edge::None => break,
                    Edge::Rises(left) => self.join.gain((left - n) as i64),
                    Edge::Falls(left, _) => 1.0 - self.join.gain((left - n) as i64),
                };
                self.step[0][n] *= gain;
                self.step[1][n] *= gain;
            }
            if let Edge::Rises(left) | Edge::Falls(left, _) = &mut self.edge {
                *left -= STEP;
            }
        }
        self.frame += STEP as u64;
        if self.frame >= self.looked + self.every {
            // While it stands too: that is when the first two seconds come.
            self.looked = self.frame;
            for (line, ahead) in self.lines.iter().zip(&self.shared.ahead) {
                let ms = line.reader.buffered() * 1_000.0;
                ahead.store(ms as u32, Ordering::Relaxed);
            }
        }
        if self.state == State::Plays && self.frame >= self.reported + self.every {
            self.tell();
        }
    }

    /// Fill `out` (interleaved, `channels` wide): left and right, and silence on any others.
    fn fill(&mut self, out: &mut [f32], channels: usize) {
        for frame in out.chunks_exact_mut(channels) {
            if self.used == STEP {
                self.next_step();
                self.used = 0;
            }
            let [left, right] = self.step.map(|side| side[self.used]);
            frame.fill(0.0);
            match frame {
                [one] => *one = 0.5 * (left + right),
                [first, second, ..] => (*first, *second) = (left, right),
                [] => {}
            }
            self.used += 1;
        }
    }
}

impl Process for Audio {
    fn prepare(&mut self, granted: &Granted) {
        self.shared.granted.store(granted.rate, Ordering::Release);
    }

    fn process(&mut self, io: &mut Io<'_>) {
        if self.shared.granted.load(Ordering::Relaxed) == self.rate {
            self.fill(io.output, io.channels.max(1));
        } else {
            io.output.fill(0.0);
        }
    }
}

/// What [`player`] makes: the process for the device, the control side, and the feeders for the disk's thread.
pub type Parts<B> = (Box<dyn Process>, Control, Feeding<FileFrames<B>>);

/// A player for these tracks. They must have one sample rate, and the device must have it too.
pub fn player<B: Source>(tracks: Vec<Track<B>>) -> Result<Parts<B>, String> {
    if tracks.len() > MOST_TRACKS {
        let count = tracks.len();
        return Err(format!(
            "{count} tracks, and at most {MOST_TRACKS} can be played"
        ));
    }
    let rate = tracks.first().ok_or("no tracks")?.rate;
    if let Some(other) = tracks.iter().find(|track| track.rate != rate) {
        return Err(format!(
            "{} is at {} Hz and {} at {rate} Hz: they must be alike",
            other.name, other.rate, tracks[0].name
        ));
    }
    let length = tracks.iter().map(|track| track.frames).max().unwrap_or(0);
    if length == 0 {
        return Err("there is no sound in the tracks".into());
    }
    // 5 ms, in whole steps.
    let join = Join::over((rate as usize / 200).next_multiple_of(STEP));
    let (order, orders) = ring::<Order>(ORDERS);
    let (report, reports) = ring::<Report>(REPORTS);
    let shared = Arc::new(Shared::default());
    let control = Control {
        rate,
        frames: length,
        tracks: tracks.len(),
        edge: join.frames(),
        orders: order,
        reports,
        shared: Arc::clone(&shared),
    };
    let (mut lines, mut feeders) = (Vec::new(), Vec::new());
    for track in tracks {
        lines.push(Line {
            reader: track.reader,
            frames: track.frames,
            muted: false,
            level: 1.0,
            ahead: false,
        });
        feeders.push((track.name, track.feeder));
    }
    let audio = Audio {
        rate,
        orders,
        reports: report,
        lines,
        length,
        at: 0,
        before: join.frames(),
        state: State::Stands,
        edge: Edge::Rises(join.frames()),
        jump: None,
        wanted: false,
        join,
        slope: 1.0 / join.frames() as f32,
        patience: rate.into(),
        step: [[0.0; STEP]; 2],
        used: STEP,
        frame: 0,
        reported: 0,
        looked: 0,
        every: u64::from(rate / REPORTS_A_SECOND),
        shared,
    };
    Ok((Box::new(audio), control, Feeding::new(feeders)))
}

/// The player with no device: `aethergate`'s offline renderer runs the same callback on the caller's thread. The output is
/// two channels.
pub fn offline<B: Source>(
    tracks: Vec<Track<B>>,
    max_frames: u32,
) -> Result<(Offline, Control, Feeding<FileFrames<B>>), String> {
    let (process, control, feeding) = player(tracks)?;
    let renderer = Offline::new(control.rate(), 2, max_frames, process);
    Ok((renderer, control, feeding))
}
