//! The engine: a control side and an audio side, joined by a queue that never locks.
//!
//! ```text
//!  control (your thread)                      audio (the device's callback)
//!  ─────────────────────                      ─────────────────────────────
//!  a key, a knob ──► Message ─── ring ───►  Instrument<MyVoice> ──► device
//!                                            (voices, stealing, smoothing, limiter)
//! ```
//!
//! [`Control`] is what a keyboard, a page or a tune talks to. Every call becomes a [`Message`] with the output frame
//! it is meant for. The audio side takes the messages at the start of each block and hands them to the kit's
//! `Instrument`, which starts each note and each turn of a knob on its exact frame. It never allocates, locks or
//! waits.

use std::sync::Arc;
use std::sync::atomic::{AtomicU32, AtomicU64, Ordering};
use std::sync::mpsc;

use aethergate::{Granted, Io, Offline, Process};
use cantrips_synth::{Instrument, InstrumentError, Mode, NoteId};
use runecraft_core::handoff::{Consumer, Producer, ring};

use crate::tune::Tune;
use crate::voice::{GLIDE, MyVoice, TABLE, VOICES};

/// An output frame, counted from the first one the engine rendered.
pub type Frame = u64;

/// The numbers of a tune's notes begin here: the top bit. Keep the numbers of your own notes below it.
pub const TUNE_IDS: u64 = 1 << 63;

/// Messages that can wait for the audio side.
const MESSAGES: usize = 1024;
/// Notes at once. One more takes the oldest away.
pub const NOTES: usize = 16;
/// The smallest and largest block the engine sizes itself for. A larger callback is rendered in pieces.
const MIN_BLOCK: u32 = 64;
const MAX_BLOCK: u32 = 8192;

/// What the control side asks for. `at` is the output frame it is meant for. A frame that has passed means now.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Message {
    /// A key goes down.
    NoteOn {
        /// A number of your choice. The same number lets the key go.
        id: u64,
        /// 60.0 is middle C. A fraction is a fraction of a semitone.
        key: f32,
        /// How hard, above 0 and up to 1.
        velocity: f32,
        /// The frame it sounds on.
        at: Frame,
    },
    /// A key goes up.
    NoteOff {
        /// The number the key went down with.
        id: u64,
        /// The frame its release begins on.
        at: Frame,
    },
    /// A control gets a new value. It glides there in 20 ms. The voice count and the glide time hold from the
    /// start of the next block.
    Set {
        /// The control's place in [`TABLE`].
        control: usize,
        /// The value, in the control's own unit. It is brought into the control's range.
        value: f32,
        /// The frame the glide begins on.
        at: Frame,
    },
    /// Silence within 5 ms.
    AllSoundOff,
}

/// What the audio side has done so far.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Stats {
    /// Frames rendered.
    pub frames: u64,
    /// Voices that sound now, with those that fade.
    pub sounding: u32,
    /// Messages the instrument refused, and voices that gave a value that is not a number. It should stay 0.
    pub trouble: u64,
}

#[derive(Debug, Default)]
struct Shared {
    frames: AtomicU64,
    sounding: AtomicU32,
    trouble: AtomicU64,
}

/// How many keys played by hand the control side remembers: the ones that went down last.
const KEYS: usize = 32;

/// The control side. Use it from one thread at a time.
pub struct Control {
    rate: u32,
    to_audio: Producer<Message>,
    shared: Arc<Shared>,
    /// The number of each key played by hand, and the frame it went down on.
    down: [(u64, Frame); KEYS],
    /// Where the next one is written.
    next: usize,
}

impl std::fmt::Debug for Control {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Control")
            .field("rate", &self.rate)
            .finish_non_exhaustive()
    }
}

impl Control {
    /// The sample rate the device granted.
    pub fn rate(&self) -> u32 {
        self.rate
    }

    /// Frames the audio side has rendered.
    pub fn now(&self) -> Frame {
        self.shared.frames.load(Ordering::Acquire)
    }

    /// Hands a message to the audio side. False when too many are waiting; nothing is lost but this one.
    pub fn send(&mut self, message: Message) -> bool {
        self.to_audio.push(message).is_ok()
    }

    /// A key goes down on frame `at`. 0 means now.
    pub fn note_on(&mut self, id: u64, key: f32, velocity: f32, at: Frame) -> bool {
        self.send(Message::NoteOn {
            id,
            key,
            velocity,
            at,
        })
    }

    /// A key goes up on frame `at`. 0 means now.
    pub fn note_off(&mut self, id: u64, at: Frame) -> bool {
        self.send(Message::NoteOff { id, at })
    }

    /// A key played by hand goes down now.
    pub fn key_down(&mut self, id: u64, key: f32, velocity: f32) -> bool {
        self.down[self.next] = (id, self.now());
        self.next = (self.next + 1) % KEYS;
        self.note_on(id, key, velocity, 0)
    }

    /// A key played by hand goes up: now, or 20 ms after it went down if that is later.
    ///
    /// A press and its release can reach the audio side in the same block: a page that was busy for a moment sends
    /// both at once, and a phone does that often. A note with no length makes no sound. Notes with frames of their
    /// own, as a tune's, go through [`Control::note_on`] and [`Control::note_off`] and keep their exact lengths.
    pub fn key_up(&mut self, id: u64) -> bool {
        let shortest = Frame::from(self.rate) / 50;
        // The press made last is the one before `next`.
        let mut newest_first = (1..=KEYS).map(|back| self.down[(self.next + KEYS - back) % KEYS]);
        let went_down = newest_first.find(|(key, _)| *key == id);
        let earliest = went_down.map_or(0, |(_, frame)| frame + shortest);
        self.note_off(id, if earliest > self.now() { earliest } else { 0 })
    }

    /// A control of [`TABLE`] gets a new value from frame `at` on. 0 means now.
    pub fn set(&mut self, control: usize, value: f32, at: Frame) -> bool {
        self.send(Message::Set { control, value, at })
    }

    /// Silence within 5 ms.
    pub fn all_sound_off(&mut self) -> bool {
        self.send(Message::AllSoundOff)
    }

    /// Sends every note of `tune`, its first beat on frame `from`. Returns the frame its last note is let go on, or
    /// `None` when there was no room for all of them.
    ///
    /// The tune's notes have numbers from [`TUNE_IDS`] on, so they never share one with a note of yours, whatever
    /// you number yours by: keys from 0 to 127, or a count.
    pub fn play(&mut self, tune: &Tune, from: Frame) -> Option<Frame> {
        let mut end = from;
        for (n, note) in tune.notes.iter().enumerate() {
            let (on, off) = tune.frames(note, self.rate);
            let id = TUNE_IDS | (from + n as u64);
            if !self.note_on(id, note.key, note.velocity, from + on)
                || !self.note_off(id, from + off)
            {
                return None;
            }
            end = end.max(from + off);
        }
        Some(end)
    }

    /// What the audio side has done so far.
    pub fn stats(&self) -> Stats {
        let s = &self.shared;
        Stats {
            frames: s.frames.load(Ordering::Acquire),
            sounding: s.sounding.load(Ordering::Relaxed),
            trouble: s.trouble.load(Ordering::Relaxed),
        }
    }
}

/// The audio side: everything the callback touches.
struct Audio {
    synth: Instrument<MyVoice>,
    from_control: Consumer<Message>,
    left: Vec<f32>,
    right: Vec<f32>,
    frame: Frame,
    refused: u64,
    shared: Arc<Shared>,
}

impl Audio {
    /// Render one block of at most `left.len()` frames into `out` (interleaved, `channels` wide).
    fn block(&mut self, out: &mut [f32], channels: usize) {
        let frames = (out.len() / channels).min(self.left.len());
        let start = self.frame;

        // 1. Take what the control side sent. Each message goes to the instrument with the number of frames it is
        //    ahead, and the instrument does it on exactly that frame.
        while let Some(message) = self.from_control.pop() {
            let ahead = |at: Frame| at.saturating_sub(start) as usize;
            let taken = match message {
                Message::NoteOn {
                    id,
                    key,
                    velocity,
                    at,
                } => self.synth.note_on(NoteId(id), key, velocity, ahead(at)),
                Message::NoteOff { id, at } => self.synth.note_off(NoteId(id), ahead(at)),
                Message::Set { control, value, at } => self.synth.set_at(control, value, ahead(at)),
                Message::AllSoundOff => {
                    self.synth.all_sound_off();
                    true
                }
            };
            self.refused += u64::from(!taken);
        }
        // Two controls of the table are for the frame, not for the voice. They hold from the start of a block.
        let one = self.synth.get(VOICES) >= 0.5;
        self.synth
            .set_mode(if one { Mode::Mono } else { Mode::Poly });
        self.synth.set_glide(self.synth.get(GLIDE));

        // 2. The voices, mixed, under the ceiling.
        let (l, r) = (&mut self.left[..frames], &mut self.right[..frames]);
        self.synth.process(l, r);

        // 3. Hand the block to the device in its layout.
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

        // 4. Publish.
        self.frame += frames as Frame;
        let shared = &self.shared;
        shared
            .sounding
            .store(self.synth.sounding() as u32, Ordering::Relaxed);
        shared
            .trouble
            .store(self.refused + self.synth.faults(), Ordering::Relaxed);
        shared.frames.store(self.frame, Ordering::Release);
    }
}

/// The [`Process`] given to the device. It builds the engine when the grant is known.
struct Deferred {
    ready: mpsc::Sender<Result<Control, InstrumentError>>,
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
        // A callback larger than the size the device promised is rendered in pieces.
        let most = audio.left.len() * channels;
        for piece in io.output.chunks_mut(most) {
            audio.block(piece, channels);
        }
    }
}

/// A process to open a device with, and the channel the [`Control`] arrives on once the device has granted a rate.
pub fn deferred() -> (
    Box<dyn Process>,
    mpsc::Receiver<Result<Control, InstrumentError>>,
) {
    let (ready, arrives) = mpsc::channel();
    (Box::new(Deferred { ready, audio: None }), arrives)
}

/// The engine with no device: `aethergate`'s offline renderer runs the same callback on the caller's thread.
///
/// The output of [`Offline::render`] is stereo, interleaved.
pub fn offline(rate: u32, max_frames: u32) -> Result<(Offline, Control), String> {
    let (process, arrives) = deferred();
    let renderer = Offline::new(rate, 2, max_frames, process);
    let control = arrives
        .try_recv()
        .map_err(|_| "the engine was not prepared".to_string())?
        .map_err(|e| e.to_string())?;
    Ok((renderer, control))
}

fn build(rate: u32, max_frames: u32) -> Result<(Control, Audio), InstrumentError> {
    let block = max_frames.clamp(MIN_BLOCK, MAX_BLOCK) as usize;
    // The kit makes every voice here, before the first note.
    let mut synth = Instrument::new(rate, &TABLE, NOTES, |number| MyVoice::new(rate, number))?;
    synth.set_glide(TABLE[GLIDE].default);
    let (to_audio, from_control) = ring::<Message>(MESSAGES);
    let shared = Arc::new(Shared::default());
    let control = Control {
        rate: synth.rate(),
        to_audio,
        shared: Arc::clone(&shared),
        down: [(u64::MAX, 0); KEYS],
        next: 0,
    };
    let audio = Audio {
        synth,
        from_control,
        left: vec![0.0; block],
        right: vec![0.0; block],
        frame: 0,
        refused: 0,
        shared,
    };
    Ok((control, audio))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tune::DEMO;

    #[test]
    fn a_tune_and_a_held_key_never_share_a_number() {
        let rate = 48_000;
        let (mut renderer, mut control) = offline(rate, 256).unwrap();
        let mut block = [0.0f32; 512];
        let mut render_to = |control: &Control, frame: Frame| {
            while control.now() < frame {
                renderer.render(&mut block);
            }
        };
        // A page numbers a note by its key. The tune starts on the very first frame, where its notes were once
        // numbered 0, 1, 2 and so on: its fourth note and this key would both be number 3.
        assert!(control.note_on(3, 40.0, 0.2, 0));
        let end = control.play(&DEMO, 0).unwrap();
        render_to(&control, end + 2 * Frame::from(rate));
        // The tune has died away and the key still sounds: no note of the tune let it go.
        assert_eq!(control.stats().sounding, 1);
        assert!(control.note_off(3, 0));
        render_to(&control, end + 4 * Frame::from(rate));
        assert_eq!(
            control.stats(),
            Stats {
                frames: control.now(),
                sounding: 0,
                trouble: 0
            }
        );
    }

    #[test]
    fn a_key_let_go_at_once_sounds_for_20_ms_and_a_longer_one_as_played() {
        let rate = 48_000;
        // How long the key is held, and how many frames sound at full length before the release begins.
        for (held, expected) in [(0, 960), (256, 960), (4_096, 4_096)] {
            let (mut renderer, mut control) = offline(rate, 256).unwrap();
            let mut out = Vec::new();
            let mut render = |frames: usize, out: &mut Vec<f32>| {
                let mut block = [0.0f32; 512];
                for _ in 0..frames / 256 {
                    renderer.render(&mut block);
                    out.extend(block.iter().step_by(2));
                }
            };
            assert!(control.key_down(60, 60.0, 0.8));
            render(held, &mut out);
            assert!(control.key_up(60));
            render(48_000, &mut out);
            // The same key held by frames of its own for the expected time is the same sound, sample for sample.
            let (mut renderer, mut exact) = offline(rate, 256).unwrap();
            assert!(exact.note_on(60, 60.0, 0.8, 0) && exact.note_off(60, expected));
            let mut reference = Vec::new();
            let mut block = [0.0f32; 512];
            while reference.len() < out.len() {
                renderer.render(&mut block);
                reference.extend(block.iter().step_by(2));
            }
            assert!(out == reference, "held for {held} frames");
            let loudest = out.iter().fold(0.0f32, |most, x| most.max(x.abs()));
            assert!(loudest > 0.05, "held for {held} frames: {loudest}");
            assert!(out[36_000..].iter().all(|x| *x == 0.0));
            assert_eq!(control.stats().sounding, 0);
        }
        // The same key twice: the second press counts, not the first, which is long past.
        let (mut renderer, mut control) = offline(rate, 256).unwrap();
        let (mut twice, mut block) = (Vec::new(), [0.0f32; 512]);
        let mut render = |blocks: usize, out: &mut Vec<f32>| {
            for _ in 0..blocks {
                renderer.render(&mut block);
                out.extend(block.iter().step_by(2));
            }
        };
        assert!(control.key_down(60, 60.0, 0.8));
        render(16, &mut twice);
        assert!(control.key_up(60));
        render(84, &mut twice);
        assert!(control.key_down(60, 60.0, 0.8) && control.key_up(60));
        render(100, &mut twice);
        let (mut renderer, mut exact) = offline(rate, 256).unwrap();
        assert!(exact.note_on(60, 60.0, 0.8, 0) && exact.note_off(60, 4_096));
        assert!(exact.note_on(60, 60.0, 0.8, 25_600) && exact.note_off(60, 25_600 + 960));
        let (mut reference, mut block) = (Vec::new(), [0.0f32; 512]);
        for _ in 0..200 {
            renderer.render(&mut block);
            reference.extend(block.iter().step_by(2));
        }
        assert!(twice == reference);
        let second = twice[25_600..]
            .iter()
            .fold(0.0f32, |most, x| most.max(x.abs()));
        assert!(second > 0.05, "{second}");
        // A key that never went down is let go at once, and nothing is refused.
        let (_, mut control) = offline(rate, 256).unwrap();
        assert!(control.key_up(7));
    }
}
