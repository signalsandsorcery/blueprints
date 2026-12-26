//! "Play it in" behind plain exported functions, for the page and for its AudioWorklet.
//!
//! The same module runs twice:
//! - **On the page**, as the desk: the notes as they were played, Tighten, Undo, the taps of "tap along" and the MIDI
//!   file. The page draws [`played_list`] and [`sounding`] and has no notes of its own.
//! - **On the browser's audio thread**, as the engine: [`render`] is its callback, and everything else is called
//!   between two callbacks. It plays the round and the keys, and says where a key that was played lies.
//!
//! A key goes from the page to the engine with the page's time of it ([`key_down`], [`key_up`]). When it comes up the
//! engine says the note that was played, the page gives it to its desk ([`played`]), and the desk's notes that sound go
//! back to the engine ([`plan_room`], [`plan_set`]).
//!
//! **Which frame was heard as a key went down?** A browser says itself which frame is at the loudspeaker at a time:
//! `AudioContext.getOutputTimestamp()` (MDN Web Docs,
//! <https://developer.mozilla.org/en-US/docs/Web/API/AudioContext/getOutputTimestamp>). The page reads it and hands
//! each reading on with [`clock`]. A key's time is its event's `timeStamp`, which counts from the same moment as that
//! reading's time (MDN Web Docs, <https://developer.mozilla.org/en-US/docs/Web/API/Event/timeStamp>). What the browser
//! says there is its own estimate, and what lies between the finger and the event's time it does not know: for that
//! there is an offset by hand ([`offset`]), and "tap along" to find it ([`along_tap`]).
//!
//! Times are in ticks, [`ppq`] to a quarter note, and in milliseconds of the page's clock.

// Exporting a function under a fixed name is the only thing here that Rust calls unsafe.
#![expect(unsafe_code, reason = "exported names; there is no unsafe block")]

use std::cell::RefCell;

use aethergate_web::WebRunner;
use blueprint_web::{DARK, Lights};
use play_it_in::along;
use play_it_in::engine::{self, Control, Played, TEMPOS};
use play_it_in::midi;
use play_it_in::phrase::{BEATS, Document, Ends, Grid, MOST_NOTES, Note, ROUND, Ticks};

/// The most frames [`render`] does at once: what browsers ask a worklet for.
const MAX_FRAMES: u32 = 128;
/// Numbers for each note in a list: its number, where it begins, how long it is, its key and how hard it was struck.
const EACH: usize = 5;

/// The desk, and what it hands out to be read.
struct Desk {
    document: Document,
    numbers: Vec<f64>,
    file: Vec<u8>,
    taps: Vec<f64>,
    /// What the taps said last, and why they said nothing if they did not.
    answer: f64,
    reason: String,
}

struct Machine {
    runner: WebRunner,
    control: Control,
    plan: Vec<f64>,
    notes: Vec<Note>,
    lights: Lights,
    /// The note that the last [`key_up`] gave.
    played: Option<Played>,
}

impl Machine {
    /// Give the engine a change. It is heard a little ahead of the audio, and the beats from there on are told again.
    fn change(&mut self, change: impl FnOnce(&mut Control) -> bool) -> bool {
        let from = self.control.earliest();
        self.lights.take_back(from, |f| self.control.beat_at(f));
        change(&mut self.control)
    }
}

thread_local! {
    static DESK: RefCell<Desk> = RefCell::new(Desk {
        document: Document::new(),
        numbers: Vec::new(),
        file: Vec::new(),
        taps: Vec::new(),
        answer: f64::NAN,
        reason: String::new(),
    });
    static MACHINE: RefCell<Option<Machine>> = const { RefCell::new(None) };
}

fn desk<T>(f: impl FnOnce(&mut Desk) -> T) -> T {
    DESK.with_borrow_mut(f)
}

fn document<T>(f: impl FnOnce(&mut Document) -> T) -> T {
    desk(|d| f(&mut d.document))
}

fn with<T>(f: impl FnOnce(&mut Machine) -> T) -> Option<T> {
    MACHINE.with_borrow_mut(|machine| machine.as_mut().map(f))
}

/// A number from the page as a key or a velocity. `None` if it is more than a byte holds. The desk and the engine
/// say themselves which keys there are.
fn small(n: u32) -> Option<u8> {
    u8::try_from(n).ok()
}

/// A time of the page, in milliseconds, as nanoseconds. `None` if it is no time.
fn ns(ms: f64) -> Option<u64> {
    (ms.is_finite() && ms >= 0.0).then(|| (ms * 1e6).round() as u64)
}

fn list(numbers: &mut Vec<f64>, notes: &[Note]) -> usize {
    numbers.clear();
    for note in notes {
        numbers.extend([
            f64::from(note.id),
            note.start as f64,
            note.length as f64,
            f64::from(note.key),
            f64::from(note.velocity),
        ]);
    }
    notes.len()
}

// ───────────── The desk: on the page ─────────────

/// Ticks in a quarter note.
#[unsafe(no_mangle)]
pub extern "C" fn ppq() -> f64 {
    (ROUND / Ticks::from(BEATS)) as f64
}

/// Quarter notes in the round.
#[unsafe(no_mangle)]
pub extern "C" fn beats() -> u32 {
    BEATS
}

/// The slowest tempo, in quarter notes a minute.
#[unsafe(no_mangle)]
pub extern "C" fn slowest() -> u32 {
    TEMPOS.0
}

/// The fastest tempo.
#[unsafe(no_mangle)]
pub extern "C" fn fastest() -> u32 {
    TEMPOS.1
}

/// A note was played: where it begins and how long it is, in ticks, its key and how hard it was struck. False if it
/// is no note of the round or there are too many.
#[unsafe(no_mangle)]
pub extern "C" fn played(start: f64, length: f64, key: u32, velocity: u32) -> bool {
    let (Some(key), Some(velocity)) = (small(key), small(velocity)) else {
        return false;
    };
    if !(start.is_finite() && length.is_finite()) {
        return false;
    }
    document(|d| {
        d.played(start as Ticks, length as Ticks, key, velocity)
            .is_some()
    })
}

/// Turn Tighten: how far every note is moved to its line, in thousandths.
#[unsafe(no_mangle)]
pub extern "C" fn tighten(per_mille: u32) {
    document(|d| d.tighten(per_mille.min(1_000) as u16));
}

/// Other lines: the note between two of them (4, 8, 16 or 32), 1 if three stand in the place of two, and where
/// the second of every two lies, in thousandths from 500 to 750. False if there are no such lines.
#[unsafe(no_mangle)]
pub extern "C" fn lines(note: u32, triplets: u32, swing: u32) -> bool {
    let grid = Grid {
        note: note.min(u32::from(u16::MAX)) as u16,
        triplets: triplets != 0,
        swing: swing.min(1_000) as u16,
    };
    document(|d| d.grid(grid))
}

/// What becomes of a moved note's end: with 0 it keeps its length, with 1 its end.
#[unsafe(no_mangle)]
pub extern "C" fn ends(end: u32) {
    document(|d| d.ends(if end != 0 { Ends::End } else { Ends::Length }));
}

/// Take all notes away. Undo brings them back.
#[unsafe(no_mangle)]
pub extern "C" fn clear() {
    document(Document::clear);
}

/// Take the last change back. False if there is none.
#[unsafe(no_mangle)]
pub extern "C" fn undo() -> bool {
    document(Document::undo)
}

/// Do again what was taken back. False if there is nothing.
#[unsafe(no_mangle)]
pub extern "C" fn redo() -> bool {
    document(Document::redo)
}

/// Where Tighten stands, in thousandths. Undo can move it.
#[unsafe(no_mangle)]
pub extern "C" fn tighten_now() -> u32 {
    document(|d| d.phrase().tighten.into())
}

/// The note between two lines.
#[unsafe(no_mangle)]
pub extern "C" fn lines_now() -> u32 {
    document(|d| d.phrase().grid.note.into())
}

/// Whether the lines are triplets.
#[unsafe(no_mangle)]
pub extern "C" fn triplets_now() -> bool {
    document(|d| d.phrase().grid.triplets)
}

/// The swing, in thousandths.
#[unsafe(no_mangle)]
pub extern "C" fn swing_now() -> u32 {
    document(|d| d.phrase().grid.swing.into())
}

/// Whether a moved note keeps its end.
#[unsafe(no_mangle)]
pub extern "C" fn ends_now() -> bool {
    document(|d| d.phrase().ends == Ends::End)
}

/// Write the notes as they were played and return how many: five numbers each at [`numbers`], which are the note's
/// number, where it begins and how long it is in ticks, its key and how hard it was struck.
#[unsafe(no_mangle)]
pub extern "C" fn played_list() -> usize {
    desk(|d| list(&mut d.numbers, &d.document.phrase().played))
}

/// Write the notes that sound, in the same way. This is also what the engine takes: see [`plan_room`].
#[unsafe(no_mangle)]
pub extern "C" fn sounding() -> usize {
    desk(|d| list(&mut d.numbers, &d.document.view()))
}

/// The numbers of the last [`played_list`] or [`sounding`]. Read them before the next call: it may move them.
#[unsafe(no_mangle)]
pub extern "C" fn numbers() -> *const f64 {
    desk(|d| d.numbers.as_ptr())
}

/// Write the notes that sound as a MIDI file at a tempo and return its length in bytes, or 0 if there is none to
/// write. [`file()`] says where it is.
#[unsafe(no_mangle)]
pub extern "C" fn save_file(tempo: u32) -> usize {
    desk(|d| {
        d.file = midi::save(&d.document.view(), tempo).unwrap_or_default();
        d.file.len()
    })
}

/// The file of the last [`save_file`].
#[unsafe(no_mangle)]
pub extern "C" fn file() -> *const u8 {
    desk(|d| d.file.as_ptr())
}

/// Tap along: a tap lay this many milliseconds after the beat, as the engine's [`after_the_beat`] said. Returns how
/// many more are needed. At 0 the answer is there: see [`along_answer`]. The next tap begins anew.
#[unsafe(no_mangle)]
pub extern "C" fn along_tap(ms: f64) -> usize {
    desk(|d| {
        if d.taps.len() >= along::TAPS {
            d.taps.clear();
        }
        d.taps.push(ms);
        let left = along::TAPS - d.taps.len();
        if left == 0 {
            match along::offset(&d.taps) {
                Ok(ms) => (d.answer, d.reason) = (ms, String::new()),
                Err(reason) => (d.answer, d.reason) = (f64::NAN, reason),
            }
        }
        left
    })
}

/// Forget the taps so far.
#[unsafe(no_mangle)]
pub extern "C" fn along_again() {
    desk(|d| d.taps.clear());
}

/// How many taps make an answer.
#[unsafe(no_mangle)]
pub extern "C" fn along_taps() -> usize {
    along::TAPS
}

/// What the taps said: how many milliseconds after the beat they lay. No number if they said nothing: see
/// [`along_reason`].
#[unsafe(no_mangle)]
pub extern "C" fn along_answer() -> f64 {
    desk(|d| d.answer)
}

/// Why the taps said nothing, as text of [`along_reason_length`] bytes.
#[unsafe(no_mangle)]
pub extern "C" fn along_reason() -> *const u8 {
    desk(|d| d.reason.as_ptr())
}

/// The length of [`along_reason`].
#[unsafe(no_mangle)]
pub extern "C" fn along_reason_length() -> usize {
    desk(|d| d.reason.len())
}

// ───────────── The engine: on the audio thread ─────────────

/// Build the engine at the browser's sample rate. False if it cannot run at that rate.
#[unsafe(no_mangle)]
pub extern "C" fn start(sample_rate: u32) -> bool {
    let (process, ready) = engine::deferred(false);
    // `WebRunner::new` prepares the process, and that sends the control side back.
    let runner = WebRunner::new(process, sample_rate, 2, MAX_FRAMES);
    let Ok(Ok(control)) = ready.try_recv() else {
        return false;
    };
    MACHINE.set(Some(Machine {
        runner,
        control,
        plan: Vec::with_capacity(EACH * MOST_NOTES),
        notes: Vec::with_capacity(MOST_NOTES),
        lights: Lights::default(),
        played: None,
    }));
    true
}

/// Where a channel's rendered frames are. Null before [`start`]. It never moves, but the memory it is in can grow.
#[unsafe(no_mangle)]
pub extern "C" fn output(channel: usize) -> *const f32 {
    with(|m| {
        m.runner
            .planar_out_channel(channel, MAX_FRAMES as usize)
            .map(<[f32]>::as_ptr)
    })
    .flatten()
    .unwrap_or(std::ptr::null())
}

/// Render the next `frames` frames (at most 128).
#[unsafe(no_mangle)]
pub extern "C" fn render(frames: usize) {
    with(|m| {
        // Sending events fails only on notes the engine has already refused.
        let _ = m.control.pump();
        m.runner.render_quantum(frames);
    });
}

/// Room for the notes that sound: five numbers each, as [`sounding`] writes them. Null before [`start`].
#[unsafe(no_mangle)]
pub extern "C" fn plan_room(notes: usize) -> *mut f64 {
    with(|m| {
        m.plan.clear();
        m.plan.resize(EACH * notes.min(MOST_NOTES), 0.0);
        m.plan.as_mut_ptr()
    })
    .unwrap_or(std::ptr::null_mut())
}

/// Play the notes that were written there from now on. False if they are no notes of the round.
#[unsafe(no_mangle)]
pub extern "C" fn plan_set() -> bool {
    with(|m| {
        m.notes.clear();
        for n in m.plan.as_chunks::<EACH>().0 {
            let (Some(key), Some(velocity)) = (small(n[3] as u32), small(n[4] as u32)) else {
                return false;
            };
            m.notes.push(Note {
                id: n[0] as u32,
                start: n[1] as Ticks,
                length: n[2] as Ticks,
                key,
                velocity,
            });
        }
        let notes = std::mem::take(&mut m.notes);
        let taken = m.change(|control| control.apply(&notes).is_ok());
        m.notes = notes;
        taken
    })
    .unwrap_or(false)
}

/// Let the round go, from its beginning.
#[unsafe(no_mangle)]
pub extern "C" fn play() -> bool {
    with(|m| m.change(|control| control.play().is_ok())).unwrap_or(false)
}

/// Stop the round. A key that is down still sounds.
#[unsafe(no_mangle)]
pub extern "C" fn stop() -> bool {
    with(|m| m.change(|control| control.stop().is_ok())).unwrap_or(false)
}

/// Another tempo, in quarter notes a minute. False while there are notes, which were played to this one, and for a
/// tempo that is too slow or too fast.
#[unsafe(no_mangle)]
pub extern "C" fn tempo(bpm: u32) -> bool {
    with(|m| bpm == m.control.tempo() || m.change(|control| control.set_tempo(bpm).is_ok()))
        .unwrap_or(false)
}

/// The beat with 1, or none with 0.
#[unsafe(no_mangle)]
pub extern "C" fn beat(on: u32) -> bool {
    with(|m| m.change(|control| control.set_beat(on != 0).is_ok())).unwrap_or(false)
}

/// The browser said that this frame, counted from the first one rendered, was at the loudspeaker at this time of the
/// page's clock, in milliseconds. A reading that is no frame yet is left out.
#[unsafe(no_mangle)]
pub extern "C" fn clock(frame: f64, ms: f64) {
    if let Some(ns) = ns(ms).filter(|_| frame.is_finite() && frame >= 0.0) {
        with(|m| m.control.at_the_device(frame.round() as u64, ns));
    }
}

/// By ear: the notes lie this many milliseconds late, so every key is taken that much earlier. False if it is no
/// number or more than a second either way.
#[unsafe(no_mangle)]
pub extern "C" fn offset(ms: f64) -> bool {
    with(|m| m.control.offset(ms)).unwrap_or(false)
}

/// A key went down at a time of the page's clock, in milliseconds. It sounds from the next block on. False when
/// there is no such key or time, or too many keys are waiting.
#[unsafe(no_mangle)]
pub extern "C" fn key_down(key: u32, velocity: u32, ms: f64) -> bool {
    let (Some(key), Some(velocity), Some(ns)) = (small(key), small(velocity), ns(ms)) else {
        return false;
    };
    with(|m| m.control.press(key, velocity, ns)).unwrap_or(false)
}

/// The key came up at a time of the page's clock. True if a note was played, which is so if the round went all the
/// while: then [`played_start`], [`played_length`] and [`played_velocity`] say which.
#[unsafe(no_mangle)]
pub extern "C" fn key_up(key: u32, ms: f64) -> bool {
    let (Some(key), Some(ns)) = (small(key), ns(ms)) else {
        return false;
    };
    with(|m| {
        m.played = m.control.let_go(key, ns);
        m.played.is_some()
    })
    .unwrap_or(false)
}

/// The tick on which the note of the last [`key_up`] begins.
#[unsafe(no_mangle)]
pub extern "C" fn played_start() -> f64 {
    with(|m| m.played.map(|note| note.start as f64))
        .flatten()
        .unwrap_or(f64::NAN)
}

/// How long it is, in ticks.
#[unsafe(no_mangle)]
pub extern "C" fn played_length() -> f64 {
    with(|m| m.played.map(|note| note.length as f64))
        .flatten()
        .unwrap_or(f64::NAN)
}

/// How hard it was struck.
#[unsafe(no_mangle)]
pub extern "C" fn played_velocity() -> u32 {
    with(|m| m.played.map(|note| note.velocity.into()))
        .flatten()
        .unwrap_or(0)
}

/// Tap along: how many milliseconds after the nearest beat a key that is down was heard. No number if it is not
/// down or the round does not go.
#[unsafe(no_mangle)]
pub extern "C" fn after_the_beat(key: u32) -> f64 {
    with(|m| {
        let tick = m.control.pressed_at(small(key)?)?;
        Some(along::after_the_beat(tick, m.control.tempo()))
    })
    .flatten()
    .unwrap_or(f64::NAN)
}

/// Notes that the audio side refused, began late or dropped. It should stay 0.
#[unsafe(no_mangle)]
pub extern "C" fn trouble() -> f64 {
    with(|m| m.control.stats().trouble as f64).unwrap_or(0.0)
}

/// Go to the next beat that begins within 50 ms, for the page's playhead: see [`light_step`] and [`light_frame`].
/// Call it until it says false. After a change, beats from [`light_frame`] on are told again.
#[unsafe(no_mangle)]
pub extern "C" fn next_light() -> bool {
    with(|m| {
        let until = m.control.now() + u64::from(m.control.rate() / 20);
        m.lights.next(until, |f| m.control.beat_at(f))
    })
    .unwrap_or(false)
}

/// The beat told last: the quarter note of the round, from 0, or -1 when the round does not go.
#[unsafe(no_mangle)]
pub extern "C" fn light_step() -> i32 {
    with(|m| m.lights.step()).unwrap_or(DARK)
}

/// The frame it begins on, counted from the first frame rendered.
#[unsafe(no_mangle)]
pub extern "C" fn light_frame() -> f64 {
    with(|m| m.lights.frame() as f64).unwrap_or(0.0)
}

// ───────────── For callers in Rust ─────────────
//
// A test in Rust cannot read or write through the pointers above without unsafe code, so these do it.

/// What the page does after every change at its desk: give the engine the notes that sound.
pub fn hand_over() -> bool {
    let count = sounding();
    let numbers = desk(|d| d.numbers.clone());
    if plan_room(count).is_null() {
        return false;
    }
    with(|m| {
        let room = m.plan.len();
        m.plan.copy_from_slice(&numbers[..room]);
    });
    plan_set()
}

/// The numbers of the last [`played_list`] or [`sounding`].
pub fn listed() -> Vec<f64> {
    desk(|d| d.numbers.clone())
}

/// What a worklet reads after [`render`]: one side of the last `frames` frames.
pub fn heard(channel: usize, frames: usize) -> Vec<f32> {
    with(|m| {
        m.runner
            .planar_out_channel(channel, frames)
            .map(<[f32]>::to_vec)
    })
    .flatten()
    .unwrap_or_default()
}

/// The file of the last [`save_file`].
pub fn saved_file() -> Vec<u8> {
    desk(|d| d.file.clone())
}

/// Why the taps said nothing.
pub fn along_said() -> String {
    desk(|d| d.reason.clone())
}
