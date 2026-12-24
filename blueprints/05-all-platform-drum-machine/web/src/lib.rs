//! The drum machine behind plain exported functions, for an AudioWorklet.
//!
//! `page/worklet.js` calls these on the browser's audio thread. A page has no second thread that can share memory with
//! that one (a shared `WebAssembly.Memory` needs special headers, which many static hosts cannot send), so both halves
//! of the engine live here:
//!
//! - [`render`] is the audio callback. It pumps the control side and renders one block. It never allocates.
//! - [`set_step`], [`apply`], [`play`], [`stop`], [`choose`] and [`tap`] are called from a message handler, between two callbacks.
//!   [`apply`] allocates, because `procession` takes a new timeline by reference to `Vec`s.
//!
//! The device half is `aethergate-web`'s [`WebRunner`], which runs the very same `Process` as the desktop app.

// Exporting a function under a fixed name is the only thing here that Rust calls unsafe.
#![expect(unsafe_code, reason = "exported names; there is no unsafe block")]

use std::cell::RefCell;

use aethergate_web::WebRunner;
use blueprint_web::{DARK, Lights};
use drum_machine::engine::{self, Control, Settings};
use drum_machine::kit::PADS;
use drum_machine::pattern::{Meter, Pattern, Step};

/// The most frames [`render`] does at once: what browsers ask a worklet for. A change is heard three blocks ahead at
/// the earliest, so a larger number here would make every edit later.
const MAX_FRAMES: u32 = 128;

struct Machine {
    runner: WebRunner,
    control: Control,
    /// The pattern being written by `set_step`, until `apply`.
    draft: Pattern,
    lights: Lights,
}

fn step_at(control: &Control, frame: u64) -> i32 {
    control.step_at(frame).map_or(DARK, |step| step as i32)
}

impl Machine {
    /// Give the engine a change. It is heard a little ahead of the audio.
    fn change(&mut self, change: impl FnOnce(&mut Control) -> bool) -> bool {
        let from = self.control.earliest();
        self.lights.take_back(from, |f| step_at(&self.control, f));
        change(&mut self.control)
    }
}

thread_local!(static MACHINE: RefCell<Option<Machine>> = const { RefCell::new(None) });

fn with<T>(f: impl FnOnce(&mut Machine) -> T) -> Option<T> {
    MACHINE.with_borrow_mut(|machine| machine.as_mut().map(f))
}

/// Build the engine at the browser's sample rate. False if it cannot run at that rate.
#[unsafe(no_mangle)]
pub extern "C" fn start(sample_rate: u32) -> bool {
    let (process, ready) = engine::deferred(Settings::default());
    // `WebRunner::new` prepares the process, and that sends the control side back.
    let runner = WebRunner::new(process, sample_rate, 2, MAX_FRAMES);
    let Ok(Ok(control)) = ready.try_recv() else {
        return false;
    };
    MACHINE.set(Some(Machine {
        runner,
        control,
        draft: Pattern::empty(),
        lights: Lights::default(),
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
        // Sending events fails only on a pattern the engine has already refused in `apply`.
        let _ = m.control.pump();
        m.runner.render_quantum(frames);
    });
}

/// Go to the next step that begins within 50 ms, for the page's light: see [`light_step`] and [`light_frame`]. Call it
/// until it says false. The page is told early because its thread can be busy when the step sounds.
///
/// After [`apply`], [`play`] or [`stop`], steps from [`light_frame`] on are announced again.
#[unsafe(no_mangle)]
pub extern "C" fn next_light() -> bool {
    with(|m| {
        let until = m.control.now() + u64::from(m.control.rate() / 20);
        m.lights.next(until, |f| step_at(&m.control, f))
    })
    .unwrap_or(false)
}

/// The step announced last, counted from 0, or -1 when stopped.
#[unsafe(no_mangle)]
pub extern "C" fn light_step() -> i32 {
    with(|m| m.lights.step()).unwrap_or(DARK)
}

/// The frame that step begins on, counted from the first frame rendered.
#[unsafe(no_mangle)]
pub extern "C" fn light_frame() -> f64 {
    with(|m| m.lights.frame() as f64).unwrap_or(0.0)
}

fn step(value: u32) -> Step {
    match value {
        1 => Step::On,
        2 => Step::Accent,
        _ => Step::Off,
    }
}

/// Write one step of the next pattern: 0 off, 1 hit, 2 accent. Heard after [`apply`].
#[unsafe(no_mangle)]
pub extern "C" fn set_step(pad: usize, at: usize, value: u32) {
    with(|m| m.draft = m.draft.with_step(pad, at, step(value)));
}

/// Make the written steps the pattern, with this meter (3 and 4 for 3/4), tempo and swing. False if the engine refused it.
#[unsafe(no_mangle)]
pub extern "C" fn apply(beats: u32, beat: u32, milli_bpm: u32, swing: u32) -> bool {
    let signature = (beats.try_into().ok(), beat.try_into().ok());
    let (Some(beats), Some(beat)) = signature else {
        return false;
    };
    let Some(meter) = Meter::with_signature((beats, beat)) else {
        return false;
    };
    with(|m| {
        let swing = u8::try_from(swing).unwrap_or(u8::MAX);
        m.draft = m
            .draft
            .with_meter(meter)
            .with_tempo(milli_bpm)
            .with_swing(swing);
        let draft = m.draft;
        m.change(|control| control.apply(&draft).is_ok())
    })
    .unwrap_or(false)
}

/// Start the bar.
#[unsafe(no_mangle)]
pub extern "C" fn play() -> bool {
    with(|m| m.change(|control| control.play().is_ok())).unwrap_or(false)
}

/// Stop, and go back to the start of the bar. Sounds already started ring out.
#[unsafe(no_mangle)]
pub extern "C" fn stop() -> bool {
    with(|m| m.change(|control| control.stop().is_ok())).unwrap_or(false)
}

/// Strike a pad: 1 a hit, 2 an accent. It sounds in the next block.
#[unsafe(no_mangle)]
pub extern "C" fn tap(pad: usize, value: u32) -> bool {
    with(|m| m.control.tap(pad, step(value))).unwrap_or(false)
}

/// Choose each pad's sound, playing or not: eight digits from 0 to 8, the first pad's first, read as one number. 0 is the
/// synthesized sound. Hits from the next block on have it, and so has a [`tap`] after this. False if it is no such number.
#[unsafe(no_mangle)]
pub extern "C" fn choose(digits: u32) -> bool {
    let mut sounds = [0; PADS];
    let mut rest = digits;
    for sound in sounds.iter_mut().rev() {
        *sound = (rest % 10) as u8;
        rest /= 10;
    }
    rest == 0 && with(|m| m.control.choose(sounds)).unwrap_or(false)
}
