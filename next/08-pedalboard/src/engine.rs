//! The engine: a control side and an audio side.
//!
//! ```text
//!  control                                   audio (the device's callback)
//!  ───────                                   ─────────────────────────────
//!  Control ─── play, stop, a sound ─ ring ─► player ──► the board's graph ──► device
//!          ─── knobs, a new order ── leyline ───────────►
//!          ◄── where in the sound it is ─ ring ───
//! ```
//!
//! The player is a voice of the `cantrips` sampler: it repeats the sound, at any sample rate. The audio side never
//! allocates, frees, locks or waits. Sounds are shared handles: [`Control`] keeps one of each, so when the audio side lets
//! go of its own, no memory is freed there. `leyline` does the same with its graphs.
//!
//! A new order takes one or two steps, see [`board::next`]. [`Control::arrange`] takes the first, and [`Control::tend`]
//! the second once the cables have faded. So call `tend` every few milliseconds until it returns false.

use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc;

use aethergate::{Granted, Io, Offline, Process};
use cantrips::sampler::{
    CrossfadeShape, Envelope, Loop, LoopMode, Note, NoteId, NoteOn, Pool, SamplerConfig, Source,
};
use leyline::{Change, ParamIndex, Time, When};
use runecraft_core::handoff::{Consumer, Producer, ring};

use crate::board::{self, Part};
use crate::pedal::{KNOBS, Kind, Settings};
use crate::sound::Sound;

/// Orders and reports that can wait to be read.
const WAITING: usize = 256;
/// The parts of a sound that are counted, for showing where it is.
pub const STEPS: u64 = 16;
/// The smallest and largest block the engine sizes itself for. A larger callback is rendered in pieces.
const MIN_BLOCK: u32 = 64;
const MAX_BLOCK: u32 = 8192;

/// What the control side asks for. It happens at the start of the next block.
#[derive(Debug)]
enum Order {
    /// Play this sound from now on.
    Sound(Arc<Sound>),
    Play,
    Stop,
}

/// Where in the sound the player is from an output frame on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Report {
    /// The output frame, counted from the first one the engine rendered.
    pub frame: u64,
    /// The part of the sound, 0 to 15, or −1 when it stops.
    pub step: i32,
}

#[derive(Debug, Default)]
struct Shared {
    frames: AtomicU64,
    trouble: AtomicU64,
}

/// The control side. Use it from one thread at a time.
pub struct Control {
    rate: u32,
    graph: leyline::Control<Part>,
    orders: Producer<Order>,
    reports: Consumer<Report>,
    /// Every sound the audio side may still hold.
    held: Vec<Arc<Sound>>,
    settings: [Settings; 4],
    /// The pedals on the board now, and as they are wanted.
    now: Vec<Kind>,
    wanted: Vec<Kind>,
    /// The frame from which the cables have faded, and how long that takes with the blocks around it.
    faded: u64,
    fade: u64,
    cut: u32,
    shared: Arc<Shared>,
}

impl std::fmt::Debug for Control {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Control")
            .field("rate", &self.rate)
            .field("now", &self.now)
            .field("wanted", &self.wanted)
            .finish_non_exhaustive()
    }
}

impl Control {
    /// The sample rate the device granted. The sound can have any other.
    pub fn rate(&self) -> u32 {
        self.rate
    }

    /// The pedals on the board as they are now. It differs from what was asked for while a pedal is lifted.
    pub fn order(&self) -> &[Kind] {
        &self.now
    }

    /// Cables that were cut with no fade. It should stay 0.
    pub fn cut(&self) -> u32 {
        self.cut
    }

    /// Notes and reports that did not get through. It should stay 0.
    pub fn trouble(&self) -> u64 {
        self.shared.trouble.load(Ordering::Relaxed)
    }

    /// Put the pedals in this order. One that is not named is taken off the board.
    pub fn arrange(&mut self, order: &[Kind]) -> Result<(), String> {
        if (1..order.len()).any(|n| order[..n].contains(&order[n])) {
            return Err("a pedal is named twice".into());
        }
        self.wanted = order.to_vec();
        self.tend().map(|_| ())
    }

    /// Go on with a new order, if the cables have faded. True as long as there is more to do.
    pub fn tend(&mut self) -> Result<bool, String> {
        let frame = self.shared.frames.load(Ordering::Acquire);
        if frame > 0 && frame < self.faded {
            return Ok(true);
        }
        if self.now == self.wanted {
            return Ok(false);
        }
        // Before the first block nothing sounds, so there is nothing to fade.
        let next = if frame == 0 {
            self.wanted.clone()
        } else {
            board::next(&self.now, &self.wanted)
        };
        let cut = self.publish(&next)?;
        if frame > 0 {
            self.cut += cut;
        }
        Ok(true)
    }

    /// The way that does not work, for the self-test: all cables change at once. It returns how many were cut.
    pub fn arrange_in_one_step(&mut self, order: &[Kind]) -> Result<u32, String> {
        self.wanted = order.to_vec();
        self.publish(order)
    }

    fn publish(&mut self, order: &[Kind]) -> Result<u32, String> {
        let graph = board::describe(order, &self.settings);
        let plan = self.graph.publish(graph, When::Asap);
        let plan = plan.map_err(|e| e.error.to_string())?;
        self.now = order.to_vec();
        self.faded = self.shared.frames.load(Ordering::Acquire) + self.fade;
        Ok(plan.cut_connections)
    }

    /// How a pedal is set: its switch and then its knobs.
    pub fn settings(&self, kind: Kind) -> &Settings {
        &self.settings[kind as usize]
    }

    /// Turn a knob, counted from 1, or switch the pedal with number 0. The value is brought into the knob's range.
    pub fn set(&mut self, kind: Kind, index: usize, value: f32) -> Result<(), String> {
        if index > KNOBS {
            return Err("no such knob".into());
        }
        let value = kind.in_range(index, value);
        self.settings[kind as usize][index] = value;
        let change = Change::Step(value.into());
        self.graph
            .set_param(board::node(kind), index as ParamIndex, change, Time::Now)
            .map_err(|e| e.to_string())
    }

    /// How many sounds are kept, because the audio side may still play them.
    pub fn sounds_kept(&self) -> usize {
        self.held.len()
    }

    fn order_player(&mut self, order: Order) -> Result<(), String> {
        self.orders
            .push(order)
            .map_err(|_| "too many orders at once".into())
    }

    /// Play this sound from now on, from its beginning.
    pub fn set_sound(&mut self, sound: Arc<Sound>) -> Result<(), String> {
        self.order_player(Order::Sound(Arc::clone(&sound)))?;
        // Freed here, once the audio side has let go of it: one handle left is this one.
        self.held.retain(|held| Arc::strong_count(held) > 1);
        // One handle to each is enough, also of one that is shown again.
        if !self.held.iter().any(|held| Arc::ptr_eq(held, &sound)) {
            self.held.push(sound);
        }
        Ok(())
    }

    /// Play the sound from its beginning, again and again.
    pub fn play(&mut self) -> Result<(), String> {
        self.order_player(Order::Play)
    }

    /// Stop it. An echo rings out.
    pub fn stop(&mut self) -> Result<(), String> {
        self.order_player(Order::Stop)
    }

    /// The next report the audio side has made, in order.
    pub fn report(&mut self) -> Option<Report> {
        self.reports.pop()
    }
}

/// What plays the sound.
struct Player {
    sound: Option<Arc<Sound>>,
    voices: Pool<Arc<Sound>>,
    playing: bool,
    note: u64,
    /// Output frames since the sound began, and the part of it that was told last.
    since: u64,
    step: i32,
}

impl Player {
    /// Begin the sound, on the first frame of this block. True if that did not work.
    fn begin(&mut self) -> bool {
        self.voices.fade_out(NoteId(self.note), 0);
        self.note += 1;
        (self.since, self.step) = (0, -1);
        let Some(sound) = &self.sound else {
            return false;
        };
        let note = Note {
            envelope: Envelope {
                release_ms: 20.0,
                ..Envelope::GATE
            },
            looping: Some(Loop {
                start: 0,
                end: sound.frames(),
                crossfade: 0,
                shape: CrossfadeShape::EqualGain,
                mode: LoopMode::Always,
            }),
            ..Note::DEFAULT
        };
        // What comes back from a note that did not begin is a handle to a sound the control side keeps, so dropping it
        // frees nothing.
        let begun = self
            .voices
            .note_on(NoteId(self.note), Arc::clone(sound), &note, 0);
        !matches!(begun, Ok(NoteOn::Started(_)))
    }

    /// The part of the sound that is played `n` frames into this block.
    fn part(&self, n: usize, rate: u32) -> i32 {
        let Some(sound) = self.sound.as_ref().filter(|_| self.playing) else {
            return -1;
        };
        let (frames, hertz) = (sound.frames() as u64, u64::from(sound.hertz()));
        let at = (self.since + n as u64) * hertz / u64::from(rate) % frames.max(1);
        (at * STEPS / frames.max(1)) as i32
    }
}

/// The audio side: everything the callback touches.
struct Audio {
    rate: u32,
    orders: Consumer<Order>,
    reports: Producer<Report>,
    player: Player,
    graph: leyline::Audio<Part>,
    /// The sound before the board and after it, left and right.
    dry: [Vec<f32>; 2],
    wet: [Vec<f32>; 2],
    /// The first output frame of this block.
    frame: u64,
    trouble: u64,
    shared: Arc<Shared>,
}

impl Audio {
    fn obey(&mut self, order: Order) {
        let failed = match order {
            Order::Sound(sound) => {
                // The sound before is dropped here. The control side keeps a handle to it.
                self.player.sound = Some(sound);
                self.player.playing && self.player.begin()
            }
            Order::Play => {
                self.player.playing = true;
                self.player.begin()
            }
            Order::Stop => {
                self.player.playing = false;
                self.player.voices.note_off(NoteId(self.player.note), 0);
                false
            }
        };
        self.trouble += u64::from(failed);
    }

    /// Say when another part of the sound begins in this block.
    fn tell(&mut self, frames: usize) {
        let part = |n| self.player.part(n, self.rate);
        let step = part(frames - 1);
        if step == self.player.step {
            return;
        }
        let first = (0..frames).find(|n| part(*n) == step).unwrap_or(0);
        let report = Report {
            frame: self.frame + first as u64,
            step,
        };
        self.player.step = step;
        self.trouble += u64::from(self.reports.push(report).is_err());
    }

    /// Render one block of at most `dry[0].len()` frames into `out` (interleaved, `channels` wide).
    fn block(&mut self, out: &mut [f32], channels: usize) {
        let frames = (out.len() / channels).min(self.dry[0].len());
        if frames == 0 {
            return;
        }

        // 1. What the control side asked for.
        while let Some(order) = self.orders.pop() {
            self.obey(order);
        }
        self.tell(frames);
        self.player.since += frames as u64;

        // 2. The sound, and then the board.
        let [l, r] = self.dry.each_mut().map(|side| &mut side[..frames]);
        if self.player.voices.process(&mut [&mut *l, &mut *r]).is_err() {
            l.fill(0.0);
            r.fill(0.0);
        }
        // The control side keeps a handle to every sound, so letting go of a finished note's frees nothing.
        self.player.voices.try_drain_finished(|sound| {
            drop(sound);
            Ok(())
        });
        let [left, right] = self.wet.each_mut().map(|side| &mut side[..frames]);
        let inputs: [&[f32]; 2] = [l, r];
        self.graph.process(leyline::Io::new(
            frames,
            &inputs,
            &mut [&mut *left, &mut *right],
        ));

        // 3. Hand the block to the device in its layout.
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

        // 4. Publish.
        self.frame += frames as u64;
        self.shared.trouble.store(self.trouble, Ordering::Relaxed);
        self.shared.frames.store(self.frame, Ordering::Release);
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
        let (control, audio) = match build(granted.rate, granted.max_frames_per_call) {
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
        // A callback larger than the size the device promised is rendered in pieces.
        let most = audio.dry[0].len() * channels;
        for piece in io.output.chunks_mut(most) {
            audio.block(piece, channels);
        }
    }
}

/// A process to open a device with, and the channel the [`Control`] arrives on once the device has granted a rate.
pub fn deferred() -> (Box<dyn Process>, mpsc::Receiver<Result<Control, String>>) {
    let (ready, arrives) = mpsc::channel();
    (Box::new(Deferred { ready, audio: None }), arrives)
}

/// The engine with no device: `aethergate`'s offline renderer runs the same callback on the caller's thread. The output is
/// stereo, interleaved.
pub fn offline(rate: u32, max_frames: u32) -> Result<(Offline, Control), String> {
    let (process, arrives) = deferred();
    let renderer = Offline::new(rate, 2, max_frames, process);
    let control = arrives
        .try_recv()
        .map_err(|_| "the engine was not prepared".to_string())??;
    Ok((renderer, control))
}

fn build(rate: u32, max_frames: u32) -> Result<(Control, Audio), String> {
    let block = max_frames.clamp(MIN_BLOCK, MAX_BLOCK);
    let (order, orders) = ring::<Order>(WAITING);
    let (report, reports) = ring::<Report>(WAITING);
    let (graph, sounding) = board::new(rate, block)?;
    let shared = Arc::new(Shared::default());
    let fade = u64::from(sounding.config().fade_frames + 3 * block);
    let mut control = Control {
        rate,
        graph,
        orders: order,
        reports,
        held: Vec::new(),
        settings: Kind::ALL.map(Kind::home),
        now: Vec::new(),
        wanted: Vec::new(),
        faded: 0,
        fade,
        cut: 0,
        shared: Arc::clone(&shared),
    };
    control.arrange(&Kind::ALL)?;
    let empty = || vec![0.0; block as usize];
    let audio = Audio {
        rate,
        orders,
        reports: report,
        player: Player {
            sound: None,
            voices: Pool::new(rate, 4, SamplerConfig::DEFAULT),
            playing: false,
            note: 0,
            since: 0,
            step: -1,
        },
        graph: sounding,
        dry: [empty(), empty()],
        wet: [empty(), empty()],
        frame: 0,
        trouble: 0,
        shared,
    };
    Ok((control, audio))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_is_given_again_and_again_is_held_once() {
        let (mut renderer, mut control) = offline(48_000, 128).unwrap();
        let make = || {
            let mut sound = Sound::with_room(48_000, 1, 64);
            sound.push([&[0.1; 64], &[0.1; 64]]);
            Arc::new(sound)
        };
        let (one, other) = (make(), make());
        let mut give = |what: &Arc<Sound>| {
            control.set_sound(Arc::clone(what)).unwrap();
            renderer.render(&mut [0.0; 256]);
            control.sounds_kept()
        };
        assert!((0..50).all(|_| give(&one) == 1));
        // Once nobody else has the first one, it is freed.
        let first = Arc::downgrade(&one);
        drop(one);
        for _ in 0..50 {
            give(&other);
        }
        assert_eq!((give(&other), first.strong_count()), (1, 0));
    }
}
