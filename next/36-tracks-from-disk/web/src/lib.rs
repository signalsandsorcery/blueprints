//! Tracks from disk behind plain exported functions, for an AudioWorklet and for the page itself.
//!
//! In a browser only the page can read a file, a piece at a time, and a piece takes as long as it takes. The browser's audio
//! thread runs one instance of this module, with the player and all feeders: it asks the page for the bytes that are needed
//! next, see [`next_want`], and takes them when they come, see [`arrived`]. The page runs a second instance. It looks at the
//! files' headers, and it is the disk of the song that comes with the app.

// Exporting a function under a fixed name is the only thing here that Rust calls unsafe.
#![expect(unsafe_code, reason = "exported names; there is no unsafe block")]

use std::cell::RefCell;
use std::io::ErrorKind;

use aethergate_web::WebRunner;
use scriptorium_codec::{DecodeError, Header, Source, parse_header};
use scriptorium_stream::{FileFrames, Next, Pieces};
use tracks_from_disk::demo;
use tracks_from_disk::engine::{self, Control, Report};
use tracks_from_disk::feeding::Feeding;
use tracks_from_disk::paper::Paper;
use tracks_from_disk::track::{MOST_TRACKS, Track, bytes_of_a_read, look, open};

/// The most frames [`render`] does at once: what browsers ask a worklet for.
const MAX_FRAMES: usize = 128;
/// The most bytes that travel in one piece. A larger read comes in several.
const PIECE: usize = 1 << 18;
/// How many pieces may be on their way at once. After a jump the page still brings these first, so not many; and each one
/// takes a moment to come, so more than one.
const ON_THE_WAY: usize = 4;
/// While a header is read. No common file has more than this in front of its sound in one block.
const HEADER_BYTES: usize = 1 << 16;

// ───────────── On the audio thread ─────────────

/// The player with its feeders.
struct Player {
    runner: WebRunner,
    control: Control,
    feeding: Feeding<FileFrames<Pieces>>,
}

struct Machine {
    rate: u32,
    tracks: Vec<Track<Pieces>>,
    player: Option<Player>,
    out: [Vec<f32>; 2],
    /// Where the page's bytes are put first.
    piece: Vec<u8>,
    /// For each track whether a piece is on its way.
    asked: [bool; MOST_TRACKS],
    /// For each track whether its file could not be read. The next jump tries it again.
    failed: [bool; MOST_TRACKS],
    /// What the page has to be asked for, and what it was asked for last: the track, from where, and how many bytes.
    want: Option<(usize, u64, usize)>,
    wanted: (usize, u64, usize),
    report: Option<Report>,
    reports: i32,
}

/// A file while its header is read.
struct Reading {
    pieces: Pieces,
    header: Option<Header>,
}

struct Desk {
    files: Vec<Reading>,
    piece: Vec<u8>,
    papers: Vec<(String, Paper)>,
    text: String,
}

thread_local! {
    static MACHINE: RefCell<Option<Machine>> = const { RefCell::new(None) };
    static DESK: RefCell<Desk> = const {
        RefCell::new(Desk { files: Vec::new(), piece: Vec::new(), papers: Vec::new(), text: String::new() })
    };
}

fn with<T>(f: impl FnOnce(&mut Machine) -> T) -> Option<T> {
    MACHINE.with_borrow_mut(|machine| machine.as_mut().map(f))
}

fn order(f: impl FnOnce(&mut Control) -> Result<(), String>) -> bool {
    with(|m| m.player.as_mut().is_some_and(|p| f(&mut p.control).is_ok())).unwrap_or(false)
}

/// Make room at the browser's sample rate. The player begins with [`complete`].
#[unsafe(no_mangle)]
pub extern "C" fn start(sample_rate: u32) -> bool {
    MACHINE.set(Some(Machine {
        rate: sample_rate,
        tracks: Vec::new(),
        player: None,
        out: std::array::from_fn(|_| vec![0.0; MAX_FRAMES]),
        piece: vec![0; PIECE],
        asked: [false; MOST_TRACKS],
        failed: [false; MOST_TRACKS],
        want: None,
        wanted: (0, 0, 0),
        report: None,
        reports: 0,
    }));
    true
}

/// Where a channel's rendered frames are. It never moves, but the memory it is in can grow.
#[unsafe(no_mangle)]
pub extern "C" fn output(channel: usize) -> *const f32 {
    with(|m| m.out.get(channel).map(|side| side.as_ptr()))
        .flatten()
        .unwrap_or(std::ptr::null())
}

/// Where the page's bytes are to be written, at most [`piece_bytes`] of them.
#[unsafe(no_mangle)]
pub extern "C" fn landing() -> *mut u8 {
    with(|m| m.piece.as_mut_ptr()).unwrap_or(std::ptr::null_mut())
}

/// The most bytes in one piece.
#[unsafe(no_mangle)]
pub extern "C" fn piece_bytes() -> usize {
    PIECE
}

/// The next track: a file of `size` bytes, whose first `count` were just written at [`landing`]. They have its header.
#[unsafe(no_mangle)]
pub extern "C" fn track(size: f64, count: usize) -> bool {
    with(|m| {
        let head = m.piece.get(..count)?;
        let read = |room: usize| {
            let mut pieces = Pieces::new(size as u64, room);
            pieces.push(0, head).ok()?;
            Some(pieces)
        };
        // Room for two reads, which is what a stream needs. That is known when the header is.
        let header = look("it", &mut read(count)?).ok()?;
        let file = read(count.max(2 * bytes_of_a_read(&header)))?;
        m.tracks.push(open("it", file).ok()?);
        Some(())
    })
    .flatten()
    .is_some()
}

/// That was the last one. False if they cannot be played together, or not at the browser's sample rate.
#[unsafe(no_mangle)]
pub extern "C" fn complete() -> bool {
    with(|m| {
        let (process, control, feeding) = engine::player(std::mem::take(&mut m.tracks)).ok()?;
        if control.rate() != m.rate {
            return None;
        }
        m.player = Some(Player {
            runner: WebRunner::new(process, m.rate, 2, MAX_FRAMES as u32),
            control,
            feeding,
        });
        Some(())
    })
    .flatten()
    .is_some()
}

/// Render the next `frames` frames (at most 128), and read once for the track that needs it most.
#[unsafe(no_mangle)]
pub extern "C" fn render(frames: usize) {
    with(|m| {
        let Some(player) = &mut m.player else {
            return;
        };
        player.runner.render_quantum(frames);
        for (channel, out) in m.out.iter_mut().enumerate() {
            if let Some(made) = player.runner.planar_out_channel(channel, frames) {
                out[..frames].copy_from_slice(made);
            }
        }
        let (coming, failed) = (m.asked, m.failed);
        if m.want.is_some() || coming.iter().filter(|asked| **asked).count() >= ON_THE_WAY {
            return;
        }
        if let Next::Serve(track) = player
            .feeding
            .turn_among(|track| !coming[track] && !failed[track])
        {
            // A file that cannot be played on is silent. The page sees that it is late.
            let _ = player.feeding.serve(track);
            let pieces = player
                .feeding
                .feeder(track)
                .map(|f| f.source_mut().bytes_mut());
            if let Some(wanted) = pieces.and_then(|pieces| pieces.wanted()) {
                let count = (wanted.end - wanted.start).min(PIECE as u64) as usize;
                (m.want, m.asked[track]) = (Some((track, wanted.start, count)), true);
            }
        }
    });
}

/// Whether bytes of a file are needed: see [`want_track`], [`want_from`] and [`want_bytes`]. It says so once for each piece.
#[unsafe(no_mangle)]
pub extern "C" fn next_want() -> bool {
    with(|m| {
        m.wanted = m.want.take()?;
        Some(())
    })
    .flatten()
    .is_some()
}

/// Which track the piece is for.
#[unsafe(no_mangle)]
pub extern "C" fn want_track() -> usize {
    with(|m| m.wanted.0).unwrap_or(0)
}

/// Where in the file it begins.
#[unsafe(no_mangle)]
pub extern "C" fn want_from() -> f64 {
    with(|m| m.wanted.1 as f64).unwrap_or(0.0)
}

/// How many bytes it has.
#[unsafe(no_mangle)]
pub extern "C" fn want_bytes() -> usize {
    with(|m| m.wanted.2).unwrap_or(0)
}

/// The piece that was asked for is at [`landing`]. With 0 bytes it could not be read, and this
/// file is left alone until the next jump.
#[unsafe(no_mangle)]
pub extern "C" fn arrived(track: usize, from: f64, count: usize) -> bool {
    with(|m| {
        *m.asked.get_mut(track)? = false;
        m.failed[track] = count == 0;
        let piece = m.piece.get(..count)?;
        let feeder = m.player.as_mut()?.feeding.feeder(track)?;
        // After a jump a piece can come that nobody needs any more. It is refused, and the right one is asked for.
        let _ = feeder.source_mut().bytes_mut().push(from as u64, piece);
        Some(())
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
pub extern "C" fn stop() -> bool {
    order(Control::stop)
}

/// Go to a frame of the song.
#[unsafe(no_mangle)]
pub extern "C" fn jump(to: f64) -> bool {
    with(|m| m.failed = [false; MOST_TRACKS]);
    order(|c| c.jump(to as u64))
}

/// Hear a track, or do not.
#[unsafe(no_mangle)]
pub extern "C" fn mute(track: usize, muted: bool) -> bool {
    order(|c| c.mute(track, muted))
}

/// Go to the next report of the player: see [`light_step`], [`light_frame`] and [`place`]. Call it until it says false.
#[unsafe(no_mangle)]
pub extern "C" fn next_light() -> bool {
    with(|m| {
        m.report = m.player.as_mut()?.control.report();
        // The page looks at a report only if its number is new.
        m.reports = m.reports % 1_000_000 + 1;
        m.report
    })
    .flatten()
    .is_some()
}

fn report() -> Option<Report> {
    with(|m| m.report).flatten()
}

/// A number from 1 up, another one for each report, if it plays from the reported frame on. −1 if it stands.
#[unsafe(no_mangle)]
pub extern "C" fn light_step() -> i32 {
    match report() {
        Some(report) if report.plays => with(|m| m.reports).unwrap_or(1),
        _ => -1,
    }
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
    report().map_or(0.0, |r| r.at as f64)
}

fn control<T>(f: impl FnOnce(&Control) -> T) -> Option<T> {
    with(|m| m.player.as_ref().map(|p| f(&p.control))).flatten()
}

/// How many tracks play.
#[unsafe(no_mangle)]
pub extern "C" fn playing_tracks() -> usize {
    control(Control::tracks).unwrap_or(0)
}

/// How many seconds of a track are there already.
#[unsafe(no_mangle)]
pub extern "C" fn ahead(track: usize) -> f64 {
    control(|c| c.ahead(track)).unwrap_or(0.0)
}

/// How many frames of a track were due and not heard, because its bytes came too late.
#[unsafe(no_mangle)]
pub extern "C" fn late(track: usize) -> f64 {
    control(|c| c.late(track)).unwrap_or(0) as f64
}

// ───────────── On the page's own thread ─────────────

fn desk<T>(f: impl FnOnce(&mut Desk) -> T) -> T {
    DESK.with_borrow_mut(f)
}

/// Begin to look at a file of this many bytes. Returns its number.
#[unsafe(no_mangle)]
pub extern "C" fn file(size: f64) -> usize {
    desk(|d| {
        d.files.push(Reading {
            pieces: Pieces::new(size as u64, HEADER_BYTES),
            header: None,
        });
        d.files.len() - 1
    })
}

/// Let go of all files that were looked at.
#[unsafe(no_mangle)]
pub extern "C" fn no_files() {
    desk(|d| d.files.clear());
}

/// Room for this many bytes. Write them there before the next call.
#[unsafe(no_mangle)]
pub extern "C" fn room(count: usize) -> *mut u8 {
    desk(|d| {
        d.piece.resize(count, 0);
        d.piece.as_mut_ptr()
    })
}

/// Look at a file with what is known of it. 1: its header is read. 0: the bytes from [`needs_from`] on are needed.
/// −1: it cannot be played, and [`text`] says why.
#[unsafe(no_mangle)]
pub extern "C" fn look_at(file: usize) -> i32 {
    desk(|d| {
        let Some(reading) = d.files.get_mut(file) else {
            return -1;
        };
        if let Err(DecodeError::Read(ErrorKind::WouldBlock)) = parse_header(&mut reading.pieces) {
            return 0;
        }
        match look("it", &mut reading.pieces) {
            Ok(header) => {
                reading.header = Some(header);
                1
            }
            Err(why) => {
                d.text = why;
                -1
            }
        }
    })
}

/// Where the bytes begin that are needed to read a header.
#[unsafe(no_mangle)]
pub extern "C" fn needs_from(file: usize) -> f64 {
    desk(|d| {
        let wanted = d.files.get(file).and_then(|f| f.pieces.wanted());
        wanted.map_or(-1.0, |wanted| wanted.start as f64)
    })
}

/// The bytes from there on were written at [`room`], this many.
#[unsafe(no_mangle)]
pub extern "C" fn known(file: usize, from: f64, count: usize) -> bool {
    desk(|d| {
        let (Some(reading), Some(piece)) = (d.files.get_mut(file), d.piece.get(..count)) else {
            return false;
        };
        reading.pieces.push(from as u64, piece).is_ok()
    })
}

fn header<T: Default>(file: usize, f: impl FnOnce(&Header) -> T) -> T {
    desk(|d| {
        let header = d.files.get(file).and_then(|file| file.header.as_ref());
        header.map_or_else(T::default, f)
    })
}

/// A file's sample rate.
#[unsafe(no_mangle)]
pub extern "C" fn file_rate(file: usize) -> f64 {
    header(file, |h| h.format.sample_rate)
}

/// Its length in frames.
#[unsafe(no_mangle)]
pub extern "C" fn file_frames(file: usize) -> f64 {
    header(file, |h| h.frames as f64)
}

/// Where its sound begins, in bytes: the engine needs all that comes before.
#[unsafe(no_mangle)]
pub extern "C" fn sound_from(file: usize) -> f64 {
    header(file, |h| h.data_offset as f64)
}

/// Where the text of the last refusal or name is.
#[unsafe(no_mangle)]
pub extern "C" fn text() -> *const u8 {
    desk(|d| d.text.as_ptr())
}

/// How many bytes it has.
#[unsafe(no_mangle)]
pub extern "C" fn text_bytes() -> usize {
    desk(|d| d.text.len())
}

/// Make the song that comes with the app. Returns how many tracks it has.
#[unsafe(no_mangle)]
pub extern "C" fn open_demo() -> usize {
    desk(|d| {
        d.papers = demo::tracks(demo::MINUTES).unwrap_or_default();
        d.papers.len()
    })
}

/// Put a track's name at [`text`].
#[unsafe(no_mangle)]
pub extern "C" fn paper_name(track: usize) -> bool {
    desk(|d| {
        let Some((name, _)) = d.papers.get(track) else {
            return false;
        };
        d.text.clone_from(name);
        true
    })
}

/// The size of one of its files.
#[unsafe(no_mangle)]
pub extern "C" fn paper_bytes(track: usize) -> f64 {
    desk(|d| {
        d.papers
            .get(track)
            .map_or(0.0, |(_, paper)| paper.len() as f64)
    })
}

/// Read one of its files: `count` bytes from `from` on. Returns where they are.
#[unsafe(no_mangle)]
pub extern "C" fn read_paper(track: usize, from: f64, count: usize) -> *const u8 {
    desk(|d| {
        d.piece.resize(count, 0);
        if let Some((_, paper)) = d.papers.get_mut(track) {
            // The page asks for what the engine wants, and that is never past the end.
            let _ = paper.read_exact_at(from as u64, &mut d.piece);
        }
        d.piece.as_ptr()
    })
}
