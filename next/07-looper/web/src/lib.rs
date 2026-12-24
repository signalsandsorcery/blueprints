//! The looper behind plain exported functions, for an AudioWorklet.
//!
//! The browser's audio thread runs one instance of this module. [`render`] is its callback, and everything that makes or
//! frees memory ([`press`], [`tempo`]) is called between two callbacks.

// Exporting a function under a fixed name is the only thing here that Rust calls unsafe.
#![expect(unsafe_code, reason = "exported names; there is no unsafe block")]

use std::cell::RefCell;

use aethergate_web::WebRunner;
use looper::engine::{self, Act, Control};
use looper::looper::{COLUMNS, Report, What};
use looper::voice::Sound;

/// The most frames [`render`] does at once: what browsers ask a worklet for.
const MAX_FRAMES: u32 = 128;

struct Machine {
    runner: WebRunner,
    control: Control,
    report: Option<Report>,
    reports: i32,
    picture: Vec<f32>,
}

thread_local! {
    static MACHINE: RefCell<Option<Machine>> = const { RefCell::new(None) };
}

fn with<T>(f: impl FnOnce(&mut Machine) -> T) -> Option<T> {
    MACHINE.with_borrow_mut(|machine| machine.as_mut().map(f))
}

/// Do something with the control side. False if the engine did not take it.
fn done(f: impl FnOnce(&mut Control) -> Result<(), String>) -> bool {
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
        report: None,
        reports: 0,
        picture: vec![0.0; COLUMNS],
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

/// Another tempo, from the next bar on. While there are layers it changes nothing.
#[unsafe(no_mangle)]
pub extern "C" fn tempo(tempo: f64) -> bool {
    done(|c| c.tempo(tempo))
}

/// Press something: 0 Play, 1 Stop, 2 Record so many `bars`, 3 Undo, 4 Redo, 5 clear.
#[unsafe(no_mangle)]
pub extern "C" fn press(kind: u32, bars: u32) -> bool {
    let act = match kind {
        0 => Act::Play,
        1 => Act::Stop,
        2 => Act::Record(bars),
        3 => Act::Undo,
        4 => Act::Redo,
        5 => Act::Clear,
        _ => return false,
    };
    done(|c| c.act(act))
}

/// A pad goes down now. `id` is a number of your own, by which [`up`] lets it go.
#[unsafe(no_mangle)]
pub extern "C" fn down(sound: usize, id: u32, pad: usize, velocity: f32) -> bool {
    let sound = Sound::ALL.get(sound).copied();
    sound.is_some_and(|sound| done(|c| c.pad_down(sound, id.into(), pad, velocity, 0)))
}

/// A pad goes up now.
#[unsafe(no_mangle)]
pub extern "C" fn up(sound: usize, id: u32) -> bool {
    let sound = Sound::ALL.get(sound).copied();
    sound.is_some_and(|sound| done(|c| c.pad_up(sound, id.into(), 0)))
}

/// How loud a layer is: 1 is as it was played.
#[unsafe(no_mangle)]
pub extern "C" fn level(layer: usize, level: f32) -> bool {
    done(|c| c.level(layer, level))
}

/// Whether a layer is silent for now.
#[unsafe(no_mangle)]
pub extern "C" fn mute(layer: usize, mute: bool) -> bool {
    done(|c| c.mute(layer, mute))
}

/// Whether the beat is heard.
#[unsafe(no_mangle)]
pub extern "C" fn beat(on: bool) -> bool {
    done(|c| c.beat(on))
}

/// How many numbers there are at [`picture`].
#[unsafe(no_mangle)]
pub extern "C" fn columns() -> usize {
    COLUMNS
}

/// The picture of a layer as it is now: the largest sample in each of its columns.
#[unsafe(no_mangle)]
pub extern "C" fn picture(layer: usize) -> *const f32 {
    with(|m| {
        for (n, column) in m.picture.iter_mut().enumerate() {
            *column = m.control.pictures().column(layer, n);
        }
        m.picture.as_ptr()
    })
    .unwrap_or(std::ptr::null())
}

/// Orders and reports that were lost. It should stay 0.
#[unsafe(no_mangle)]
pub extern "C" fn lost() -> f64 {
    with(|m| m.control.lost() as f64).unwrap_or(0.0)
}

/// Go to the next report of the engine: see [`what`]. Call it until it says false.
#[unsafe(no_mangle)]
pub extern "C" fn next_light() -> bool {
    with(|m| {
        m.report = m.control.report();
        m.reports = m.reports % 1_000_000 + 1;
        m.report.is_some()
    })
    .unwrap_or(false)
}

fn told() -> Option<What> {
    with(|m| m.report).flatten().map(|report| report.what)
}

/// A number from 1 up, another one for each report. −1 if everything is silent now.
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
    with(|m| m.report)
        .flatten()
        .map_or(f64::INFINITY, |report| report.frame as f64)
}

/// What the report is about:
///
/// | | | [`layer`] | [`number`] |
/// | --- | --- | --- | --- |
/// | 0 | the loop runs | | |
/// | 1 | a sixteenth begins | | its number from 0 |
/// | 2 | recording will begin on a bar | | |
/// | 3 | nothing waits any more | | |
/// | 4 | a layer is recorded | which | for how many frames |
/// | 5 | a layer begins a round | which | how many frames it lasts |
/// | 6 | what was being recorded is thrown away | which | |
/// | 7 | a layer was taken off | which | |
/// | 8 | a layer is back | which | |
/// | 9 | all layers are gone | | |
/// | 10 | a press changed nothing | | |
/// | 11 | everything is silent | | |
#[unsafe(no_mangle)]
pub extern "C" fn what() -> i32 {
    match told() {
        None => -1,
        Some(What::Begins) => 0,
        Some(What::Step(..)) => 1,
        Some(What::Waits) => 2,
        Some(What::Left) => 3,
        Some(What::Records(..)) => 4,
        Some(What::Round(..)) => 5,
        Some(What::Thrown(_)) => 6,
        Some(What::Undone(_)) => 7,
        Some(What::Redone(_)) => 8,
        Some(What::Cleared) => 9,
        Some(What::Nothing) => 10,
        Some(What::Rest) => 11,
    }
}

/// The layer that the report is about, or −1.
#[unsafe(no_mangle)]
pub extern "C" fn layer() -> i32 {
    match told() {
        Some(
            What::Records(layer, _)
            | What::Round(layer, _)
            | What::Thrown(layer)
            | What::Undone(layer)
            | What::Redone(layer),
        ) => layer as i32,
        _ => -1,
    }
}

/// The report's number: see [`what`].
#[unsafe(no_mangle)]
pub extern "C" fn number() -> f64 {
    match told() {
        Some(What::Records(_, frames) | What::Round(_, frames)) => frames as f64,
        Some(What::Step(step, _)) => step as f64,
        _ => 0.0,
    }
}
