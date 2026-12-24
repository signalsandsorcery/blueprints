//! The engine: a control side with the knobs, and an audio side with the graph.
//!
//! ```text
//!  control                                        audio (the device's callback)
//!  ───────                                        ─────────────────────────────
//!  Settings ──► what is different ─── leyline ──►  graph ──► device
//!  the page's meters ◄───── a few numbers ───────  meters
//! ```
//!
//! A knob that moves is a parameter change in the graph. The processor behind it glides there in ten milliseconds, so
//! nothing clicks. Another insert is a new description of the graph, and the old one fades into it in as long. The audio
//! side never allocates, frees, locks or waits: a new graph is built on the control side, and an old one is freed there.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::mpsc;

use aethergate::{Granted, Io, Offline, Process};
use cantrips::gain::{Gain, GainConfig, MIN_DB};
use leyline::{Change, Time, When};

use crate::graph::{self, Meters, Part};
use crate::music;
use crate::settings::{Settings, TRACKS};

/// The smallest and largest block the engine sizes itself for. A larger callback is rendered in pieces.
const MIN_BLOCK: u32 = 64;
const MAX_BLOCK: u32 = 8192;
/// An insert gives way to another in this part of a second.
pub const FADE: u32 = 100;

#[derive(Debug, Default)]
struct Shared {
    /// Frames of music rendered. It stands still while the music pauses.
    music: AtomicU64,
    /// Frames given to the device.
    all: AtomicU64,
    running: AtomicBool,
    /// The eight sounds are there. Until then nothing plays and the music does not move.
    loaded: AtomicBool,
}

impl Shared {
    fn is_playing(&self) -> bool {
        self.running.load(Ordering::Acquire) && self.loaded.load(Ordering::Acquire)
    }
}

/// The control side. Use it from one thread at a time.
pub struct Control {
    rate: u32,
    graph: leyline::Control<Part>,
    /// Where the knobs should stand, and what the graph has been told.
    settings: Settings,
    told: Settings,
    /// The queue to the audio side was full in the middle: every knob has to be told again.
    halfway: bool,
    /// The eight sounds, once they are there.
    sounds: Vec<Arc<[f32]>>,
    meters: Meters,
    shared: Arc<Shared>,
    /// By how many frames the way out is late.
    late: u32,
}

impl Control {
    /// The sample rate the device granted.
    pub fn rate(&self) -> u32 {
        self.rate
    }

    /// Where the knobs stand.
    pub fn settings(&self) -> &Settings {
        &self.settings
    }

    /// Give the mixer its eight sounds, each as long as the loop at this rate. An engine takes them once.
    pub fn load(&mut self, sounds: &[Arc<[f32]>]) -> Result<(), String> {
        let frames = music::frames(self.rate);
        let fit = sounds.len() == TRACKS && sounds.iter().all(|s| s.len() == frames);
        if !self.sounds.is_empty() || !fit {
            return Err("the mixer takes eight sounds, all as long as the loop, and once".into());
        }
        let graph = graph::describe(sounds, &self.settings, &self.meters, self.rate);
        let published = self.graph.publish(graph, When::Asap);
        published.map_err(|e| e.error.to_string())?;
        self.sounds = sounds.to_vec();
        self.told = self.settings;
        self.shared.loaded.store(true, Ordering::Release);
        Ok(())
    }

    /// Set the whole mixer, also while it plays. Only what stands elsewhere now is told to the graph. A number outside
    /// its knob's range is brought into it: see [`Settings::held`].
    pub fn set(&mut self, settings: &Settings) {
        self.settings = settings.held();
        self.tell();
    }

    /// Whether everything that was set has reached the graph. If not, [`Control::tick`] tries again.
    pub fn is_told(&self) -> bool {
        self.sounds.is_empty() || (self.told == self.settings && !self.halfway)
    }

    /// Call it some times a second: it frees what the audio side has given back, and tells the graph what did not fit
    /// before.
    pub fn tick(&mut self) {
        self.graph.collect();
        self.tell();
    }

    fn tell(&mut self) {
        if self.is_told() {
            return;
        }
        let inserts = |settings: &Settings| settings.strips.map(|strip| strip.insert);
        if inserts(&self.settings) != inserts(&self.told) {
            let graph = graph::describe(&self.sounds, &self.settings, &self.meters, self.rate);
            // It refuses while too many old inserts still fade. Nothing has changed then.
            if self.graph.publish(graph, When::Asap).is_err() {
                return;
            }
            for (told, strip) in self.told.strips.iter_mut().zip(&self.settings.strips) {
                told.insert = strip.insert;
            }
        }
        let before = graph::knobs(&self.told);
        for (knob, old) in graph::knobs(&self.settings).into_iter().zip(before) {
            if knob != old || self.halfway {
                let (node, index, value) = knob;
                let change = Change::Step(value);
                let sent = self
                    .graph
                    .set_param(graph::id(node), index, change, Time::Now);
                if sent.is_err() {
                    self.halfway = true;
                    return;
                }
            }
        }
        (self.told, self.halfway) = (self.settings, false);
    }

    /// Play on from where it stood, from the beginning at first. Before the sounds are there it is remembered, and the
    /// music begins when they arrive.
    pub fn play(&mut self) {
        self.shared.running.store(true, Ordering::Release);
    }

    /// Stand still.
    pub fn pause(&mut self) {
        self.shared.running.store(false, Ordering::Release);
    }

    /// Whether it plays. Not yet, if it still waits for its sounds.
    pub fn is_playing(&self) -> bool {
        self.shared.is_playing()
    }

    /// Frames given to the device so far.
    pub fn now(&self) -> u64 {
        self.shared.all.load(Ordering::Acquire)
    }

    /// The place in the loop that is heard on frame [`Control::now`], from 0 to 1.
    pub fn place(&self) -> f64 {
        let music = self.shared.music.load(Ordering::Acquire);
        let music = music.saturating_sub(u64::from(self.late));
        let whole = music::frames(self.rate) as u64;
        (music % whole) as f64 / whole as f64
    }

    /// By how many frames the music comes out of the mixer late.
    pub fn late(&self) -> u32 {
        self.late
    }

    /// Every meter since the last call: the tracks, then the master. For each the peaks left and right and the averages
    /// left and right.
    pub fn meters(&self) -> [[f32; 4]; TRACKS + 1] {
        std::array::from_fn(|n| self.meters[n].take())
    }
}

/// The audio side: everything the callback touches.
struct Audio {
    graph: leyline::Audio<Part>,
    left: Vec<f32>,
    right: Vec<f32>,
    /// Play and pause fade.
    level: Gain,
    running: bool,
    shared: Arc<Shared>,
}

impl Audio {
    /// Render one block of at most `left.len()` frames into `out` (interleaved, `channels` wide).
    fn block(&mut self, out: &mut [f32], channels: usize) {
        let frames = (out.len() / channels).min(self.left.len());
        let running = self.shared.is_playing();
        if running != self.running {
            self.running = running;
            self.level.set_level_db(if running { 0.0 } else { MIN_DB });
        }
        let (left, right) = (&mut self.left[..frames], &mut self.right[..frames]);
        // While it fades out the music goes on. Then it stands.
        if running || self.level.is_moving() {
            let mut outputs = [&mut *left, &mut *right];
            self.graph
                .process(leyline::Io::new(frames, &[], &mut outputs));
            let _ = self.level.process(&mut [&mut *left, &mut *right]);
        } else {
            left.fill(0.0);
            right.fill(0.0);
        }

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
        self.shared
            .music
            .store(self.graph.frame(), Ordering::Release);
        self.shared.all.fetch_add(frames as u64, Ordering::AcqRel);
    }
}

/// The [`Process`] given to the device. It builds the engine when the grant is known.
struct Deferred {
    fades: bool,
    ready: mpsc::Sender<Result<Control, String>>,
    audio: Option<Audio>,
}

impl Process for Deferred {
    fn prepare(&mut self, granted: &Granted) {
        // The opening thread, not the audio thread: allocating is fine here.
        let built = build(self.fades, granted.rate, granted.max_frames_per_call);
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
///
/// With `fades` false an insert gives way to another from one sample to the next. That is wrong on purpose, for the
/// self-test.
pub fn deferred(fades: bool) -> (Box<dyn Process>, Ready) {
    let (ready, arrives) = mpsc::channel();
    let process = Deferred {
        fades,
        ready,
        audio: None,
    };
    (Box::new(process), arrives)
}

/// The engine with no device: `aethergate`'s offline renderer runs the same callback on the caller's thread. The output is
/// stereo, interleaved.
pub fn offline(fades: bool, rate: u32, max_frames: u32) -> Result<(Offline, Control), String> {
    let (process, arrives) = deferred(fades);
    let renderer = Offline::new(rate, 2, max_frames, process);
    let control = arrives
        .try_recv()
        .map_err(|_| "the engine was not prepared".to_string())??;
    Ok((renderer, control))
}

fn build(fades: bool, rate: u32, max_frames: u32) -> Result<(Control, Audio), String> {
    let block = max_frames.clamp(MIN_BLOCK, MAX_BLOCK);
    let fade = if fades { rate / FADE } else { 0 };
    let (control, audio) = graph::new(rate, block, fade)?;
    let shared = Arc::new(Shared::default());
    let control = Control {
        rate,
        graph: control,
        settings: Settings::FLAT,
        told: Settings::FLAT,
        halfway: false,
        sounds: Vec::new(),
        meters: Meters::default(),
        shared: Arc::clone(&shared),
        late: graph::late(rate),
    };
    let silent = GainConfig {
        level_db: MIN_DB,
        ..GainConfig::DEFAULT
    };
    let audio = Audio {
        graph: audio,
        left: vec![0.0; block as usize],
        right: vec![0.0; block as usize],
        level: Gain::new(rate, 2, silent).map_err(|e| format!("{e:?}"))?,
        running: false,
        shared,
    };
    Ok((control, audio))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn play_before_the_sounds_are_there_begins_at_the_beginning_once_they_are() {
        let rate = 48_000;
        let sounds: Vec<Arc<[f32]>> = (0..TRACKS)
            .map(|number| music::track(number, rate).into())
            .collect();
        let (mut renderer, mut early) = offline(true, rate, 256).unwrap();
        early.set(&Settings::OURS);
        early.play();
        let mut block = [0.0f32; 512];
        for _ in 0..100 {
            renderer.render(&mut block);
            assert!(block.iter().all(|x| *x == 0.0));
        }
        // It waits: time has passed, and the music has not moved.
        assert!(!early.is_playing() && early.place() == 0.0);
        assert_eq!(early.now(), 100 * 256);
        early.load(&sounds).unwrap();
        assert!(early.is_playing());

        // From here on it is, sample for sample, a mixer that got its sounds first and Play after.
        let (mut reference, mut control) = offline(true, rate, 256).unwrap();
        control.set(&Settings::OURS);
        control.load(&sounds).unwrap();
        control.play();
        let (mut wanted, mut loudest) = ([0.0f32; 512], 0.0f32);
        for _ in 0..200 {
            renderer.render(&mut block);
            reference.render(&mut wanted);
            assert!(block == wanted);
            loudest = block.iter().fold(loudest, |most, x| most.max(x.abs()));
        }
        assert!(loudest > 0.05, "{loudest}");
        assert!(early.place() == control.place() && early.place() > 0.0);
    }

    #[test]
    fn the_first_sound_is_at_its_level_and_does_not_glide_there() {
        let rate = 48_000;
        let sounds: Vec<Arc<[f32]>> = (0..TRACKS)
            .map(|number| music::track(number, rate).into())
            .collect();
        // The kick alone, which is loud from its first frames on, with its fader and the master at a tenth.
        let mut settings = Settings::FLAT;
        settings.master_db = -20.0;
        (settings.strips[0].level_db, settings.strips[0].solo) = (-20.0, true);
        let (mut renderer, mut control) = offline(true, rate, 256).unwrap();
        control.set(&settings);
        control.load(&sounds).unwrap();
        control.play();
        let mut left: Vec<f32> = Vec::new();
        let mut block = [0.0f32; 512];
        for _ in 0..8 {
            renderer.render(&mut block);
            left.extend(block.iter().step_by(2));
        }
        // In the middle each side gets the half of the power. Play fades in, so it may be quieter than this, never louder.
        let gain = 0.1 * 0.1 * std::f32::consts::FRAC_1_SQRT_2;
        let late = control.late() as usize;
        assert!(left[..late].iter().all(|x: &f32| *x == 0.0));
        let mut loudest = 0.0f32;
        for (n, (heard, dry)) in left[late..]
            .iter()
            .copied()
            .zip(sounds[0].iter().copied())
            .enumerate()
        {
            let most = dry.abs() * gain * 1.001 + 1e-7;
            assert!(
                heard.abs() <= most,
                "frame {n}: {heard} where {most} is the most"
            );
            loudest = loudest.max(dry.abs());
        }
        assert!(loudest > 0.5, "{loudest}");
    }

    #[test]
    fn knobs_that_did_not_fit_into_the_queue_are_told_later() {
        let rate = 48_000;
        let sounds: Vec<Arc<[f32]>> = (0..TRACKS)
            .map(|number| music::track(number, rate).into())
            .collect();
        let mix = |level_db: f32, pan: f32| {
            let mut settings = Settings::FLAT;
            settings.master_db = level_db - 12.0;
            for strip in &mut settings.strips {
                (strip.level_db, strip.pan) = (level_db, pan);
            }
            settings
        };
        let start = |settings: &Settings| {
            let (renderer, mut control) = offline(true, rate, 256).unwrap();
            control.set(settings);
            control.load(&sounds).unwrap();
            control.play();
            (renderer, control)
        };
        let (mut renderer, mut control) = start(&mix(0.0, 0.0));
        let (mut reference, _its_control) = start(&mix(-9.0, 0.5));
        let mut block = [0.0f32; 512];
        let mut wanted = [0.0f32; 512];
        for _ in 0..20 {
            renderer.render(&mut block);
            reference.render(&mut wanted);
        }
        // Every knob thrown to and fro with no block in between, until the queue to the audio side is full.
        let mut turns = 0;
        while control.is_told() {
            turns += 1;
            assert!(turns < 10_000, "the queue never filled");
            control.set(&mix(-30.0, -1.0));
            control.set(&mix(-9.0, 0.5));
        }
        // Blocks take from the queue, and each tick tells what is still missing.
        for _ in 0..200 {
            renderer.render(&mut block);
            reference.render(&mut wanted);
            control.tick();
        }
        assert!(control.is_told());
        // Now it is, sample for sample, the mixer that stood there from the start.
        for _ in 0..50 {
            renderer.render(&mut block);
            reference.render(&mut wanted);
            assert!(block == wanted && block.iter().any(|x| *x != 0.0));
        }
    }

    #[test]
    fn numbers_that_no_knob_can_show_do_not_reach_the_graph() {
        let rate = 48_000;
        let (mut renderer, mut control) = offline(true, rate, 256).unwrap();
        let sounds: Vec<Arc<[f32]>> = (0..TRACKS)
            .map(|number| music::track(number, rate).into())
            .collect();
        control.load(&sounds).unwrap();
        control.play();
        let mut wild = Settings::OURS;
        wild.strips[3].level_db = f32::NAN;
        wild.strips[4].pan = f32::NAN;
        wild.strips[6].room_db = f32::INFINITY;
        wild.strips[7].level_db = 300.0;
        wild.master_db = f32::NAN;
        control.set(&wild);
        // What the hands see is what the graph was told.
        assert_eq!(control.settings(), &wild.held());
        let mut block = [0.0f32; 512];
        for _ in 0..200 {
            renderer.render(&mut block);
            control.tick();
            assert!(block.iter().all(|x| x.is_finite()));
        }
        // The master was no number, so it is off.
        assert!(control.is_told() && block.iter().all(|x| *x == 0.0));
        wild.master_db = 0.0;
        control.set(&wild);
        let mut loudest = 0.0f32;
        for _ in 0..200 {
            renderer.render(&mut block);
            assert!(block.iter().all(|x| x.is_finite()));
            loudest = block.iter().fold(loudest, |most, x| most.max(x.abs()));
        }
        // A lead at the top of its fader is loud, and the way out still holds.
        let ceiling = cantrips::gain::db_to_gain(graph::CEILING_DB) + 1e-6;
        assert!(loudest > 0.3 && loudest <= ceiling, "{loudest}");
    }

    #[test]
    fn a_pause_stands_still_and_play_goes_on_from_there() {
        let rate = 48_000;
        let sounds: Vec<Arc<[f32]>> = (0..TRACKS)
            .map(|number| music::track(number, rate).into())
            .collect();
        let start = || {
            let (renderer, mut control) = offline(true, rate, 256).unwrap();
            control.set(&Settings::OURS);
            control.load(&sounds).unwrap();
            control.play();
            (renderer, control)
        };
        let next = |renderer: &mut Offline| {
            let mut block = [0.0f32; 512];
            renderer.render(&mut block);
            block
        };
        // Played straight through, to compare with.
        let (mut straight, _its_control) = start();
        let all: Vec<[f32; 512]> = (0..120).map(|_| next(&mut straight)).collect();

        let (mut renderer, mut control) = start();
        for _ in 0..40 {
            next(&mut renderer);
        }
        control.pause();
        // It fades for a hundredth of a second, and the music goes on for that long.
        for _ in 0..3 {
            next(&mut renderer);
        }
        let stood = control.place();
        for _ in 0..40 {
            assert!(next(&mut renderer).iter().all(|x| *x == 0.0));
        }
        assert!(control.place() == stood && !control.is_playing());

        control.play();
        // Frames of music so far: what has been heard, and what was still on its way out.
        let played =
            (stood * music::frames(rate) as f64).round() as usize + control.late() as usize;
        assert!(played > 40 * 256 && played.is_multiple_of(256), "{played}");
        for n in 0..40 {
            let block = next(&mut renderer);
            // After its fade it is, sample for sample, what playing straight through gives at that place.
            if n >= 2 {
                assert!(block == all[played / 256 + n], "block {n} after Play");
            }
        }
    }
}
