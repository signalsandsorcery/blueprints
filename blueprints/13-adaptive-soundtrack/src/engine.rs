//! The engine: a control side that decides, and an audio side that sounds.
//!
//! ```text
//!  control                                             audio (the device's callback)
//!  ───────                                             ─────────────────────────────
//!  wish ─► Score (the director) ─► cues with frames ─► mixer ─► device
//!     ▲                                                  │
//!     └─────────────── frames rendered so far ◄──────────┘
//! ```
//!
//! [`Control::tick`] looks a little ahead of what is heard, about a tenth of a second, and sends everything that will
//! happen until then. Each cue carries its frame, so it does not matter when exactly the control side runs, as long as it
//! runs often enough. The audio side never allocates, frees, locks or waits.

use std::collections::VecDeque;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::mpsc;

use aethergate::{Granted, Io, Offline, Process};
use leyline::{Change, NodeId, Time, When};
use wayfinder::{DirectorAction, SegmentRef};

use crate::graph::{self, Part};
use crate::mix::{Cue, Dial, Out, Turn};
use crate::plain::{self, What};
use crate::plan::{self, Plan};
use crate::score::{Leaving, Score};
use crate::song::{Song, Sound};

/// How far ahead the control side decides, in seconds, beyond two blocks and what the way out is late.
const AHEAD: f64 = 0.06;
/// Play and pause fade for this long, in seconds.
const FADE: f64 = 0.01;
/// The smallest and largest block the engine sizes itself for. A larger callback is rendered in pieces.
const MIN_BLOCK: u32 = 64;
const MAX_BLOCK: u32 = 8192;

/// Which mixer does the work. They sound the same: the self-test compares them.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mixer {
    /// The parts as a `leyline-audio-graph`.
    Graph,
    /// The same parts, called by hand.
    Plain,
}

#[derive(Debug, Default)]
struct Shared {
    /// Frames of music rendered. It stands still while the music pauses.
    music: AtomicU64,
    /// Frames given to the device.
    all: AtomicU64,
    running: AtomicBool,
}

/// What is heard from a frame on.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Report {
    /// The frame, counted from the first one given to the device.
    pub frame: u64,
    /// Whether the music plays.
    pub playing: bool,
    /// The place, or the one the bridge leads to.
    pub place: usize,
    /// Whether it is the bridge to that place.
    pub bridge: bool,
    /// The frame on which this round of the place, or the bridge, began.
    pub since: u64,
    /// The change that will come, and its frame.
    pub leaving: Option<(usize, u64)>,
}

/// Something that begins on a frame of the music.
#[derive(Clone, Copy, Debug)]
struct Begin {
    at: u64,
    place: usize,
    bridge: bool,
}

enum Desk {
    Graph(Box<leyline::Control<Part>>),
    Plain(plain::Control),
}

impl Desk {
    /// Tell a node something that is to be heard on frame `at`.
    fn tell(&mut self, node: u32, at: u64, what: What) -> bool {
        match self {
            Desk::Graph(graph) => {
                let (node, at) = (NodeId(u128::from(node)), Time::Heard(at));
                match what {
                    What::Cue(cue) => graph.send(node, 0, cue, at).is_ok(),
                    What::Turn(to, frames) => {
                        let change = Change::Ramp {
                            to: f64::from(to),
                            frames,
                        };
                        graph.set_param(node, 0, change, at).is_ok()
                    }
                }
            }
            Desk::Plain(plain) => plain.tell(node, at, what),
        }
    }
}

/// A song that has been given to the mixer.
struct Loaded {
    song: Song,
    score: Score,
    /// The frame of the mixer that is the music's frame 0.
    origin: u64,
    /// The note that each segment plays: the places first, then the bridges.
    notes: Vec<u64>,
    note: u64,
    /// What has been sent and is not heard yet.
    coming: VecDeque<Begin>,
    now: Begin,
}

/// The control side. Use it from one thread at a time.
pub struct Control {
    rate: u32,
    ahead: u64,
    late: u32,
    desk: Desk,
    loaded: Option<Loaded>,
    shared: Arc<Shared>,
    told: Option<Report>,
    trouble: u64,
}

impl Control {
    /// The sample rate the device granted.
    pub fn rate(&self) -> u32 {
        self.rate
    }

    /// Cues that did not reach the mixer, or reached it too late. It should stay 0.
    pub fn trouble(&self) -> u64 {
        let late = match &self.desk {
            Desk::Graph(graph) => {
                let delivery = graph.status().delivery;
                delivery.events_late + delivery.params_late + delivery.events_dropped_gone
            }
            Desk::Plain(_) => 0,
        };
        self.trouble + late
    }

    /// Give the mixer a song. An engine takes one.
    pub fn load(&mut self, song: Song, sounds: &[Arc<Sound>]) -> Result<(), String> {
        if self.loaded.is_some() {
            return Err("this engine has its song already".into());
        }
        let plan = Plan::new(&song, sounds, self.rate)?;
        let score = Score::new(
            self.rate,
            song.directions(self.rate, plan::layer, plan::air)?,
        );
        match &mut self.desk {
            Desk::Graph(graph) => {
                let description = graph::describe(plan, self.late);
                let published = graph.publish(description, When::Asap);
                published.map_err(|e| e.error.to_string())?;
            }
            Desk::Plain(plain) => {
                if !plain.load(plan) {
                    return Err("the mixer is busy".into());
                }
            }
        }
        self.loaded = Some(Loaded {
            notes: vec![0; song.places.len() + song.bridges.len()],
            now: Begin {
                at: 0,
                place: song.first,
                bridge: false,
            },
            song,
            score,
            origin: self.shared.music.load(Ordering::Acquire) + self.ahead,
            note: 0,
            coming: VecDeque::with_capacity(16),
        });
        Ok(())
    }

    /// Free what the graph has given back. [`Control::tick`] does not do it: in a browser that runs in the audio callback,
    /// where no memory may be freed. A press reaches the engine between two callbacks.
    fn collect(&mut self) {
        if let Desk::Graph(graph) = &mut self.desk {
            graph.collect();
        }
    }

    /// Play on, from the beginning at first.
    pub fn play(&mut self) {
        self.collect();
        self.shared.running.store(true, Ordering::Release);
    }

    /// Stand still. [`Control::play`] goes on where it stood.
    pub fn pause(&mut self) {
        self.collect();
        self.shared.running.store(false, Ordering::Release);
    }

    /// Wish for a place's music. It comes with the next bar, after a bridge. Until then another wish can take its place.
    pub fn go(&mut self, place: usize) -> bool {
        self.collect();
        self.loaded.as_mut().is_some_and(|l| l.score.wish(place))
    }

    /// How near the wolf is, from 0 to 1.
    pub fn danger(&mut self, value: f32) -> bool {
        self.loaded.as_mut().is_some_and(|l| l.score.danger(value))
    }

    /// Decide what happens in the next tenth of a second and send it. Call it at least 20 times a second.
    pub fn tick(&mut self) {
        let Some(loaded) = &mut self.loaded else {
            return;
        };
        let to = self.shared.music.load(Ordering::Acquire) + self.ahead;
        let Loaded {
            song,
            score,
            origin,
            notes,
            note,
            coming,
            ..
        } = loaded;
        let (desk, trouble) = (&mut self.desk, &mut self.trouble);
        let mut tell = |node, at, what| *trouble += u64::from(!desk.tell(node, at, what));
        score.advance(to.saturating_sub(*origin), |action| match *action {
            DirectorAction::StartSegment {
                segment,
                at_frame,
                source_offset_frames: from,
            } => {
                *note += 1;
                notes[number(song, segment)] = *note;
                let at = *origin + at_frame;
                let cue = Cue::Start { note: *note, from };
                for node in nodes(song, segment) {
                    tell(node, at, What::Cue(cue));
                }
                let (place, bridge) = match segment {
                    SegmentRef::Theme(id) => (id.0 as usize, false),
                    SegmentRef::Bridge(id) => (song.bridges[id.0 as usize].to, true),
                };
                coming.push_back(Begin { at, place, bridge });
            }
            DirectorAction::StopSegment {
                segment, at_frame, ..
            } => {
                let note = notes[number(song, segment)];
                for node in nodes(song, segment) {
                    tell(node, *origin + at_frame, What::Cue(Cue::Stop { note }));
                }
            }
            DirectorAction::SetMacroParam {
                target_node,
                value,
                at_frame,
                ramp_frames,
                ..
            } => {
                let turn = What::Turn(value, ramp_frames as u32);
                tell(target_node, *origin + at_frame, turn);
            }
            _ => {}
        });
    }

    /// What has changed for the listener since the last report, if anything. Ask after each [`Control::tick`].
    pub fn report(&mut self) -> Option<Report> {
        let loaded = self.loaded.as_mut()?;
        let music = self.shared.music.load(Ordering::Acquire);
        let all = self.shared.all.load(Ordering::Acquire);
        let playing = self.shared.running.load(Ordering::Acquire);
        if !playing && self.told.is_some_and(|told| told.playing) {
            // Where everything stood stays as it was told: nothing moves.
            self.told = self.told.map(|told| Report {
                frame: all,
                playing,
                ..told
            });
            return self.told;
        }
        if !playing || music < loaded.origin {
            return None;
        }
        let begun = loaded.coming.pop_front_if(|begin| begin.at <= music);
        if let Some(begin) = begun {
            loaded.now = begin;
        }
        // The device has had more frames than the music by all the pauses.
        let device = |frame: u64| frame + (all - music);
        // A change that has been sent is not a wish any more, but the listener does not hear it yet.
        let sent = loaded.coming.iter().find(|begin| begin.bridge);
        let wished = |Leaving { to, at }: Leaving| (to, loaded.origin + at);
        let leaving = sent
            .map(|begin| (begin.place, begin.at))
            .or(loaded.score.leaving().map(wished));
        let new = Report {
            frame: if begun.is_some() {
                device(loaded.now.at)
            } else {
                all
            },
            playing,
            place: loaded.now.place,
            bridge: loaded.now.bridge,
            since: device(loaded.now.at),
            leaving: leaving.map(|(to, at)| (to, device(at))),
        };
        let same = |told: Report| {
            Report {
                frame: new.frame,
                ..told
            } == new
        };
        if self.told.is_some_and(same) {
            return None;
        }
        self.told = Some(new);
        self.told
    }
}

/// The number of a segment: the places first, then the bridges.
fn number(song: &Song, segment: SegmentRef) -> usize {
    match segment {
        SegmentRef::Theme(id) => id.0 as usize,
        SegmentRef::Bridge(id) => song.places.len() + id.0 as usize,
    }
}

/// The nodes that play a segment.
fn nodes(song: &Song, segment: SegmentRef) -> impl Iterator<Item = u32> + use<> {
    let (layers, node): (usize, fn(usize, usize) -> u32) = match segment {
        SegmentRef::Theme(id) => (song.places[id.0 as usize].layers.len(), plan::layer),
        SegmentRef::Bridge(_) => (1, |bridge, _| plan::bridge(bridge)),
    };
    let own = match segment {
        SegmentRef::Theme(id) => id.0 as usize,
        SegmentRef::Bridge(id) => id.0 as usize,
    };
    (0..layers).map(move |layer| node(own, layer))
}

enum Sounding {
    Graph(leyline::Audio<Part>),
    Plain(plain::Audio),
}

/// The audio side: everything the callback touches.
struct Audio {
    mixer: Sounding,
    left: Vec<f32>,
    right: Vec<f32>,
    /// 1 while it plays, 0 while it stands, and on the way in between.
    level: Dial,
    running: bool,
    fade: u32,
    shared: Arc<Shared>,
}

impl Audio {
    /// Render one block of at most `left.len()` frames into `out` (interleaved, `channels` wide).
    fn block(&mut self, out: &mut [f32], channels: usize) {
        let frames = (out.len() / channels).min(self.left.len());
        let running = self.shared.running.load(Ordering::Acquire);
        if running != self.running {
            self.running = running;
            self.level.turn(Turn {
                frame: 0,
                to: if running { 1.0 } else { 0.0 },
                over: self.fade,
            });
            // Taken now, so that `left` below knows how long it is.
            self.level.begin();
        }
        // A pause stops the mixer on the frame on which the fade has ended.
        let sound = if running {
            frames
        } else {
            frames.min(self.level.left())
        };
        let (left, right) = (&mut self.left[..frames], &mut self.right[..frames]);
        if sound > 0 {
            let (l, r) = (&mut left[..sound], &mut right[..sound]);
            match &mut self.mixer {
                Sounding::Graph(graph) => {
                    let mut outputs = [&mut *l, &mut *r];
                    graph.process(leyline::Io::new(sound, &[], &mut outputs));
                }
                Sounding::Plain(plain) => plain.process(l, r),
            }
            for (n, (x, y)) in l.iter_mut().zip(r).enumerate() {
                let level = self.level.value(n);
                *x *= level;
                *y *= level;
            }
        }
        left[sound..].fill(0.0);
        right[sound..].fill(0.0);

        // Hand the block to the device in its layout.
        if channels == 1 {
            for (o, (a, b)) in out.iter_mut().zip(left.iter().zip(right.iter())) {
                *o = 0.5 * (a + b);
            }
        } else {
            for (i, f) in out.chunks_exact_mut(channels).take(frames).enumerate() {
                f[0] = left[i];
                f[1] = right[i];
                f[2..].fill(0.0);
            }
        }

        let music = match &self.mixer {
            Sounding::Graph(graph) => graph.frame(),
            Sounding::Plain(plain) => plain.frame(),
        };
        self.shared.all.fetch_add(frames as u64, Ordering::AcqRel);
        self.shared.music.store(music, Ordering::Release);
    }
}

/// The [`Process`] given to the device. It builds the engine when the grant is known.
struct Deferred {
    mixer: Mixer,
    ready: mpsc::Sender<Result<Control, String>>,
    audio: Option<Audio>,
}

impl Process for Deferred {
    fn prepare(&mut self, granted: &Granted) {
        // The opening thread, not the audio thread: allocating is fine here.
        let built = build(self.mixer, granted.rate, granted.max_frames_per_call);
        let control = built.map(|(control, audio)| {
            self.audio = Some(audio);
            control
        });
        let _ = self.ready.send(control);
    }

    fn process(&mut self, io: &mut Io<'_>) {
        let channels = io.channels.max(1);
        let Some(audio) = self.audio.as_mut() else {
            io.output.fill(0.0);
            return;
        };
        // A callback larger than the size the device promised is rendered in pieces.
        let most = audio.left.len() * channels;
        for piece in io.output.chunks_mut(most) {
            audio.block(piece, channels);
        }
    }
}

/// Where a [`Control`] arrives once the device has granted a rate, or the reason why there is none.
pub type Ready = mpsc::Receiver<Result<Control, String>>;

/// A process to open a device with, and the channel its control side arrives on.
pub fn deferred(mixer: Mixer) -> (Box<dyn Process>, Ready) {
    let (ready, arrives) = mpsc::channel();
    let process = Deferred {
        mixer,
        ready,
        audio: None,
    };
    (Box::new(process), arrives)
}

/// The engine with no device: `aethergate`'s offline renderer runs the same callback on the caller's thread. The output is
/// stereo, interleaved.
pub fn offline(mixer: Mixer, rate: u32, max_frames: u32) -> Result<(Offline, Control), String> {
    let (process, arrives) = deferred(mixer);
    let renderer = Offline::new(rate, 2, max_frames, process);
    let control = arrives
        .try_recv()
        .map_err(|_| "the engine was not prepared".to_string())??;
    Ok((renderer, control))
}

fn build(mixer: Mixer, rate: u32, max_frames: u32) -> Result<(Control, Audio), String> {
    let block = max_frames.clamp(MIN_BLOCK, MAX_BLOCK);
    let late = Out::new(rate).latency() as u32;
    let (desk, sounding) = match mixer {
        Mixer::Graph => {
            let (control, audio) = graph::new(rate, block)?;
            (Desk::Graph(Box::new(control)), Sounding::Graph(audio))
        }
        Mixer::Plain => {
            let (control, audio) = plain::new(rate, block as usize);
            (Desk::Plain(control), Sounding::Plain(audio))
        }
    };
    let shared = Arc::new(Shared::default());
    let control = Control {
        rate,
        ahead: (AHEAD * f64::from(rate)) as u64 + u64::from(2 * block + late),
        late,
        desk,
        loaded: None,
        shared: Arc::clone(&shared),
        told: None,
        trouble: 0,
    };
    let audio = Audio {
        mixer: sounding,
        left: vec![0.0; block as usize],
        right: vec![0.0; block as usize],
        level: Dial::at(0.0),
        running: false,
        fade: ((FADE * f64::from(rate)) as u32).max(1),
        shared,
    };
    Ok((control, audio))
}
