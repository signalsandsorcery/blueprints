//! The pedalboard behind plain exported functions, for an AudioWorklet and for the page itself.
//!
//! The browser's audio thread runs one instance of this module: [`render`] is its callback, and the other functions of the
//! first part are called between two callbacks. The page runs a second instance, which knows the knobs and reads files.
//! The samples travel from one to the other in pieces.

// Exporting a function under a fixed name is the only thing here that Rust calls unsafe.
#![expect(unsafe_code, reason = "exported names; there is no unsafe block")]

use std::cell::RefCell;
use std::sync::Arc;

use aethergate_web::WebRunner;
use pedalboard::demo;
use pedalboard::engine::{self, Control, Report};
use pedalboard::pedal::{Kind, Knob};
use pedalboard::sound::{PIECE, Reader, Sound};

/// The most frames [`render`] does at once: what browsers ask a worklet for.
const MAX_FRAMES: u32 = 128;

/// A pedal by its number, in the order in which the board begins.
fn kind(number: i32) -> Option<Kind> {
    Kind::ALL.get(usize::try_from(number).ok()?).copied()
}

// ───────────── On the audio thread ─────────────

struct Machine {
    runner: WebRunner,
    control: Control,
    /// A sound while it arrives, and where its next piece is put first.
    arriving: Option<Sound>,
    piece: [Vec<f32>; 2],
    report: Option<Report>,
}

thread_local! {
    static MACHINE: RefCell<Option<Box<Machine>>> = const { RefCell::new(None) };
    static DESK: RefCell<Desk> = const { RefCell::new(Desk::new()) };
}

fn with<T>(f: impl FnOnce(&mut Machine) -> T) -> Option<T> {
    MACHINE.with_borrow_mut(|machine| machine.as_deref_mut().map(f))
}

fn order(f: impl FnOnce(&mut Control) -> Result<(), String>) -> bool {
    with(|m| f(&mut m.control).is_ok()).unwrap_or(false)
}

/// Build the engine at the browser's sample rate. False if it cannot run at that rate.
#[unsafe(no_mangle)]
pub extern "C" fn start(sample_rate: u32) -> bool {
    let (process, ready) = engine::deferred();
    // `WebRunner::new` prepares the process, and that sends the control side back.
    let runner = WebRunner::new(process, sample_rate, 2, MAX_FRAMES);
    let Ok(Ok(control)) = ready.try_recv() else {
        return false;
    };
    MACHINE.set(Some(Box::new(Machine {
        runner,
        control,
        arriving: None,
        piece: [vec![0.0; PIECE], vec![0.0; PIECE]],
        report: None,
    })));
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
    with(|m| m.runner.render_quantum(frames));
}

/// Make room for a sound of this many frames, at its own sample rate. Its pieces follow, by [`arrived`].
#[unsafe(no_mangle)]
pub extern "C" fn expect(rate: u32, channels: usize, frames: usize) {
    with(|m| m.arriving = Some(Sound::with_room(rate, channels, frames)));
}

/// Where to write a channel of the next piece: [`piece_frames`] frames at most.
#[unsafe(no_mangle)]
pub extern "C" fn landing(channel: usize) -> *mut f32 {
    with(|m| m.piece[channel.min(1)].as_mut_ptr()).unwrap_or(std::ptr::null_mut())
}

/// The most frames a piece can have.
#[unsafe(no_mangle)]
pub extern "C" fn piece_frames() -> usize {
    PIECE
}

/// A piece of this many frames was written.
#[unsafe(no_mangle)]
pub extern "C" fn arrived(frames: usize) {
    with(|m| {
        if let Some(sound) = &mut m.arriving {
            let frames = frames.min(PIECE);
            sound.push([&m.piece[0][..frames], &m.piece[1][..frames]]);
        }
    });
}

/// That was the last piece. The sound is played from now on.
#[unsafe(no_mangle)]
pub extern "C" fn complete() -> bool {
    with(|m| {
        let sound = Arc::new(m.arriving.take()?);
        m.control.set_sound(sound).ok()
    })
    .flatten()
    .is_some()
}

/// Turn a knob of a pedal, counted from 1, or switch the pedal with number 0.
#[unsafe(no_mangle)]
pub extern "C" fn set(pedal: i32, knob: usize, value: f32) -> bool {
    kind(pedal).is_some_and(|kind| order(|c| c.set(kind, knob, value)))
}

/// Put these pedals on the board in this order; −1 for none. It allocates, so it is called between two callbacks. Call
/// [`tend`] after it until that says false.
#[unsafe(no_mangle)]
pub extern "C" fn arrange(first: i32, second: i32, third: i32, fourth: i32) -> bool {
    let wanted: Vec<Kind> = [first, second, third, fourth]
        .into_iter()
        .filter_map(kind)
        .collect();
    order(|c| c.arrange(&wanted))
}

/// Go on with a new order. True as long as there is more to do.
#[unsafe(no_mangle)]
pub extern "C" fn tend() -> bool {
    with(|m| m.control.tend().unwrap_or(false)).unwrap_or(false)
}

/// Cables that were cut with no fade since the start: 0.
#[unsafe(no_mangle)]
pub extern "C" fn cut() -> u32 {
    with(|m| m.control.cut()).unwrap_or(0)
}

/// Play the sound from its beginning, again and again.
#[unsafe(no_mangle)]
pub extern "C" fn play() -> bool {
    order(Control::play)
}

/// Stop it.
#[unsafe(no_mangle)]
pub extern "C" fn stop() -> bool {
    order(Control::stop)
}

/// Go to the next report of the engine: see [`light_step`] and [`light_frame`]. Call it until it says false.
#[unsafe(no_mangle)]
pub extern "C" fn next_light() -> bool {
    with(|m| {
        m.report = m.control.report();
        m.report.is_some()
    })
    .unwrap_or(false)
}

fn report() -> Option<Report> {
    with(|m| m.report).flatten()
}

/// The part of the sound that is played from there on, 0 to 15, or −1 when it stops.
#[unsafe(no_mangle)]
pub extern "C" fn light_step() -> i32 {
    report().map_or(-1, |r| r.step)
}

/// The output frame of the report. With none it is infinite: a report is made when its sound is, so none is ever taken
/// back.
#[unsafe(no_mangle)]
pub extern "C" fn light_frame() -> f64 {
    report().map_or(f64::INFINITY, |r| r.frame as f64)
}

// ───────────── On the page's own thread ─────────────

struct Desk {
    bytes: Vec<u8>,
    reader: Option<Reader>,
    sound: Option<Sound>,
    text: String,
}

impl Desk {
    const fn new() -> Desk {
        Desk {
            bytes: Vec::new(),
            reader: None,
            sound: None,
            text: String::new(),
        }
    }
}

fn desk<T>(f: impl FnOnce(&mut Desk) -> T) -> T {
    DESK.with_borrow_mut(f)
}

/// Put a pedal's name into [`text`]. False if there is no such pedal.
#[unsafe(no_mangle)]
pub extern "C" fn pedal(number: i32) -> bool {
    let name = kind(number).map(Kind::name);
    desk(|d| d.text = name.unwrap_or("").into());
    name.is_some()
}

fn knob_of(pedal: i32, knob: usize) -> Option<&'static Knob> {
    kind(pedal)?.knobs().get(knob.checked_sub(1)?)
}

/// Put a knob's name and its unit into [`text`], with a line break in between. False if there is no such knob.
#[unsafe(no_mangle)]
pub extern "C" fn knob(pedal: i32, knob: usize) -> bool {
    let found = knob_of(pedal, knob);
    desk(|d| {
        d.text = found.map_or(String::new(), |k| format!("{}\n{}", k.name, k.unit));
    });
    found.is_some()
}

/// The least a knob can be set to.
#[unsafe(no_mangle)]
pub extern "C" fn knob_least(pedal: i32, knob: usize) -> f32 {
    knob_of(pedal, knob).map_or(0.0, |k| k.least)
}

/// The most.
#[unsafe(no_mangle)]
pub extern "C" fn knob_most(pedal: i32, knob: usize) -> f32 {
    knob_of(pedal, knob).map_or(0.0, |k| k.most)
}

/// Where it stands at first.
#[unsafe(no_mangle)]
pub extern "C" fn knob_home(pedal: i32, knob: usize) -> f32 {
    knob_of(pedal, knob).map_or(0.0, |k| k.home)
}

/// Take one of the three riffs. Its name is in [`text`] then.
#[unsafe(no_mangle)]
pub extern "C" fn demo_sound(number: usize) {
    desk(|d| {
        let sound = demo::riff(number);
        d.text.clone_from(&sound.name);
        d.sound = Some(sound);
    });
}

/// Make room for a file's bytes, and say where to write them.
#[unsafe(no_mangle)]
pub extern "C" fn file_room(bytes: usize) -> *mut u8 {
    desk(|d| {
        d.reader = None;
        d.bytes = vec![0; bytes];
        d.bytes.as_mut_ptr()
    })
}

/// Read the header of the file. If it is false, [`text`] says why, and the sound that was open stays.
#[unsafe(no_mangle)]
pub extern "C" fn open_file() -> bool {
    desk(|d| match Reader::open(std::mem::take(&mut d.bytes)) {
        Ok(reader) => {
            // Its memory first: two long sounds may not fit.
            (d.sound, d.reader) = (None, Some(reader));
            true
        }
        Err(why) => {
            d.text = why;
            false
        }
    })
}

/// Read the next piece of it. False when the sound is complete.
#[unsafe(no_mangle)]
pub extern "C" fn read_piece() -> bool {
    desk(|d| {
        if d.reader.as_mut().is_some_and(Reader::piece) {
            return true;
        }
        if let Some(reader) = d.reader.take() {
            d.sound = Some(reader.into_sound());
        }
        false
    })
}

/// Where the text is.
#[unsafe(no_mangle)]
pub extern "C" fn text() -> *const u8 {
    desk(|d| d.text.as_ptr())
}

/// How many bytes it has.
#[unsafe(no_mangle)]
pub extern "C" fn text_bytes() -> usize {
    desk(|d| d.text.len())
}

/// The sound's sample rate.
#[unsafe(no_mangle)]
pub extern "C" fn rate() -> u32 {
    desk(|d| d.sound.as_ref().map_or(0, Sound::hertz))
}

/// Its channels, 1 or 2.
#[unsafe(no_mangle)]
pub extern "C" fn channels() -> usize {
    desk(|d| d.sound.as_ref().map_or(0, |sound| sound.samples().len()))
}

/// Its length in frames.
#[unsafe(no_mangle)]
pub extern "C" fn frames() -> usize {
    desk(|d| d.sound.as_ref().map_or(0, |sound| sound.samples()[0].len()))
}

/// Where a channel's samples are.
#[unsafe(no_mangle)]
pub extern "C" fn sound_samples(channel: usize) -> *const f32 {
    desk(|d| {
        let sound = d.sound.as_ref();
        sound
            .and_then(|sound| sound.samples().get(channel))
            .map_or(std::ptr::null(), |samples| samples.as_ptr())
    })
}
