//! The sampler behind plain exported functions, for an AudioWorklet and for the page itself.
//!
//! The browser's audio thread runs one instance of this module: [`render`] is its callback, and the other functions of the
//! first part are called between two callbacks. The page runs a second instance, which reads files, draws them and finds
//! loops. The samples travel from one to the other in pieces, and how they are played as ten numbers.

// Exporting a function under a fixed name is the only thing here that Rust calls unsafe.
#![expect(unsafe_code, reason = "exported names; there is no unsafe block")]

use std::cell::RefCell;
use std::sync::Arc;

use aethergate_web::WebRunner;
use sampler::demo;
use sampler::engine::{self, Control, Report};
use sampler::patch::{NUMBERS, Patch};
use sampler::sound::{PIECE, Reader, Sound};

/// The most frames [`render`] does at once: what browsers ask a worklet for.
const MAX_FRAMES: u32 = 128;

// ───────────── On the audio thread ─────────────

struct Machine {
    runner: WebRunner,
    control: Control,
    /// A sound while it arrives, and where its next piece is put first.
    arriving: Option<Sound>,
    piece: [Vec<f32>; 2],
    /// The sound that is played, for bringing a patch into its range.
    sound: Option<Arc<Sound>>,
    numbers: [f64; NUMBERS],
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
        sound: None,
        numbers: [0.0; NUMBERS],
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

/// Where to write how the sound is played: ten numbers, as [`numbers`] has them.
#[unsafe(no_mangle)]
pub extern "C" fn patch_room() -> *mut f64 {
    with(|m| m.numbers.as_mut_ptr()).unwrap_or(std::ptr::null_mut())
}

/// That was the last piece, and how it is played was written. The next keys play this sound.
#[unsafe(no_mangle)]
pub extern "C" fn complete() -> bool {
    with(|m| {
        let sound = Arc::new(m.arriving.take()?);
        let patch = Patch::from_numbers(&m.numbers, &sound);
        m.sound = Some(Arc::clone(&sound));
        m.control.set_sound(sound, patch).ok()
    })
    .flatten()
    .is_some()
}

/// How the sound is played was written again. The next keys play it like that.
#[unsafe(no_mangle)]
pub extern "C" fn set_patch() -> bool {
    with(|m| {
        let patch = Patch::from_numbers(&m.numbers, m.sound.as_deref()?);
        m.control.set_patch(patch).ok()
    })
    .flatten()
    .is_some()
}

/// A key goes down. `velocity` is 0 to 1.
#[unsafe(no_mangle)]
pub extern "C" fn press(key: u32, velocity: f32) -> bool {
    order(|c| c.press(key.min(127) as u8, velocity))
}

/// A key goes up.
#[unsafe(no_mangle)]
pub extern "C" fn let_go(key: u32) -> bool {
    order(|c| c.let_go(key.min(127) as u8))
}

/// Play the tune from its beginning, again and again.
#[unsafe(no_mangle)]
pub extern "C" fn play() -> bool {
    order(Control::play)
}

/// Stop it.
#[unsafe(no_mangle)]
pub extern "C" fn stop() -> bool {
    order(Control::stop)
}

/// Go to the next report of the engine: see [`light_step`], [`light_frame`] and [`light_key`]. Call it until it says false.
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

/// The place in the tune, counted in changes, or −1 when it stops.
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

/// One of the keys that the tune holds from there on, by its place from 0. After the last one it is 0.
#[unsafe(no_mangle)]
pub extern "C" fn light_key(place: usize) -> u32 {
    report()
        .and_then(|r| r.keys.get(place).copied())
        .unwrap_or(0)
        .into()
}

// ───────────── On the page's own thread ─────────────

struct Desk {
    bytes: Vec<u8>,
    reader: Option<Reader>,
    sound: Option<Sound>,
    numbers: [f64; NUMBERS],
    view: Vec<[f32; 2]>,
    text: String,
}

impl Desk {
    const fn new() -> Desk {
        Desk {
            bytes: Vec::new(),
            reader: None,
            sound: None,
            numbers: [0.0; NUMBERS],
            view: Vec::new(),
            text: String::new(),
        }
    }
}

fn desk<T>(f: impl FnOnce(&mut Desk) -> T) -> T {
    DESK.with_borrow_mut(f)
}

/// Take one of the three sounds. Its name is in [`text`] then, and how it is played in [`numbers`].
#[unsafe(no_mangle)]
pub extern "C" fn demo_sound(number: usize) {
    desk(|d| {
        let (sound, patch) = demo::sound(number);
        d.text.clone_from(&sound.name);
        d.numbers = patch.numbers();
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
            let sound = reader.into_sound();
            d.numbers = Patch::whole(&sound).numbers();
            d.sound = Some(sound);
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

/// Look at the frames from `from` up to `to` in this many columns. Returns where they are: for each the lowest and the
/// highest sample.
#[unsafe(no_mangle)]
pub extern "C" fn view(from: usize, to: usize, columns: usize) -> *const f32 {
    desk(|d| {
        d.view.clear();
        d.view.resize(columns, [0.0; 2]);
        if let Some(sound) = &d.sound {
            sound.view(from, to, &mut d.view);
        }
        d.view.as_ptr().cast()
    })
}

/// Where the ten numbers are that say how the sound is played: its own key, the fine tuning, the start and the end,
/// whether it loops, the loop's start and end, the crossfade, attack and release. Write them here and call [`settle`].
#[unsafe(no_mangle)]
pub extern "C" fn numbers() -> *mut f64 {
    desk(|d| d.numbers.as_mut_ptr())
}

/// Bring the numbers to where the sound has something.
#[unsafe(no_mangle)]
pub extern "C" fn settle() {
    desk(|d| {
        if let Some(sound) = &d.sound {
            d.numbers = Patch::from_numbers(&d.numbers, sound).numbers();
        }
    });
}

/// Move the end of the loop to where it is heard least.
#[unsafe(no_mangle)]
pub extern "C" fn find_loop() {
    desk(|d| {
        if let Some(sound) = &d.sound {
            let patch = Patch::from_numbers(&d.numbers, sound);
            d.numbers = patch.find_loop(sound).numbers();
        }
    });
}
