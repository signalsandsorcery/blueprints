//! The clip launcher behind plain exported functions, for an AudioWorklet and for the page itself.
//!
//! The browser's audio thread runs one instance of this module: [`render`] is its callback, and the other functions of the
//! first part are called between two callbacks. The page runs a second instance. It knows the names and draws the loops,
//! writes down what was played, and saves it.
//!
//! What can be pressed is a kind, a track and a scene, all counted from 0: see [`press`].

// Exporting a function under a fixed name is the only thing here that Rust calls unsafe.
#![expect(unsafe_code, reason = "exported names; there is no unsafe block")]

use std::cell::RefCell;
use std::sync::Arc;

use aethergate_web::WebRunner;
use clip_launcher::engine::{self, Act, Control, Report, What};
use clip_launcher::loops::{self, SCENE_NAMES, TRACK_NAMES};
use clip_launcher::performance::{Performance, SampleFormat, Saving};
use clip_launcher::set::Set;

/// The most frames [`render`] does at once: what browsers ask a worklet for.
const MAX_FRAMES: u32 = 128;

/// What can be pressed, by its number.
fn act(kind: u32, track: usize, scene: usize) -> Option<Act> {
    Some(match kind {
        0 => Act::Clip { track, scene },
        1 => Act::Scene(scene),
        2 => Act::Stop(track),
        3 => Act::StopAll,
        4 => Act::Leave(track),
        5 => Act::Halt,
        _ => return None,
    })
}

// ───────────── On the audio thread ─────────────

struct Machine {
    runner: WebRunner,
    control: Control,
    report: Option<Report>,
    reports: i32,
}

thread_local! {
    static MACHINE: RefCell<Option<Machine>> = const { RefCell::new(None) };
    static DESK: RefCell<Desk> = RefCell::default();
}

fn with<T>(f: impl FnOnce(&mut Machine) -> T) -> Option<T> {
    MACHINE.with_borrow_mut(|machine| machine.as_mut().map(f))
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

/// Make the loops for this many beats a minute and use them. Nothing can be played before. It takes longer than a block
/// lasts, so while something plays, press 5 first and wait until it is silent.
#[unsafe(no_mangle)]
pub extern "C" fn tempo(tempo: f64) -> bool {
    with(|m| {
        let set = loops::set(m.control.rate(), tempo).ok()?;
        m.control.use_set(Arc::new(set)).ok()
    })
    .flatten()
    .is_some()
}

/// Press something: 0 a clip, 1 a scene, 2 end a track, 3 end every track, 4 a track goes on as it is and what waited
/// there is taken back, 5 silence now. All but the last two happen on the next bar. What a press does not need is
/// ignored. False if there is nothing in that place of the grid. Every other press is answered: see 0 and 8 at [`what`].
#[unsafe(no_mangle)]
pub extern "C" fn press(kind: u32, track: usize, scene: usize) -> bool {
    act(kind, track, scene)
        .and_then(|act| with(|m| m.control.press(act).is_ok()))
        .unwrap_or(false)
}

/// Go to the next report of the engine: see [`what`]. Call it until it says false.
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

fn told() -> Option<What> {
    report().map(|report| report.what)
}

/// A number from 1 up, another one for each report. −1 if nothing plays any more.
#[unsafe(no_mangle)]
pub extern "C" fn light_step() -> i32 {
    match told() {
        None | Some(What::Rest) => -1,
        Some(_) => with(|m| m.reports).unwrap_or(1),
    }
}

/// The output frame of the report. With none it is infinite: a report is made when its sound is, so none is ever taken
/// back.
#[unsafe(no_mangle)]
pub extern "C" fn light_frame() -> f64 {
    report().map_or(f64::INFINITY, |report| report.frame as f64)
}

/// What the report is about:
///
/// | | | [`track`], [`scene`] | [`number`] |
/// | --- | --- | --- | --- |
/// | 0 | a press was taken | what was pressed | its kind |
/// | 1 | a clip waits, or with scene −1 a track's end | which | the output frame on which it will happen |
/// | 2 | nothing waits on the track any more | the track | |
/// | 3 | a clip begins | which | how many frames this round lasts |
/// | 4 | a clip goes round | which | how many frames this round lasts |
/// | 5 | a track is silent | the track | |
/// | 6 | a beat | | its number from 0; every fourth is a bar |
/// | 7 | nothing plays and nothing waits | | |
/// | 8 | a press changed nothing | | |
#[unsafe(no_mangle)]
pub extern "C" fn what() -> i32 {
    match told() {
        None => -1,
        Some(What::Took(_)) => 0,
        Some(What::Waits { .. }) => 1,
        Some(What::Left(_)) => 2,
        Some(What::Began { first: true, .. }) => 3,
        Some(What::Began { first: false, .. }) => 4,
        Some(What::Ended(_)) => 5,
        Some(What::Beat(_)) => 6,
        Some(What::Rest) => 7,
        Some(What::Nothing) => 8,
    }
}

/// The track that the report is about, or −1.
#[unsafe(no_mangle)]
pub extern "C" fn track() -> i32 {
    match told() {
        Some(
            What::Waits { track, .. }
            | What::Began { track, .. }
            | What::Left(track)
            | What::Ended(track)
            | What::Took(Act::Clip { track, .. } | Act::Stop(track) | Act::Leave(track)),
        ) => track as i32,
        _ => -1,
    }
}

/// The scene that the report is about, or −1.
#[unsafe(no_mangle)]
pub extern "C" fn scene() -> i32 {
    match told() {
        Some(What::Waits { scene, .. }) => scene.map_or(-1, |scene| scene as i32),
        Some(
            What::Began { scene, .. } | What::Took(Act::Clip { scene, .. } | Act::Scene(scene)),
        ) => scene as i32,
        _ => -1,
    }
}

/// The report's number: see [`what`].
#[unsafe(no_mangle)]
pub extern "C" fn number() -> f64 {
    match told() {
        Some(What::Took(act)) => f64::from(match act {
            Act::Clip { .. } => 0,
            Act::Scene(_) => 1,
            Act::Stop(_) => 2,
            Act::StopAll => 3,
            Act::Leave(_) => 4,
            Act::Halt => 5,
        }),
        Some(What::Waits { at, .. }) => at as f64,
        Some(What::Began { frames, .. }) => frames as f64,
        Some(What::Beat(beat)) => beat as f64,
        _ => 0.0,
    }
}

// ───────────── On the page's own thread ─────────────

#[derive(Default)]
struct Desk {
    set: Option<Arc<Set>>,
    played: Performance,
    view: Vec<f32>,
    saving: Option<Saving>,
    text: String,
}

fn desk<T>(f: impl FnOnce(&mut Desk) -> T) -> T {
    DESK.with_borrow_mut(f)
}

/// Make the same loops for the page. What was played is forgotten: it belongs to its tempo.
#[unsafe(no_mangle)]
pub extern "C" fn set_up(sample_rate: u32, tempo: f64) -> bool {
    desk(|d| {
        *d = Desk {
            set: loops::set(sample_rate, tempo).ok().map(Arc::new),
            ..Desk::default()
        };
        d.set.is_some()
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

/// Put a name into [`text`]: of the clip in a place of the grid, with −1 for the scene of the track, with −1 for the track
/// of the scene. False if there is none.
#[unsafe(no_mangle)]
pub extern "C" fn name(track: i32, scene: i32) -> bool {
    let at = |n: i32| usize::try_from(n).ok();
    desk(|d| {
        let name = match (at(track), at(scene)) {
            (Some(track), Some(scene)) => {
                let cell = d.set.as_ref().and_then(|set| set.cell(track, scene));
                cell.map(|cell| cell.name.clone())
            }
            (Some(track), None) => TRACK_NAMES.get(track).map(ToString::to_string),
            (None, Some(scene)) => SCENE_NAMES.get(scene).map(ToString::to_string),
            (None, None) => None,
        };
        d.text = name.unwrap_or_default();
        !d.text.is_empty()
    })
}

/// How many bars a clip lasts. 0 if that place of the grid is empty.
#[unsafe(no_mangle)]
pub extern "C" fn bars(track: usize, scene: usize) -> u32 {
    desk(|d| {
        let cell = d.set.as_ref().and_then(|set| set.cell(track, scene));
        cell.map_or(0, |cell| cell.bars)
    })
}

/// Look at a clip in this many columns. Returns where they are: for each the largest sample, from 0 to 1.
#[unsafe(no_mangle)]
pub extern "C" fn view(track: usize, scene: usize, columns: usize) -> *const f32 {
    desk(|d| {
        d.view.clear();
        d.view.resize(columns, 0.0);
        let cell = d.set.as_ref().and_then(|set| set.cell(track, scene));
        for side in cell.iter().flat_map(|cell| &cell.sides) {
            for (column, most) in d.view.iter_mut().enumerate() {
                let edge = |n: usize| n * side.len() / columns;
                let part = &side[edge(column)..edge(column + 1)];
                *most = part.iter().fold(*most, |most, x| most.max(x.abs()));
            }
        }
        d.view.as_ptr()
    })
}

/// Write down a press that the engine has taken: the output frame, and what it was as in [`press`].
#[unsafe(no_mangle)]
pub extern "C" fn note(frame: f64, kind: u32, track: usize, scene: usize) {
    if let Some(act) = act(kind, track, scene) {
        hear(frame, What::Took(act));
    }
}

/// Write down that nothing plays any more. The next press begins a new performance.
#[unsafe(no_mangle)]
pub extern "C" fn note_rest(frame: f64) {
    hear(frame, What::Rest);
}

fn hear(frame: f64, what: What) {
    let frame = frame as u64;
    desk(|d| d.played.hear(&Report { frame, what }));
}

/// How many frames were played since the first clip, up to its end or to the output frame `now`. 0 is nothing yet.
#[unsafe(no_mangle)]
pub extern "C" fn played(now: f64) -> f64 {
    desk(|d| match d.played.steps() {
        [] => 0.0,
        _ => d.played.frames(now as u64) as f64,
    })
}

/// Begin to save what was played up to the output frame `now`, with 24 bits, or 32 for floats. The first bytes are ready
/// then, see [`saved`]. If it is false, [`text`] says why.
#[unsafe(no_mangle)]
pub extern "C" fn save(now: f64, bits: u32) -> bool {
    let format = if bits == 32 {
        SampleFormat::F32
    } else {
        SampleFormat::I24
    };
    desk(|d| {
        let set = d.set.clone();
        let saving = match set {
            Some(set) => Saving::new(set, &d.played, now as u64, format),
            None => Err("there are no loops yet".into()),
        };
        d.text = saving.as_ref().err().cloned().unwrap_or_default();
        d.saving = saving.ok();
        d.saving.is_some()
    })
}

/// Make the next bytes. False when the file is complete.
#[unsafe(no_mangle)]
pub extern "C" fn save_piece() -> bool {
    desk(|d| {
        let saving = d.saving.as_mut();
        saving.is_some_and(|saving| saving.step().unwrap_or(false))
    })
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
