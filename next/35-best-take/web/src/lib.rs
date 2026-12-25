//! Best take behind plain exported functions, for an AudioWorklet and for the page itself.
//!
//! The browser's audio thread runs one instance of this module: [`render`] is its callback, and the other functions of the
//! first part are called between two callbacks. The page runs a second instance, which reads files, draws them, keeps the
//! plan with its Undo, and writes the WAV file. The samples travel from one to the other in pieces.

// Exporting a function under a fixed name is the only thing here that Rust calls unsafe.
#![expect(unsafe_code, reason = "exported names; there is no unsafe block")]

use std::cell::RefCell;

use aethergate_web::WebRunner;
use best_take::engine::{self, Control, Report};
use best_take::plan::{History, Plan, TAKES};
use best_take::takes::{Reading, Takes};
use best_take::{demo, takes};

/// The most frames [`render`] does at once: what browsers ask a worklet for.
const MAX_FRAMES: u32 = 128;
/// The takes travel in pieces of this many frames.
const PIECE: usize = 16_384;

// ───────────── On the audio thread ─────────────

struct Machine {
    runner: WebRunner,
    control: Control,
    /// The takes while they arrive, and where their next piece is put first.
    arriving: Option<Takes>,
    piece: [Vec<f32>; TAKES],
    /// The plan while its pieces arrive.
    plan: Option<Plan>,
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
        piece: std::array::from_fn(|_| vec![0.0; PIECE]),
        plan: None,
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

/// Make room for takes of this many frames, at the engine's own rate. Their pieces follow, by [`arrived`].
#[unsafe(no_mangle)]
pub extern "C" fn expect(frames: usize) {
    with(|m| m.arriving = Some(Takes::with_room(m.control.rate(), frames)));
}

/// Where to write a take's part of the next piece: [`piece_frames`] frames at most.
#[unsafe(no_mangle)]
pub extern "C" fn landing(take: usize) -> *mut f32 {
    with(|m| m.piece[take.min(TAKES - 1)].as_mut_ptr()).unwrap_or(std::ptr::null_mut())
}

/// The most frames a piece can have.
#[unsafe(no_mangle)]
pub extern "C" fn piece_frames() -> usize {
    PIECE
}

/// A piece of this many frames was written, for all takes.
#[unsafe(no_mangle)]
pub extern "C" fn arrived(frames: usize) {
    with(|m| {
        if let Some(takes) = &mut m.arriving {
            let frames = frames.min(PIECE);
            takes.push(std::array::from_fn(|take| &m.piece[take][..frames]));
        }
    });
}

/// That was the last piece. The takes can be played.
#[unsafe(no_mangle)]
pub extern "C" fn complete() -> bool {
    with(|m| {
        let takes = m.arriving.take()?;
        m.plan = Some(engine::plan(&takes));
        m.control.set_takes(takes).ok()
    })
    .flatten()
    .is_some()
}

/// From this frame of the round on, this take is heard. A plan is told from its first piece, at 0, to its last.
#[unsafe(no_mangle)]
pub extern "C" fn plan_piece(from: usize, take: usize) -> bool {
    with(|m| {
        let plan = m.plan.as_mut()?;
        *plan = plan.use_take(take, from, plan.frames()).ok()?;
        Some(())
    })
    .flatten()
    .is_some()
}

/// That was the plan's last piece. It is heard from now on.
#[unsafe(no_mangle)]
pub extern "C" fn plan_complete() -> bool {
    with(|m| {
        let plan = m.plan.as_ref()?;
        m.control.set_plan(plan).ok()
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

/// Go to a frame of the round.
#[unsafe(no_mangle)]
pub extern "C" fn seek(at: usize) -> bool {
    order(|c| c.seek(at))
}

/// Go to the next report of the engine: see [`light_step`], [`light_frame`] and [`place`]. Call it until it says false.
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

/// The place in the round, in its frames.
#[unsafe(no_mangle)]
pub extern "C" fn place() -> f64 {
    report().map_or(0.0, |r| r.at as f64)
}

// ───────────── On the page's own thread ─────────────

struct Desk {
    bytes: Vec<u8>,
    reading: Option<Reading>,
    takes: Option<Takes>,
    history: Option<History>,
    view: Vec<[f32; 2]>,
    file: Vec<u8>,
    text: String,
}

impl Desk {
    const fn new() -> Desk {
        Desk {
            bytes: Vec::new(),
            reading: None,
            takes: None,
            history: None,
            view: Vec::new(),
            file: Vec::new(),
            text: String::new(),
        }
    }

    /// Whether it went well. If not, [`text`] says why.
    fn done(&mut self, result: Result<(), String>) -> bool {
        self.text = result.err().unwrap_or_default();
        self.text.is_empty()
    }

    fn open(&mut self, takes: Result<Takes, String>) -> bool {
        let opened = takes.map(|takes| {
            self.history = Some(History::new(engine::plan(&takes)));
            self.takes = Some(takes);
        });
        self.done(opened)
    }
}

fn desk<T>(f: impl FnOnce(&mut Desk) -> T) -> T {
    DESK.with_borrow_mut(f)
}

fn history<T>(f: impl FnOnce(&mut History) -> T) -> Option<T> {
    desk(|d| d.history.as_mut().map(f))
}

/// Make room for a file's bytes, and say where to write them.
#[unsafe(no_mangle)]
pub extern "C" fn file_room(bytes: usize) -> *mut u8 {
    desk(|d| {
        d.bytes = vec![0; bytes];
        d.bytes.as_mut_ptr()
    })
}

/// Read the file that was written there as the next take. If it is false, [`text`] says why, and none of the files count.
#[unsafe(no_mangle)]
pub extern "C" fn read_file() -> bool {
    desk(|d| {
        let bytes = std::mem::take(&mut d.bytes);
        // The page says which file it is.
        let read = d.reading.get_or_insert_default().file("it", &bytes);
        if read.is_err() {
            d.reading = None;
        }
        d.done(read)
    })
}

/// That was the last file. If it is false, [`text`] says why, and the takes that were open stay.
#[unsafe(no_mangle)]
pub extern "C" fn open_files() -> bool {
    desk(|d| {
        let takes = d.reading.take().unwrap_or_default().takes();
        d.open(takes)
    })
}

/// Take the three takes that come with the app.
#[unsafe(no_mangle)]
pub extern "C" fn open_demo() -> bool {
    desk(|d| d.open(demo::takes()))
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

/// The takes' sample rate.
#[unsafe(no_mangle)]
pub extern "C" fn rate() -> u32 {
    desk(|d| d.takes.as_ref().map_or(0, Takes::rate))
}

/// The length of the round in frames.
#[unsafe(no_mangle)]
pub extern "C" fn frames() -> usize {
    desk(|d| d.takes.as_ref().map_or(0, Takes::frames))
}

/// Where a take's samples are.
#[unsafe(no_mangle)]
pub extern "C" fn take_samples(take: usize) -> *const f32 {
    desk(|d| {
        let takes = d.takes.as_ref();
        takes.map_or(std::ptr::null(), |takes| takes.take(take).as_ptr())
    })
}

/// Look at a take in this many columns. Returns where they are: for each the lowest and the highest sample.
#[unsafe(no_mangle)]
pub extern "C" fn view(take: usize, columns: usize) -> *const f32 {
    desk(|d| {
        d.view.clear();
        d.view.resize(columns, [0.0; 2]);
        if let Some(takes) = &d.takes {
            takes.view(take, &mut d.view);
        }
        d.view.as_ptr().cast()
    })
}

/// Hear the stretch from one frame up to another from this take. If it is false, [`text`] says why.
#[unsafe(no_mangle)]
pub extern "C" fn use_take(take: usize, from: usize, to: usize) -> bool {
    let used = history(|h| h.use_take(take, from, to)).unwrap_or_else(|| Err("no takes".into()));
    desk(|d| d.done(used))
}

/// How many pieces the plan has.
#[unsafe(no_mangle)]
pub extern "C" fn pieces() -> usize {
    history(|h| h.plan().pieces().len()).unwrap_or(0)
}

/// The frame a piece begins on. After the last piece it is the end of the round.
#[unsafe(no_mangle)]
pub extern "C" fn piece_from(piece: usize) -> usize {
    let from = history(|h| h.plan().pieces().get(piece).map(|p| p.from as usize));
    from.flatten().unwrap_or_else(|| frames())
}

/// The take that a piece is heard from.
#[unsafe(no_mangle)]
pub extern "C" fn piece_take(piece: usize) -> usize {
    let take = history(|h| h.plan().pieces().get(piece).map(|p| p.take.into()));
    take.flatten().unwrap_or(0)
}

/// Take hold of the cut before a piece.
#[unsafe(no_mangle)]
pub extern "C" fn hold(piece: usize) {
    history(|h| h.hold(piece));
}

/// Move the cut that is held. It stops where a piece beside it would be too short.
#[unsafe(no_mangle)]
pub extern "C" fn drag(to: usize) {
    history(|h| h.drag(to));
}

/// Let go of it.
#[unsafe(no_mangle)]
pub extern "C" fn let_go() {
    history(History::let_go);
}

/// Whether there is something to undo.
#[unsafe(no_mangle)]
pub extern "C" fn can_undo() -> bool {
    history(|h| h.can_undo()).unwrap_or(false)
}

/// Take the last change back.
#[unsafe(no_mangle)]
pub extern "C" fn undo() -> bool {
    history(History::undo).unwrap_or(false)
}

/// Write what is heard to a WAV file in memory. Returns its length in bytes, and [`saved`] says where it is. With 0,
/// [`text`] says why there is none.
#[unsafe(no_mangle)]
pub extern "C" fn save() -> usize {
    desk(|d| {
        let made = match (&d.takes, &d.history) {
            (Some(all), Some(history)) => {
                takes::wav(&engine::bounce(all, history.plan()), all.rate())
            }
            _ => Err("no takes".into()),
        };
        let made = made.map(|file| d.file = file);
        if d.done(made) { d.file.len() } else { 0 }
    })
}

/// Where the file is that [`save`] wrote last.
#[unsafe(no_mangle)]
pub extern "C" fn saved() -> *const u8 {
    desk(|d| d.file.as_ptr())
}
