//! The engine: a control side and an audio side, joined by queues that never lock.
//!
//! ```text
//!  control                               audio (the device's callback)
//!  ───────                               ─────────────────────────────
//!  Control ──── orders ──── ring ───►  Audio ──► Stretch ──► Gain ──► device
//!          ◄─── where it is ─ ring ───
//! ```
//!
//! `cantrips`' [`Stretch`] plays the song at a speed and a pitch, repeats a part of it and joins its end to its beginning.
//! The engine adds what a person practising needs: it notices each new round, and makes the next one faster.
//!
//! The audio side works in steps of [`STEP`] frames, however large the device's blocks are. So the same orders give the
//! same samples on every device. It never allocates, frees, locks or waits.

use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc;

use aethergate::{Granted, Io, Offline, Process};
use cantrips::gain::{Gain, GainConfig, MIN_DB};
use cantrips::sampler::Source;
use cantrips::stretch::Stretch;
use runecraft_core::handoff::{Consumer, Producer, ring};

use crate::song::Song;

/// The audio side works in steps of this many frames.
pub const STEP: usize = 64;
/// Orders that can wait for the next step.
const ORDERS: usize = 64;
/// Reports that can wait to be read.
const REPORTS: usize = 256;
/// Reports a second while it plays. In between, whoever shows the place reckons it from the speed.
const REPORTS_A_SECOND: usize = 20;
/// The shortest part that is repeated is a fiftieth of a second.
const PARTS_A_SECOND: usize = 50;
/// The slowest speed. `Stretch` is tested down to this one.
pub const SLOWEST: f64 = 0.5;
/// The most semitones up or down.
pub const MOST_SEMITONES: i32 = 12;
/// How long Play and Pause fade.
pub const FADE_MS: f32 = 5.0;

/// What the control side asks for. It happens at the start of the next step.
#[derive(Debug)]
enum Order {
    Song(Arc<Song>),
    Play,
    Pause,
    Seek(usize),
    Speed(f64),
    Pitch(f64),
    Part(Option<(usize, usize)>),
    Training(Training),
}

/// Getting faster: each round adds `step` to the speed until it is `goal`.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Training {
    /// What is added, as a part of the song's own speed: 0.05 is five percent. 0 for none.
    pub step: f64,
    /// Where it ends.
    pub goal: f64,
}

/// Whether it plays.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Now {
    /// It plays from here on.
    Playing,
    /// It stands here.
    Paused,
    /// The song is over.
    Ended,
}

/// From this output frame on, this is what is heard.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Report {
    /// The output frame, counted from the first one the engine rendered.
    pub frame: u64,
    /// The place in the song, in its frames.
    pub at: f64,
    /// How fast it goes on from there. 1 is the song's own speed.
    pub speed: f64,
    /// How many times the part has begun again.
    pub round: u32,
    /// Whether it plays.
    pub now: Now,
}

#[derive(Debug, Default)]
struct Shared {
    frames: AtomicU64,
    unread: AtomicU64,
}

/// The control side. Use it from one thread at a time.
pub struct Control {
    rate: u32,
    orders: Producer<Order>,
    reports: Consumer<Report>,
    /// The song, and those before it that the audio side may still hold. One handle of each stays here, so that no
    /// memory is freed on the audio thread.
    songs: Vec<Arc<Song>>,
    shared: Arc<Shared>,
}

impl Control {
    /// The sample rate the device granted.
    pub fn rate(&self) -> u32 {
        self.rate
    }

    /// Frames the audio side has rendered.
    pub fn now(&self) -> u64 {
        self.shared.frames.load(Ordering::Acquire)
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

    /// Take this song, and stand at its beginning. It must have the device's sample rate: this app changes the speed of
    /// a song and nothing else. A song that somebody else holds too is not copied.
    pub fn set_song(&mut self, song: impl Into<Arc<Song>>) -> Result<(), String> {
        let song = song.into();
        if song.hertz() != self.rate {
            return Err(format!(
                "the song is at {} Hz and the device at {} Hz",
                song.hertz(),
                self.rate
            ));
        }
        self.songs.retain(|song| Arc::strong_count(song) > 1);
        self.songs.push(Arc::clone(&song));
        self.order(Order::Song(song))
    }

    /// Play on from where it stands. After the end, from the beginning.
    pub fn play(&mut self) -> Result<(), String> {
        self.order(Order::Play)
    }

    /// Stand still.
    pub fn pause(&mut self) -> Result<(), String> {
        self.order(Order::Pause)
    }

    /// Go to a frame of the song, playing or not.
    pub fn seek(&mut self, at: usize) -> Result<(), String> {
        self.order(Order::Seek(at))
    }

    /// Play this much slower: 0.7 is seven tenths of the song's own speed. From a half to 1. The pitch stays.
    pub fn set_speed(&mut self, speed: f64) -> Result<(), String> {
        if !(SLOWEST..=1.0).contains(&speed) {
            return Err(format!("the speed must be from {SLOWEST} to 1"));
        }
        self.order(Order::Speed(speed))
    }

    /// Play this many semitones higher, or lower. An octave at most. The speed stays.
    pub fn set_pitch(&mut self, semitones: i32) -> Result<(), String> {
        if !(-MOST_SEMITONES..=MOST_SEMITONES).contains(&semitones) {
            return Err(format!(
                "the pitch must be from -{MOST_SEMITONES} to {MOST_SEMITONES} semitones"
            ));
        }
        self.order(Order::Pitch(ratio(semitones)))
    }

    /// Repeat from one frame up to another, or play on to the end. The rounds are counted afresh.
    pub fn set_part(&mut self, part: Option<(usize, usize)>) -> Result<(), String> {
        self.order(Order::Part(part))
    }

    /// Get faster each time the part begins again.
    pub fn set_training(&mut self, training: Training) -> Result<(), String> {
        if !(0.0..=1.0).contains(&training.step) || !(SLOWEST..=1.0).contains(&training.goal) {
            return Err(format!(
                "a step is from 0 to 1, and a goal from {SLOWEST} to 1"
            ));
        }
        self.order(Order::Training(training))
    }

    /// The next report the audio side has made, in order.
    pub fn report(&mut self) -> Option<Report> {
        self.reports.pop()
    }
}

/// How much faster a wave goes that is so many semitones higher. Twelve of them are an octave, exactly twice.
pub fn ratio(semitones: i32) -> f64 {
    const HALF_STEP: f64 = 1.059_463_094_359_295_3;
    let up = (0..semitones.unsigned_abs() % 12).fold(1.0, |ratio, _| ratio * HALF_STEP);
    let up = (0..semitones.unsigned_abs() / 12).fold(up, |ratio, _| 2.0 * ratio);
    if semitones < 0 { 1.0 / up } else { up }
}

/// How the end of the part is joined to its beginning.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Join {
    /// As the app does it.
    Smooth,
    /// Cut off, for the self-test: it has to notice this.
    Cut,
}

/// The audio side: everything the callback touches.
struct Audio {
    orders: Consumer<Order>,
    reports: Producer<Report>,
    song: Option<Arc<Song>>,
    stretch: Stretch,
    fade: Gain,
    part: Option<(usize, usize)>,
    training: Training,
    join: Join,
    now: Now,
    /// It plays, but only until the fade is over.
    halting: bool,
    round: u32,
    /// The place after the last step. A place before it means that a new round has begun.
    last: f64,
    /// The step that is being handed out, and how much of it has been.
    step: [[f32; STEP]; 2],
    used: usize,
    /// The output frame of the next step, and the one of the last report.
    frame: u64,
    reported: u64,
    every: u64,
    shared: Arc<Shared>,
}

impl Audio {
    fn length(&self) -> usize {
        self.song.as_ref().map_or(0, |song| song.frames())
    }

    fn tell(&mut self) {
        let report = Report {
            frame: self.frame,
            at: self.last,
            speed: self.stretch.speed(),
            round: self.round,
            now: self.now,
        };
        self.reported = self.frame;
        if self.reports.push(report).is_err() {
            self.shared.unread.fetch_add(1, Ordering::Relaxed);
        }
    }

    /// Go to a place and stay as it is: playing or not.
    fn go(&mut self, at: usize) {
        let at = at.min(self.length().saturating_sub(1));
        if self.now == Now::Playing {
            self.stretch.seek(at);
        } else {
            self.stretch.start_at(at);
            self.now = Now::Paused;
        }
        self.last = at as f64;
    }

    fn obey(&mut self, order: Order) {
        match order {
            Order::Song(song) => {
                self.song = Some(song);
                self.now = Now::Paused;
                self.halting = false;
                self.fade.set_level_db(MIN_DB);
                (self.part, self.round) = (None, 0);
                self.stretch.set_loop(None);
                self.go(0);
            }
            Order::Play => {
                if self.length() == 0 {
                    return;
                }
                if self.now == Now::Ended {
                    self.now = Now::Paused;
                    self.go(self.part.map_or(0, |(from, _)| from));
                    self.round = 0;
                }
                self.now = Now::Playing;
                self.halting = false;
                self.fade.set_level_db(0.0);
            }
            Order::Pause => {
                self.halting = self.now == Now::Playing;
                self.fade.set_level_db(MIN_DB);
            }
            Order::Seek(at) => self.go(at),
            Order::Speed(speed) => self.stretch.set_speed(speed),
            Order::Pitch(ratio) => self.stretch.set_pitch(ratio),
            Order::Part(part) => {
                let shortest = self
                    .song
                    .as_ref()
                    .map_or(1, |s| s.hertz() as usize / PARTS_A_SECOND);
                self.part = part
                    .map(|(from, to)| (from, to.min(self.length())))
                    .filter(|(from, to)| from.saturating_add(shortest) <= *to);
                self.round = 0;
                self.stretch.set_loop(match self.join {
                    Join::Smooth => self.part,
                    Join::Cut => None,
                });
                if let Some((from, to)) = self.part
                    && self.last >= to as f64
                {
                    self.go(from);
                }
            }
            Order::Training(training) => self.training = training,
        }
        self.tell();
    }

    /// The part has begun again. The new speed holds from the next piece on, a few hundredths of a second into it.
    fn next_round(&mut self) {
        self.round = self.round.saturating_add(1);
        let Training { step, goal } = self.training;
        let speed = self.stretch.speed();
        if step > 0.0 && speed < goal {
            // Rounded to a thousandth, so that seven steps of 5 % are 35 % and no hair less.
            let next = ((speed + step) * 1000.0).round() / 1000.0;
            self.stretch.set_speed(next.min(goal));
        }
    }

    /// Render the next step.
    fn next_step(&mut self) {
        while let Some(order) = self.orders.pop() {
            self.obey(order);
        }
        let [left, right] = &mut self.step;
        let Some(song) = self.song.as_ref().filter(|_| self.now == Now::Playing) else {
            left.fill(0.0);
            right.fill(0.0);
            // The fade goes on over the silence, so that Play begins from nothing.
            let _ = self.fade.process(&mut [&mut left[..], &mut right[..]]);
            self.frame += STEP as u64;
            return;
        };
        let filled = self
            .stretch
            .process(song, &mut [&mut left[..], &mut right[..]]);
        // It cannot fail: two channels of one length.
        let _ = self.fade.process(&mut [&mut left[..], &mut right[..]]);
        self.frame += STEP as u64;

        let mut at = self.stretch.position();
        let mut news = self.frame >= self.reported + self.every;
        if self.join == Join::Cut
            && let Some((from, to)) = self.part
            && at >= to as f64
        {
            self.stretch.start_at(from);
            at = from as f64;
        }
        if at < self.last {
            self.next_round();
            news = true;
        }
        self.last = at;
        if filled < STEP {
            (self.now, news) = (Now::Ended, true);
            self.fade.set_level_db(MIN_DB);
        } else if self.halting && !self.fade.is_moving() {
            (self.now, news) = (Now::Paused, true);
            self.halting = false;
        }
        if self.now != Now::Playing {
            // The next Play begins with nothing left over from here.
            self.stretch.start_at(self.last as usize);
        }
        if news {
            self.tell();
        }
    }

    /// Fill `out` (interleaved, `channels` wide).
    fn fill(&mut self, out: &mut [f32], channels: usize) {
        for frame in out.chunks_exact_mut(channels) {
            if self.used == STEP {
                self.next_step();
                self.used = 0;
            }
            let (l, r) = (self.step[0][self.used], self.step[1][self.used]);
            self.used += 1;
            match frame {
                [one] => *one = 0.5 * (l + r),
                [one, two, rest @ ..] => {
                    (*one, *two) = (l, r);
                    rest.fill(0.0);
                }
                [] => {}
            }
        }
        self.shared.frames.store(self.frame, Ordering::Release);
    }
}

/// The [`Process`] given to the device. It builds the engine when the grant is known.
struct Deferred {
    join: Join,
    ready: mpsc::Sender<Result<Control, String>>,
    audio: Option<Audio>,
}

impl Process for Deferred {
    fn prepare(&mut self, granted: &Granted) {
        // The opening thread, not the audio thread: allocating is fine here.
        let built = build(granted.rate, self.join).map(|(control, audio)| {
            self.audio = Some(audio);
            control
        });
        let _ = self.ready.send(built);
    }

    fn process(&mut self, io: &mut Io<'_>) {
        match self.audio.as_mut() {
            Some(audio) => audio.fill(io.output, io.channels.max(1)),
            None => io.output.fill(0.0),
        }
    }
}

/// What [`deferred`] answers once the device has granted a rate.
pub type Ready = mpsc::Receiver<Result<Control, String>>;

/// A process to open a device with, and the channel the [`Control`] arrives on.
pub fn deferred(join: Join) -> (Box<dyn Process>, Ready) {
    let (ready, arrives) = mpsc::channel();
    let process = Deferred {
        join,
        ready,
        audio: None,
    };
    (Box::new(process), arrives)
}

/// The engine with no device: `aethergate`'s offline renderer runs the same callback on the caller's thread. The output is
/// stereo, interleaved.
pub fn offline(rate: u32, max_frames: u32, join: Join) -> Result<(Offline, Control), String> {
    let (process, arrives) = deferred(join);
    let renderer = Offline::new(rate, 2, max_frames, process);
    let control = arrives
        .try_recv()
        .map_err(|_| "the engine was not prepared".to_string())??;
    Ok((renderer, control))
}

fn build(rate: u32, join: Join) -> Result<(Control, Audio), String> {
    let (order, orders) = ring::<Order>(ORDERS);
    let (report, reports) = ring::<Report>(REPORTS);
    let shared = Arc::new(Shared::default());
    let config = GainConfig {
        level_db: MIN_DB,
        glide_ms: FADE_MS,
    };
    let mut fade = Gain::new(rate, 2, config).map_err(|e| e.to_string())?;
    // A gain that has run once glides. Before that it would jump to its first level.
    let _ = fade.process(&mut [&mut [0.0], &mut [0.0]]);
    let control = Control {
        rate,
        orders: order,
        reports,
        songs: Vec::new(),
        shared: Arc::clone(&shared),
    };
    let audio = Audio {
        orders,
        reports: report,
        song: None,
        stretch: Stretch::new(rate),
        fade,
        part: None,
        training: Training::default(),
        join,
        now: Now::Paused,
        halting: false,
        round: 0,
        last: 0.0,
        step: [[0.0; STEP]; 2],
        used: STEP,
        frame: 0,
        reported: 0,
        every: u64::from(rate) / REPORTS_A_SECOND as u64,
        shared,
    };
    Ok((control, audio))
}
