//! The slow-downer behind plain exported functions, for an AudioWorklet and for the page itself.
//!
//! The browser's audio thread runs one instance of this module: [`render`] is its callback, and the other functions of the
//! first part are called between two callbacks. The page runs a second instance, which reads files and draws them. So
//! reading never keeps the audio thread waiting. The samples travel from one to the other in pieces.

// Exporting a function under a fixed name is the only thing here that Rust calls unsafe.
#![expect(unsafe_code, reason = "exported names; there is no unsafe block")]

use std::cell::RefCell;

use aethergate_web::WebRunner;
use slow_downer::demo;
use slow_downer::engine::{self, Control, Join, Now, Report, Training};
use slow_downer::song::{PIECE, Reader, Song};

/// The most frames [`render`] does at once: what browsers ask a worklet for.
const MAX_FRAMES: u32 = 128;

// ───────────── On the audio thread ─────────────

struct Machine {
    runner: WebRunner,
    control: Control,
    /// The song while it arrives, and where its next piece is put first.
    arriving: Option<Song>,
    piece: [Vec<f32>; 2],
    report: Option<Report>,
    reports: i32,
}

thread_local! {
    static MACHINE: RefCell<Option<Machine>> = const { RefCell::new(None) };
    static DESK: RefCell<Desk> = const { RefCell::new(Desk::new()) };
}

fn with<T>(f: impl FnOnce(&mut Machine) -> T) -> Option<T> {
    MACHINE.with_borrow_mut(|machine| machine.as_mut().map(f))
}

fn order(f: impl FnOnce(&mut Control) -> Result<(), String>) -> bool {
    with(|m| f(&mut m.control).is_ok()).unwrap_or(false)
}

/// Build the engine at the browser's sample rate. False if it cannot run at that rate.
#[unsafe(no_mangle)]
pub extern "C" fn start(sample_rate: u32) -> bool {
    let (process, ready) = engine::deferred(Join::Smooth);
    // `WebRunner::new` prepares the process, and that sends the control side back.
    let runner = WebRunner::new(process, sample_rate, 2, MAX_FRAMES);
    let Ok(Ok(control)) = ready.try_recv() else {
        return false;
    };
    MACHINE.set(Some(Machine {
        runner,
        control,
        arriving: None,
        piece: [vec![0.0; PIECE], vec![0.0; PIECE]],
        report: None,
        reports: 0,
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
    with(|m| m.runner.render_quantum(frames));
}

/// Make room for a song of this many frames, at the engine's own rate. Its pieces follow, by [`arrived`].
#[unsafe(no_mangle)]
pub extern "C" fn expect(channels: usize, frames: usize) {
    with(|m| m.arriving = Some(Song::with_room(m.control.rate(), channels, frames)));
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
        if let Some(song) = &mut m.arriving {
            let frames = frames.min(PIECE);
            song.push([&m.piece[0][..frames], &m.piece[1][..frames]]);
        }
    });
}

/// That was the last piece. The song can be played.
#[unsafe(no_mangle)]
pub extern "C" fn complete() -> bool {
    with(|m| {
        let song = m.arriving.take()?;
        m.control.set_song(song).ok()
    })
    .flatten()
    .is_some()
}

/// Play on from where it stands.
#[unsafe(no_mangle)]
pub extern "C" fn play() -> bool {
    order(Control::play)
}

/// Stand still.
#[unsafe(no_mangle)]
pub extern "C" fn pause() -> bool {
    order(Control::pause)
}

/// Go to a frame of the song.
#[unsafe(no_mangle)]
pub extern "C" fn seek(at: usize) -> bool {
    order(|c| c.seek(at))
}

/// Play at this speed. 1 is the song's own.
#[unsafe(no_mangle)]
pub extern "C" fn set_speed(speed: f64) -> bool {
    order(|c| c.set_speed(speed))
}

/// Play this many semitones higher, or lower.
#[unsafe(no_mangle)]
pub extern "C" fn set_pitch(semitones: i32) -> bool {
    order(|c| c.set_pitch(semitones))
}

/// Repeat from one frame up to another. Two equal frames end that.
#[unsafe(no_mangle)]
pub extern "C" fn set_part(from: usize, to: usize) -> bool {
    order(|c| c.set_part((from < to).then_some((from, to))))
}

/// Get faster by `step` each time the part begins again, until the speed is `goal`. A step of 0 ends that.
#[unsafe(no_mangle)]
pub extern "C" fn set_training(step: f64, goal: f64) -> bool {
    order(|c| c.set_training(Training { step, goal }))
}

/// Go to the next report of the engine: see [`light_step`], [`light_frame`], [`place`], [`speed`] and [`rounds`]. Call it
/// until it says false.
#[unsafe(no_mangle)]
pub extern "C" fn next_light() -> bool {
    with(|m| {
        m.report = m.control.report();
        // The page looks at a report only if its number is new.
        m.reports = m.reports % 1_000_000 + 1;
        m.report.is_some()
    })
    .unwrap_or(false)
}

fn report() -> Option<Report> {
    with(|m| m.report).flatten()
}

/// A number from 1 up, another one for each report, if it plays from the reported frame on. −1 if it stands.
#[unsafe(no_mangle)]
pub extern "C" fn light_step() -> i32 {
    match report().map(|r| r.now) {
        Some(Now::Playing) => with(|m| m.reports).unwrap_or(1),
        _ => -1,
    }
}

/// Whether it stands because the song is over.
#[unsafe(no_mangle)]
pub extern "C" fn ended() -> bool {
    report().is_some_and(|r| r.now == Now::Ended)
}

/// The output frame of the report. With none it is infinite: a report is made when its sound is, so none is ever taken
/// back.
#[unsafe(no_mangle)]
pub extern "C" fn light_frame() -> f64 {
    report().map_or(f64::INFINITY, |r| r.frame as f64)
}

/// The place in the song, in its frames.
#[unsafe(no_mangle)]
pub extern "C" fn place() -> f64 {
    report().map_or(0.0, |r| r.at)
}

/// The speed from there on.
#[unsafe(no_mangle)]
pub extern "C" fn speed() -> f64 {
    report().map_or(1.0, |r| r.speed)
}

/// How many times the part has begun again. (Not `round`: Rust's own rounding calls a function of that name, and would
/// get this one.)
#[unsafe(no_mangle)]
pub extern "C" fn rounds() -> u32 {
    report().map_or(0, |r| r.round)
}

// ───────────── On the page's own thread ─────────────

struct Desk {
    bytes: Vec<u8>,
    reader: Option<Reader>,
    song: Option<Song>,
    view: Vec<[f32; 2]>,
    text: String,
}

impl Desk {
    const fn new() -> Desk {
        Desk {
            bytes: Vec::new(),
            reader: None,
            song: None,
            view: Vec::new(),
            text: String::new(),
        }
    }
}

fn desk<T>(f: impl FnOnce(&mut Desk) -> T) -> T {
    DESK.with_borrow_mut(f)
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

/// Take the demo solo as the file.
#[unsafe(no_mangle)]
pub extern "C" fn demo_file() {
    desk(|d| d.bytes = demo::file());
}

/// Read the header of the file. If it is false, [`text`] says why, and the song that was open stays.
#[unsafe(no_mangle)]
pub extern "C" fn open_file() -> bool {
    desk(|d| match Reader::open(std::mem::take(&mut d.bytes)) {
        Ok(reader) => {
            // Its memory first: two long songs may not fit.
            (d.song, d.reader) = (None, Some(reader));
            true
        }
        Err(why) => {
            d.text = why;
            false
        }
    })
}

/// Read the next piece of it. False when the song is complete: then [`rate`], [`channels`] and [`frames`] are its own.
#[unsafe(no_mangle)]
pub extern "C" fn read_piece() -> bool {
    desk(|d| {
        if d.reader.as_mut().is_some_and(Reader::piece) {
            return true;
        }
        if let Some(reader) = d.reader.take() {
            d.song = Some(reader.into_song());
        }
        false
    })
}

/// Where the text of the last refusal is.
#[unsafe(no_mangle)]
pub extern "C" fn text() -> *const u8 {
    desk(|d| d.text.as_ptr())
}

/// How many bytes it has.
#[unsafe(no_mangle)]
pub extern "C" fn text_bytes() -> usize {
    desk(|d| d.text.len())
}

/// The song's sample rate.
#[unsafe(no_mangle)]
pub extern "C" fn rate() -> u32 {
    desk(|d| d.song.as_ref().map_or(0, Song::hertz))
}

/// Its channels, 1 or 2.
#[unsafe(no_mangle)]
pub extern "C" fn channels() -> usize {
    desk(|d| d.song.as_ref().map_or(0, |song| song.samples().len()))
}

/// Its length in frames.
#[unsafe(no_mangle)]
pub extern "C" fn frames() -> usize {
    desk(|d| d.song.as_ref().map_or(0, |song| song.samples()[0].len()))
}

/// Where a channel's samples are.
#[unsafe(no_mangle)]
pub extern "C" fn sound_samples(channel: usize) -> *const f32 {
    desk(|d| {
        let song = d.song.as_ref();
        song.and_then(|song| song.samples().get(channel))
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
        if let Some(song) = &d.song {
            song.view(from, to, &mut d.view);
        }
        d.view.as_ptr().cast()
    })
}
