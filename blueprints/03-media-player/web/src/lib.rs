//! The player behind plain exported functions, for an AudioWorklet and for the page itself.
//!
//! The browser's audio thread runs one instance of this module: [`render`] is its callback, and the other functions of the
//! first part are called between two callbacks. The page runs a second instance to read files: [`open_file`] and what
//! follows it. So decoding never keeps the audio thread waiting. A file's samples travel from one to the other in pieces.

// Exporting a function under a fixed name is the only thing here that Rust calls unsafe.
#![expect(unsafe_code, reason = "exported names; there is no unsafe block")]

use std::cell::RefCell;

use aethergate_web::WebRunner;
use media_player::demo;
use media_player::engine::{self, Control, Now, Report};
use media_player::track::{PIECE, Reader, Scan, Track};

/// The most frames [`render`] does at once: what browsers ask a worklet for.
const MAX_FRAMES: u32 = 128;

// ───────────── On the audio thread ─────────────

struct Machine {
    runner: WebRunner,
    control: Control,
    /// A track that is arriving, and where its next piece is put first.
    arriving: Option<(u32, Track)>,
    piece: [Vec<f32>; 2],
    report: Option<Report>,
}

thread_local! {
    static MACHINE: RefCell<Option<Machine>> = const { RefCell::new(None) };
    static READING: RefCell<Reading> = const { RefCell::new(Reading::new()) };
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
    let (process, ready) = engine::deferred();
    // `WebRunner::new` prepares the process, and that sends the control side back.
    let runner = WebRunner::new(process, sample_rate, 2, MAX_FRAMES);
    let Ok(control) = ready.try_recv() else {
        return false;
    };
    MACHINE.set(Some(Machine {
        runner,
        control,
        arriving: None,
        piece: [vec![0.0; PIECE], vec![0.0; PIECE]],
        report: None,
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

/// Make room for a track of this many frames. Its pieces follow, by [`arrived`].
#[unsafe(no_mangle)]
pub extern "C" fn expect(id: u32, rate: u32, channels: usize, frames: usize) {
    with(|m| m.arriving = Some((id, Track::with_room(rate, channels, frames))));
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
        if let Some((_, track)) = &mut m.arriving {
            let frames = frames.min(PIECE);
            track.push([&m.piece[0][..frames], &m.piece[1][..frames]]);
        }
    });
}

/// That was the last piece. The track can be played.
#[unsafe(no_mangle)]
pub extern "C" fn complete() -> bool {
    with(|m| {
        m.arriving
            .take()
            .map(|(id, track)| m.control.add(id, track))
    })
    .flatten()
    .is_some()
}

/// Forget a track. If it plays, it plays on.
#[unsafe(no_mangle)]
pub extern "C" fn forget(id: u32) {
    with(|m| m.control.remove(id));
}

/// Make this the track, from frame `at` of it.
#[unsafe(no_mangle)]
pub extern "C" fn switch_to(id: u32, gain: f32, at: usize) -> bool {
    order(|c| c.switch(id, gain, at))
}

/// Say what comes after it, with no gap.
#[unsafe(no_mangle)]
pub extern "C" fn set_next(id: u32, gain: f32) -> bool {
    order(|c| c.set_next(id, gain))
}

/// Nothing comes after it.
#[unsafe(no_mangle)]
pub extern "C" fn no_next() -> bool {
    order(Control::no_next)
}

/// Play on from where it stands.
#[unsafe(no_mangle)]
pub extern "C" fn play() -> bool {
    order(Control::play)
}

/// Stand still.
#[unsafe(no_mangle)]
pub extern "C" fn stop() -> bool {
    order(Control::pause)
}

/// Go to a frame of the track.
#[unsafe(no_mangle)]
pub extern "C" fn seek(at: usize) -> bool {
    order(|c| c.seek(at))
}

/// Repeat from one frame up to another. Two equal frames end the loop.
#[unsafe(no_mangle)]
pub extern "C" fn set_loop(from: usize, to: usize) -> bool {
    order(|c| c.set_loop((from < to).then_some((from, to))))
}

/// Play the track at another level.
#[unsafe(no_mangle)]
pub extern "C" fn set_gain(gain: f32) -> bool {
    order(|c| c.set_gain(gain))
}

/// Go to the next report of the engine: see [`light_step`], [`light_frame`], [`track`] and [`place`]. Call it until it
/// says false.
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

/// 1 if it plays from the reported frame on, −1 if it stands.
#[unsafe(no_mangle)]
pub extern "C" fn light_step() -> i32 {
    match report().map(|r| r.now) {
        Some(Now::Playing) => 1,
        _ => -1,
    }
}

/// Whether it stands because the last track is over.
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

/// The track of the report.
#[unsafe(no_mangle)]
pub extern "C" fn track() -> u32 {
    report().map_or(0, |r| r.id)
}

/// The place in the track, in its own frames.
#[unsafe(no_mangle)]
pub extern "C" fn place() -> usize {
    report().map_or(0, |r| r.at)
}

// ───────────── On the page's own thread ─────────────

struct Reading {
    bytes: Vec<u8>,
    reader: Option<Reader>,
    scan: Option<Scan>,
    piece: [Vec<f32>; 2],
    text: String,
    demo: [Vec<u8>; demo::FILES],
}

impl Reading {
    const fn new() -> Reading {
        Reading {
            bytes: Vec::new(),
            reader: None,
            scan: None,
            piece: [Vec::new(), Vec::new()],
            text: String::new(),
            demo: [const { Vec::new() }; demo::FILES],
        }
    }

    fn open(&mut self) -> Result<(), String> {
        let reader = Reader::open(std::mem::take(&mut self.bytes))?;
        self.scan = Some(Scan::new(reader.rate(), reader.channels())?);
        self.reader = Some(reader);
        Ok(())
    }
}

fn reading<T>(f: impl FnOnce(&mut Reading) -> T) -> T {
    READING.with_borrow_mut(f)
}

/// Make room for a file's bytes, and say where to write them.
#[unsafe(no_mangle)]
pub extern "C" fn file_room(bytes: usize) -> *mut u8 {
    reading(|r| {
        (r.reader, r.scan) = (None, None);
        r.bytes = vec![0; bytes];
        r.bytes.as_mut_ptr()
    })
}

/// Read the header of the file written there. If it is false, [`text`] says why.
#[unsafe(no_mangle)]
pub extern "C" fn open_file() -> bool {
    reading(|r| match r.open() {
        Ok(()) => true,
        Err(why) => {
            r.text = why;
            false
        }
    })
}

/// Where the text of the last refusal is.
#[unsafe(no_mangle)]
pub extern "C" fn text() -> *const u8 {
    reading(|r| r.text.as_ptr())
}

/// How many bytes it has.
#[unsafe(no_mangle)]
pub extern "C" fn text_bytes() -> usize {
    reading(|r| r.text.len())
}

/// The open file's sample rate.
#[unsafe(no_mangle)]
pub extern "C" fn file_rate() -> u32 {
    reading(|r| r.reader.as_ref().map_or(0, Reader::rate))
}

/// Its channels, 1 or 2.
#[unsafe(no_mangle)]
pub extern "C" fn file_channels() -> usize {
    reading(|r| r.reader.as_ref().map_or(0, Reader::channels))
}

/// Its length in frames.
#[unsafe(no_mangle)]
pub extern "C" fn file_frames() -> usize {
    reading(|r| r.reader.as_ref().map_or(0, Reader::frames))
}

/// Decode the next piece, and look at it too if `scan` says so. Returns its frames; 0 at the end.
#[unsafe(no_mangle)]
pub extern "C" fn decode_piece(scan: bool) -> usize {
    reading(|r| {
        let Some(piece) = r.reader.as_mut().and_then(Reader::piece) else {
            return 0;
        };
        if let Some(seen) = r.scan.as_mut().filter(|_| scan) {
            seen.add(piece);
        }
        for (own, new) in r.piece.iter_mut().zip(piece) {
            own.clear();
            own.extend_from_slice(new);
        }
        piece[0].len()
    })
}

/// Where a channel of that piece is.
#[unsafe(no_mangle)]
pub extern "C" fn decoded(channel: usize) -> *const f32 {
    reading(|r| r.piece[channel.min(1)].as_ptr())
}

/// Where the outline is: a lowest and a highest sample for each 512 frames looked at.
#[unsafe(no_mangle)]
pub extern "C" fn outline() -> *const f32 {
    reading(|r| {
        r.scan
            .as_ref()
            .map_or(std::ptr::null(), |s| s.outline.as_ptr().cast())
    })
}

/// How many such pairs it has.
#[unsafe(no_mangle)]
pub extern "C" fn outline_points() -> usize {
    reading(|r| r.scan.as_ref().map_or(0, |s| s.outline.len()))
}

/// The loudness of what was looked at, in LUFS.
#[unsafe(no_mangle)]
pub extern "C" fn loudness() -> f32 {
    reading(|r| r.scan.as_ref().map_or(f32::NEG_INFINITY, Scan::loudness))
}

/// The gain that makes this file as loud as the others.
#[unsafe(no_mangle)]
pub extern "C" fn even_gain() -> f32 {
    reading(|r| r.scan.as_ref().map_or(1.0, Scan::even_gain))
}

/// Take one of the demo's files, as if its bytes had been written to [`file_room`]. Returns its size; 0 if it was taken
/// before. The first call makes them all.
#[unsafe(no_mangle)]
pub extern "C" fn demo_file(number: usize) -> usize {
    reading(|r| {
        if number == 0 {
            r.demo = demo::files();
        }
        (r.reader, r.scan) = (None, None);
        r.bytes = r
            .demo
            .get_mut(number)
            .map(std::mem::take)
            .unwrap_or_default();
        r.bytes.len()
    })
}

/// Where the bytes are, until [`open_file`] takes them.
#[unsafe(no_mangle)]
pub extern "C" fn file_bytes() -> *const u8 {
    reading(|r| r.bytes.as_ptr())
}
