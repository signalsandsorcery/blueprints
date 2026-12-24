//! The piano roll behind plain exported functions, for the page and for its AudioWorklet.
//!
//! The same module runs twice:
//! - **On the page**, as the desk: the notes, every change to them, and Undo. The page draws [`note_list`] and has no notes
//!   of its own.
//! - **On the browser's audio thread**, as the engine: [`render`] is its callback, and everything else is called between
//!   two callbacks.
//!
//! After each change the page sends the desk's [`plan`] to the engine. Times are in ticks, [`ppq`] to a quarter note.
//! A function that changes something says whether anything is different after it.

// Exporting a function under a fixed name is the only thing here that Rust calls unsafe.
#![expect(unsafe_code, reason = "exported names; there is no unsafe block")]

use std::cell::RefCell;

use aethergate_web::WebRunner;
use blueprint_web::{DARK, Lights};
use piano_roll::clip::Clip;
use piano_roll::document::Document;
use piano_roll::engine::{self, Control};

/// The most frames [`render`] does at once: what browsers ask a worklet for.
const MAX_FRAMES: u32 = 128;

/// The desk, and what it hands out to be read.
struct Desk {
    document: Document,
    chosen: Vec<u32>,
    numbers: Vec<f64>,
    list: Vec<f64>,
}

impl Desk {
    fn new() -> Desk {
        Desk {
            document: Document::new(Clip::demo()),
            chosen: Vec::new(),
            numbers: Vec::new(),
            list: Vec::new(),
        }
    }
}

struct Machine {
    runner: WebRunner,
    control: Control,
    plan: Vec<f64>,
    lights: Lights,
}

impl Machine {
    /// Give the engine a change. It is heard a little ahead of the audio.
    fn change(&mut self, change: impl FnOnce(&mut Control) -> bool) -> bool {
        let from = self.control.earliest();
        self.lights.take_back(from, |f| self.control.step_at(f));
        change(&mut self.control)
    }
}

thread_local! {
    static DESK: RefCell<Desk> = RefCell::new(Desk::new());
    static MACHINE: RefCell<Option<Machine>> = const { RefCell::new(None) };
}

fn desk<T>(f: impl FnOnce(&mut Desk) -> T) -> T {
    DESK.with_borrow_mut(f)
}

fn document<T>(f: impl FnOnce(&mut Document) -> T) -> T {
    desk(|d| f(&mut d.document))
}

/// A change to the chosen notes.
fn chosen<T>(f: impl FnOnce(&mut Document) -> T) -> T {
    desk(|d| {
        d.document.choose(&d.chosen);
        f(&mut d.document)
    })
}

fn with<T>(f: impl FnOnce(&mut Machine) -> T) -> Option<T> {
    MACHINE.with_borrow_mut(|machine| machine.as_mut().map(f))
}

fn small(n: i32) -> u8 {
    n.clamp(0, 127) as u8
}

// ---- The desk ----

/// Ticks in a quarter note.
#[unsafe(no_mangle)]
pub extern "C" fn ppq() -> f64 {
    piano_roll::clip::QUARTER as f64
}

/// Ticks in the whole clip.
#[unsafe(no_mangle)]
pub extern "C" fn length() -> f64 {
    document(|d| d.clip().length() as f64)
}

/// Bars in the clip.
#[unsafe(no_mangle)]
pub extern "C" fn bars() -> u32 {
    document(|d| d.clip().bars)
}

/// Beats in a bar.
#[unsafe(no_mangle)]
pub extern "C" fn beats() -> u32 {
    document(|d| d.clip().beats.into())
}

/// What a beat is: 4 for a quarter note, 8 for an eighth.
#[unsafe(no_mangle)]
pub extern "C" fn unit() -> u32 {
    document(|d| d.clip().unit.into())
}

/// Quarter notes a minute.
#[unsafe(no_mangle)]
pub extern "C" fn tempo() -> u32 {
    document(|d| d.clip().tempo)
}

/// Set the number of bars, 1 to 16. Notes behind the end go.
#[unsafe(no_mangle)]
pub extern "C" fn set_bars(bars: u32) -> bool {
    document(|d| d.set_bars(bars))
}

/// Set the meter: 1 to 12 beats of a half, a quarter, an eighth or a sixteenth.
#[unsafe(no_mangle)]
pub extern "C" fn set_meter(beats: u32, unit: u32) -> bool {
    let small = |n: u32| n.min(u16::MAX.into()) as u16;
    document(|d| d.set_meter(small(beats), small(unit)))
}

/// Set the tempo, 30 to 300.
#[unsafe(no_mangle)]
pub extern "C" fn set_tempo(bpm: u32) -> bool {
    document(|d| d.set_tempo(bpm))
}

/// Write the notes to a list and return how many there are. [`note_list`] says where it is.
#[unsafe(no_mangle)]
pub extern "C" fn notes() -> usize {
    desk(|d| {
        let notes = &d.document.clip().notes;
        d.list.clear();
        for n in notes {
            d.list
                .extend([f64::from(n.id), n.start as f64, n.length as f64]);
            d.list.extend([n.key, n.velocity].map(f64::from));
        }
        notes.len()
    })
}

/// The list of the last [`notes`], five numbers for each: its number, start, length, key and velocity.
#[unsafe(no_mangle)]
pub extern "C" fn note_list() -> *const f64 {
    desk(|d| d.list.as_ptr())
}

/// Room for the numbers of `count` chosen notes. The changes below are for those.
#[unsafe(no_mangle)]
pub extern "C" fn chosen_room(count: usize) -> *mut u32 {
    desk(|d| {
        d.chosen.clear();
        d.chosen.resize(count.min(piano_roll::clip::MOST_NOTES), 0);
        d.chosen.as_mut_ptr()
    })
}

/// How many notes the last change made: added, duplicated or pasted.
#[unsafe(no_mangle)]
pub extern "C" fn made() -> usize {
    document(|d| d.made().len())
}

/// Their numbers.
#[unsafe(no_mangle)]
pub extern "C" fn made_list() -> *const u32 {
    document(|d| d.made().as_ptr())
}

/// Add a note and return its number, or 0 if it does not fit in.
#[unsafe(no_mangle)]
pub extern "C" fn add(start: f64, length: f64, key: i32, velocity: i32) -> u32 {
    let (start, length) = (start as i64, length as i64);
    document(|d| d.add(start, length, small(key), small(velocity))).unwrap_or(0)
}

/// Take the chosen notes out.
#[unsafe(no_mangle)]
pub extern "C" fn remove() -> bool {
    chosen(Document::remove)
}

/// The chosen notes once more, this much later.
#[unsafe(no_mangle)]
pub extern "C" fn duplicate(ticks_later: f64) -> bool {
    chosen(|d| d.duplicate(ticks_later as i64))
}

/// Set how hard the chosen notes are struck, 1 to 127.
#[unsafe(no_mangle)]
pub extern "C" fn set_velocity(velocity: i32) -> bool {
    chosen(|d| d.set_velocity(small(velocity)))
}

/// Move the starts of the chosen notes towards a grid, all the way with a strength of 1.
#[unsafe(no_mangle)]
pub extern "C" fn quantize(grid_ticks: f64, strength: f64) -> bool {
    chosen(|d| d.quantize(grid_ticks as i64, strength))
}

/// Remember the chosen notes.
#[unsafe(no_mangle)]
pub extern "C" fn copy() -> bool {
    chosen(Document::copy)
}

/// Put what was copied in, the first of its notes at this tick.
#[unsafe(no_mangle)]
pub extern "C" fn paste(at_tick: f64) -> bool {
    document(|d| d.paste(at_tick as i64))
}

/// Take hold of the chosen notes. Until [`drop_notes`] everything is one step for Undo.
#[unsafe(no_mangle)]
pub extern "C" fn grab() -> bool {
    chosen(Document::grab)
}

/// Move the held notes this far from where they were taken hold of.
#[unsafe(no_mangle)]
pub extern "C" fn drag(by_ticks: f64, by_keys: i32) -> bool {
    document(|d| d.drag(by_ticks as i64, by_keys))
}

/// Make the held notes this much longer than they were, or shorter.
#[unsafe(no_mangle)]
pub extern "C" fn stretch(by_ticks: f64) -> bool {
    document(|d| d.stretch(by_ticks as i64))
}

/// Strike the held notes this much harder than they were, or softer.
#[unsafe(no_mangle)]
pub extern "C" fn bend(by_velocity: i32) -> bool {
    document(|d| d.bend(by_velocity))
}

/// Let go of the held notes and keep the change.
#[unsafe(export_name = "drop")]
pub extern "C" fn drop_notes() -> bool {
    document(Document::release)
}

/// Let go, and put them back where they were.
#[unsafe(no_mangle)]
pub extern "C" fn cancel() {
    document(Document::cancel);
}

/// Take the last step back.
#[unsafe(no_mangle)]
pub extern "C" fn undo() -> bool {
    document(Document::undo)
}

/// Do it again.
#[unsafe(no_mangle)]
pub extern "C" fn redo() -> bool {
    document(Document::redo)
}

thread_local!(static NAME: RefCell<&'static str> = const { RefCell::new("") });

fn name(name: Option<&'static str>) -> usize {
    NAME.set(name.unwrap_or(""));
    NAME.with_borrow(|name| name.len())
}

/// The name of the step that [`undo`] takes back, for the button. Returns its length in bytes, 0 if there is none;
/// [`text`] says where it is.
#[unsafe(no_mangle)]
pub extern "C" fn undo_name() -> usize {
    name(document(|d| d.undo_name()))
}

/// The same for [`redo`].
#[unsafe(no_mangle)]
pub extern "C" fn redo_name() -> usize {
    name(document(|d| d.redo_name()))
}

/// Where the last name is, as UTF-8.
#[unsafe(no_mangle)]
pub extern "C" fn text() -> *const u8 {
    NAME.with_borrow(|name| name.as_ptr())
}

/// The example in place of what is there, as one step.
#[unsafe(no_mangle)]
pub extern "C" fn demo() -> bool {
    document(|d| d.replace("Example", Clip::demo()))
}

/// Write the clip as numbers for the engine and return how many. [`plan`] says where they are.
#[unsafe(no_mangle)]
pub extern "C" fn pack() -> usize {
    desk(|d| {
        d.document.clip().pack(&mut d.numbers);
        d.numbers.len()
    })
}

/// The numbers of the last [`pack`].
#[unsafe(no_mangle)]
pub extern "C" fn plan() -> *const f64 {
    desk(|d| d.numbers.as_ptr())
}

// ---- The engine ----

/// Build the engine at the browser's sample rate. False if it cannot run at that rate.
#[unsafe(no_mangle)]
pub extern "C" fn start(sample_rate: u32) -> bool {
    let (process, ready) = engine::deferred(false);
    // `WebRunner::new` prepares the process, and that sends the control side back.
    let runner = WebRunner::new(process, sample_rate, 2, MAX_FRAMES);
    let Ok(Ok(control)) = ready.try_recv() else {
        return false;
    };
    MACHINE.set(Some(Machine {
        runner,
        control,
        plan: Vec::new(),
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
        // Sending events fails only on a clip the engine has already refused.
        let _ = m.control.pump();
        m.runner.render_quantum(frames);
    });
}

/// Room for a plan of so many numbers.
#[unsafe(no_mangle)]
pub extern "C" fn plan_room(count: usize) -> *mut f64 {
    with(|m| {
        m.plan.clear();
        m.plan
            .resize(count.min(5 * (1 + piano_roll::clip::MOST_NOTES)), 0.0);
        m.plan.as_mut_ptr()
    })
    .unwrap_or(std::ptr::null_mut())
}

/// Play the plan that was written there from now on. False if it is none.
#[unsafe(no_mangle)]
pub extern "C" fn apply() -> bool {
    with(|m| {
        let Some(clip) = Clip::unpack(&m.plan) else {
            return false;
        };
        m.change(|control| control.apply(&clip).is_ok())
    })
    .unwrap_or(false)
}

/// Play from a tick.
#[unsafe(no_mangle)]
pub extern "C" fn play(from_tick: f64) -> bool {
    with(|m| m.change(|control| control.play(from_tick as i64).is_ok())).unwrap_or(false)
}

/// Stop.
#[unsafe(no_mangle)]
pub extern "C" fn stop() -> bool {
    with(|m| m.change(|control| control.stop().is_ok())).unwrap_or(false)
}

/// Whether it begins again at the end, or stops there.
#[unsafe(no_mangle)]
pub extern "C" fn set_loop(on: bool) -> bool {
    with(|m| m.change(|control| control.set_looping(on).is_ok())).unwrap_or(false)
}

/// Press a piano key in the next block.
#[unsafe(no_mangle)]
pub extern "C" fn press_key(key: i32, velocity: i32) -> bool {
    with(|m| m.control.press(small(key), small(velocity))).unwrap_or(false)
}

/// Let it go.
#[unsafe(no_mangle)]
pub extern "C" fn release_key(key: i32) -> bool {
    with(|m| m.control.let_go(small(key))).unwrap_or(false)
}

/// Go to the next step that begins within 50 ms, for the page's playhead: see [`light_step`], [`light_frame`],
/// [`light_tick`] and [`per_frame`]. Call it until it says false. After a change, steps from [`light_frame`] on are
/// announced again.
#[unsafe(no_mangle)]
pub extern "C" fn next_light() -> bool {
    with(|m| {
        let until = m.control.now() + u64::from(m.control.rate() / 20);
        m.lights.next(until, |f| m.control.step_at(f))
    })
    .unwrap_or(false)
}

/// The step announced last: -1 when nothing plays, and otherwise a number that says only that something is new.
#[unsafe(no_mangle)]
pub extern "C" fn light_step() -> i32 {
    with(|m| m.lights.step()).unwrap_or(DARK)
}

/// The frame it begins on, counted from the first frame rendered.
#[unsafe(no_mangle)]
pub extern "C" fn light_frame() -> f64 {
    with(|m| m.lights.frame() as f64).unwrap_or(0.0)
}

/// The tick that is played on that frame.
#[unsafe(no_mangle)]
pub extern "C" fn light_tick() -> f64 {
    with(|m| m.control.tick_at(m.lights.frame()))
        .flatten()
        .map_or(0.0, |tick| tick as f64)
}

/// Ticks from one frame to the next.
#[unsafe(no_mangle)]
pub extern "C" fn per_frame() -> f64 {
    with(|m| m.control.ticks_per_frame()).unwrap_or(0.0)
}
