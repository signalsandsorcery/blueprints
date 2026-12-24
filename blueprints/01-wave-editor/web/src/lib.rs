//! The editor behind plain exported functions, for an AudioWorklet and for the page itself.
//!
//! The browser's audio thread runs one instance of this module: [`render`] is its callback, and the other functions of the
//! first part are called between two callbacks. The page runs a second instance, which holds the open file and does every
//! edit. A sound travels from one to the other once, in pieces. After that an edit is a short list of numbers.

// Exporting a function under a fixed name is the only thing here that Rust calls unsafe.
#![expect(unsafe_code, reason = "exported names; there is no unsafe block")]

use std::cell::RefCell;
use std::ops::Range;
use std::sync::Arc;

use aethergate_web::WebRunner;
use wave_editor::demo;
use wave_editor::document::{Command, Document, Done, Moved, Moves};
use wave_editor::edit::Edit;
use wave_editor::engine::{self, Control, Now, Report, Span};
use wave_editor::save::Saving;
use wave_editor::sound::{LowHigh, PIECE, Reader, Sound};

/// The most frames [`render`] does at once: what browsers ask a worklet for.
const MAX_FRAMES: u32 = 128;

// ───────────── On the audio thread ─────────────

struct Machine {
    runner: WebRunner,
    control: Control,
    sounds: Vec<Arc<Sound>>,
    /// A sound that is arriving, and where its next piece is put first.
    arriving: Option<Sound>,
    piece: [Vec<f32>; 2],
    plan: Vec<f64>,
    report: Option<Report>,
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
    let (process, ready) = engine::deferred();
    // `WebRunner::new` prepares the process, and that sends the control side back.
    let runner = WebRunner::new(process, sample_rate, 2, MAX_FRAMES);
    let Ok(control) = ready.try_recv() else {
        return false;
    };
    MACHINE.set(Some(Machine {
        runner,
        control,
        sounds: Vec::new(),
        arriving: None,
        piece: [vec![0.0; PIECE], vec![0.0; PIECE]],
        plan: Vec::new(),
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

/// Make room for a sound of this many frames. Its pieces follow, by [`arrived`].
#[unsafe(no_mangle)]
pub extern "C" fn expect(id: u32, rate: u32, channels: usize, frames: usize) {
    with(|m| m.arriving = Some(Sound::with_room(id, rate, channels, frames)));
}

/// Where to write a channel of the next piece.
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

/// That was the last piece. Edits can use the sound now.
#[unsafe(no_mangle)]
pub extern "C" fn complete() -> bool {
    with(|m| {
        m.arriving
            .take()
            .map(|sound| m.sounds.push(Arc::new(sound)))
    })
    .flatten()
    .is_some()
}

/// Where to write an edit of this many numbers: six that say where the sound went, then those of `Edit::pack`.
#[unsafe(no_mangle)]
pub extern "C" fn plan_room(numbers: usize) -> *mut f64 {
    with(|m| {
        m.plan.clear();
        m.plan.resize(numbers, 0.0);
        m.plan.as_mut_ptr()
    })
    .unwrap_or(std::ptr::null_mut())
}

/// Play that edit from now on. False if it is not complete, or a sound of it has not arrived.
#[unsafe(no_mangle)]
pub extern "C" fn show() -> bool {
    with(|m| {
        let (moves, plan) = m.plan.split_at_checked(6)?;
        let moved = |n: usize| Moved {
            from: moves[n] as usize,
            to: moves[n + 1] as usize,
            now: moves[n + 2] as usize,
        };
        let edit = Edit::unpack(plan, &m.sounds)?;
        m.control.show(Arc::new(edit), [moved(0), moved(3)]).ok()
    })
    .flatten()
    .is_some()
}

/// The stretch to play, once or again and again. Two equal frames stand for the whole edit.
#[unsafe(no_mangle)]
pub extern "C" fn set_span(from: usize, to: usize, again: bool) -> bool {
    order(|c| c.set_span((from < to).then_some(Span { from, to, again })))
}

/// Play from a frame.
#[unsafe(no_mangle)]
pub extern "C" fn play(at: usize) -> bool {
    order(|c| c.play(at))
}

/// Stop.
#[unsafe(no_mangle)]
pub extern "C" fn stop() -> bool {
    order(Control::stop)
}

/// Go to the next report of the engine: see [`light_step`], [`light_frame`] and [`place`]. Call it until it says false.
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
    if report().is_some_and(|r| r.now == Now::Playing) {
        1
    } else {
        -1
    }
}

/// Whether it stands because the edit, or the stretch to play, is over.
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

/// The place in the edit that is heard from there on.
#[unsafe(no_mangle)]
pub extern "C" fn place() -> usize {
    report().map_or(0, |r| r.at)
}

// ───────────── On the page's own thread ─────────────

/// What the page's instance holds.
struct Desk {
    bytes: Vec<u8>,
    reader: Option<Reader>,
    /// The file that is being read. The open one stays until it is complete.
    reading: Option<Sound>,
    document: Option<Document>,
    text: String,
    moves: Moves,
    selection: Range<usize>,
    plan: Vec<f64>,
    view: Vec<LowHigh>,
    saving: Option<Saving>,
}

impl Desk {
    const fn new() -> Desk {
        const STILL: Moved = Moved {
            from: 0,
            to: 0,
            now: 0,
        };
        Desk {
            bytes: Vec::new(),
            reader: None,
            reading: None,
            document: None,
            text: String::new(),
            moves: [STILL; 2],
            selection: 0..0,
            plan: Vec::new(),
            view: Vec::new(),
            saving: None,
        }
    }

    fn done(&mut self, done: Done) {
        (self.moves, self.selection) = done;
    }
}

fn desk<T>(f: impl FnOnce(&mut Desk) -> T) -> T {
    DESK.with_borrow_mut(f)
}

fn document<T: Default>(f: impl FnOnce(&mut Document) -> T) -> T {
    desk(|d| d.document.as_mut().map(f)).unwrap_or_default()
}

/// Make room for a file's bytes, and say where to write them.
#[unsafe(no_mangle)]
pub extern "C" fn file_room(bytes: usize) -> *mut u8 {
    desk(|d| {
        d.bytes = vec![0; bytes];
        d.bytes.as_mut_ptr()
    })
}

/// Write the demo's recording there instead.
#[unsafe(no_mangle)]
pub extern "C" fn demo_file() {
    desk(|d| d.bytes = demo::file());
}

/// Read the header of the file written there. If it is false, [`text`] says why, and the open file stays.
#[unsafe(no_mangle)]
pub extern "C" fn open_file() -> bool {
    desk(|d| match Reader::open(std::mem::take(&mut d.bytes)) {
        Ok(reader) => {
            let id = d.document.as_ref().map_or(0, Document::next_id);
            let sound = Sound::with_room(id, reader.rate(), reader.channels(), reader.frames());
            (d.reader, d.reading) = (Some(reader), Some(sound));
            true
        }
        Err(why) => {
            d.text = why;
            false
        }
    })
}

/// Decode the next piece. False when all of it is read, and then it is the open file.
#[unsafe(no_mangle)]
pub extern "C" fn read_piece() -> bool {
    desk(|d| {
        let (Some(reader), Some(sound)) = (&mut d.reader, &mut d.reading) else {
            return false;
        };
        if let Some(piece) = reader.piece() {
            sound.push(piece);
            return true;
        }
        d.reader = None;
        if let Some(sound) = d.reading.take().map(Sound::outlined) {
            match &mut d.document {
                Some(document) => document.open(sound),
                None => d.document = Some(Document::new(sound)),
            }
        }
        d.done(Done::default());
        false
    })
}

/// Where the last text is: a refusal, or a name asked for with [`undo_name`] or [`redo_name`].
#[unsafe(no_mangle)]
pub extern "C" fn text() -> *const u8 {
    desk(|d| d.text.as_ptr())
}

/// How many bytes it has.
#[unsafe(no_mangle)]
pub extern "C" fn text_bytes() -> usize {
    desk(|d| d.text.len())
}

/// The open file's sample rate.
#[unsafe(no_mangle)]
pub extern "C" fn rate() -> u32 {
    document(|d| d.edit().rate())
}

/// Its channels, 1 or 2.
#[unsafe(no_mangle)]
pub extern "C" fn channels() -> usize {
    document(|d| d.edit().channels())
}

/// Its length now, in frames.
#[unsafe(no_mangle)]
pub extern "C" fn frames() -> usize {
    document(|d| d.edit().frames())
}

/// How many pieces the edit has.
#[unsafe(no_mangle)]
pub extern "C" fn pieces() -> usize {
    document(|d| d.edit().pieces().len())
}

/// The largest sample of a stretch.
#[unsafe(no_mangle)]
pub extern "C" fn peak(from: usize, to: usize) -> f32 {
    document(|d| d.edit().peak(from..to.min(d.edit().frames())))
}

/// The commands by number, as the page knows them. `value` is the gain in decibels.
fn command(number: u32, value: f32) -> Option<Command> {
    Some(match number {
        0 => Command::Copy,
        1 => Command::Cut,
        2 => Command::Paste,
        3 => Command::Delete,
        4 => Command::Trim,
        5 => Command::FadeIn,
        6 => Command::FadeOut,
        7 => Command::Gain(value),
        8 => Command::Normalize,
        9 => Command::Reverse,
        _ => return None,
    })
}

/// Do something to a stretch. If it is false, nothing has changed and [`text`] says why. If it is true, [`selected`] says
/// what is selected now.
#[unsafe(no_mangle)]
pub extern "C" fn run(number: u32, value: f32, from: usize, to: usize) -> bool {
    desk(|d| {
        let (Some(document), Some(command)) = (&mut d.document, command(number, value)) else {
            return false;
        };
        match document.run(command, from..to) {
            Ok(done) => {
                d.done(done);
                true
            }
            Err(why) => {
                d.text = why;
                false
            }
        }
    })
}

/// Take the last edit back. False if there is none.
#[unsafe(no_mangle)]
pub extern "C" fn undo() -> bool {
    desk(|d| {
        let done = d.document.as_mut().and_then(Document::undo);
        done.map(|done| d.done(done)).is_some()
    })
}

/// Do an edit again that was taken back. False if there is none.
#[unsafe(no_mangle)]
pub extern "C" fn redo() -> bool {
    desk(|d| {
        let done = d.document.as_mut().and_then(Document::redo);
        done.map(|done| d.done(done)).is_some()
    })
}

/// Put the name of the edit that [`undo`] takes back into [`text`]. False if there is none.
#[unsafe(no_mangle)]
pub extern "C" fn undo_name() -> bool {
    name(Document::undo_name)
}

/// The same for [`redo`].
#[unsafe(no_mangle)]
pub extern "C" fn redo_name() -> bool {
    name(Document::redo_name)
}

fn name(of: impl Fn(&Document) -> Option<&'static str>) -> bool {
    desk(|d| {
        let name = d.document.as_ref().and_then(of);
        d.text = name.unwrap_or_default().into();
        name.is_some()
    })
}

/// How many edits are done.
#[unsafe(no_mangle)]
pub extern "C" fn edits_done() -> usize {
    document(|d| d.history().0)
}

/// Whether something was copied.
#[unsafe(no_mangle)]
pub extern "C" fn has_copy() -> bool {
    document(|d| d.has_copy())
}

/// The first frame selected after the last edit, or with 1 the frame after the last one.
#[unsafe(no_mangle)]
pub extern "C" fn selected(end: usize) -> usize {
    desk(|d| {
        if end == 0 {
            d.selection.start
        } else {
            d.selection.end
        }
    })
}

/// Smooth the joins, or leave them exactly as cut.
#[unsafe(no_mangle)]
pub extern "C" fn set_smooth(smooth: bool) {
    desk(|d| {
        d.moves = Moves::default();
        if let Some(document) = &mut d.document {
            document.set_smooth(smooth);
        }
    });
}

/// The zero crossing nearest to a frame.
#[unsafe(no_mangle)]
pub extern "C" fn snap(at: usize) -> usize {
    document(|d| d.edit().snap(at))
}

/// Look at a stretch in this many columns. Returns where they are: for each the lowest and the highest sample.
#[unsafe(no_mangle)]
pub extern "C" fn view(channel: usize, from: usize, to: usize, columns: usize) -> *const f32 {
    desk(|d| {
        d.view.clear();
        d.view.resize(columns, [0.0; 2]);
        if let Some(document) = &d.document {
            let end = document.edit().frames();
            document
                .edit()
                .view(channel, from.min(end)..to.min(end), &mut d.view);
        }
        d.view.as_ptr().cast()
    })
}

/// Write the edit as numbers for [`plan_room`], with where the last edit moved the sound. Returns how many.
#[unsafe(no_mangle)]
pub extern "C" fn pack() -> usize {
    desk(|d| {
        let Some(document) = &d.document else {
            return 0;
        };
        document.edit().pack(&mut d.plan);
        let moves = d.moves.map(|m| [m.from, m.to, m.now].map(|n| n as f64));
        d.plan.splice(0..0, moves.into_iter().flatten());
        d.plan.len()
    })
}

/// Where they are.
#[unsafe(no_mangle)]
pub extern "C" fn plan() -> *const f64 {
    desk(|d| d.plan.as_ptr())
}

/// A sound the edit uses: the `number`th piece's.
fn sound<T: Default>(number: usize, f: impl FnOnce(&Sound) -> T) -> T {
    document(|d| d.edit().sounds().nth(number).map(|sound| f(sound))).unwrap_or_default()
}

/// The id of the sound that piece `number` plays.
#[unsafe(no_mangle)]
pub extern "C" fn sound_id(number: usize) -> u32 {
    sound(number, |s| s.id)
}

/// Its length in frames.
#[unsafe(no_mangle)]
pub extern "C" fn sound_frames(number: usize) -> usize {
    sound(number, Sound::frames)
}

/// Its channels.
#[unsafe(no_mangle)]
pub extern "C" fn sound_channels(number: usize) -> usize {
    sound(number, Sound::channels)
}

/// Where a channel of it is.
#[unsafe(no_mangle)]
pub extern "C" fn sound_samples(number: usize, channel: usize) -> *const f32 {
    desk(|d| {
        d.document
            .as_ref()
            .and_then(|d| d.edit().sounds().nth(number))
            .map_or(std::ptr::null(), |s| s.samples(channel).as_ptr())
    })
}

/// Begin to save, with 16 or 24 bits, or 32 for floats. The first bytes are ready then, see [`saved`].
#[unsafe(no_mangle)]
pub extern "C" fn save(bits: u32) -> bool {
    desk(|d| {
        let format = wave_editor::save::format(bits);
        d.saving = d
            .document
            .as_ref()
            .and_then(|document| Saving::new(document.edit(), format).ok());
        d.saving.is_some()
    })
}

/// Make the next bytes. False when the file is complete.
#[unsafe(no_mangle)]
pub extern "C" fn save_piece() -> bool {
    desk(|d| d.saving.as_mut().is_some_and(Saving::step))
}

/// Where the bytes are.
#[unsafe(no_mangle)]
pub extern "C" fn saved() -> *const u8 {
    desk(|d| {
        d.saving
            .as_ref()
            .map_or(std::ptr::null(), |s| s.bytes().as_ptr())
    })
}

/// How many there are.
#[unsafe(no_mangle)]
pub extern "C" fn saved_bytes() -> usize {
    desk(|d| d.saving.as_ref().map_or(0, |s| s.bytes().len()))
}
