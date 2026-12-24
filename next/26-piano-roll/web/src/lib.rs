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
use piano_roll::midi;

/// The most frames [`render`] does at once: what browsers ask a worklet for.
const MAX_FRAMES: u32 = 128;

/// The desk, and what it hands out to be read.
struct Desk {
    document: Document,
    chosen: Vec<u32>,
    numbers: Vec<f64>,
    list: Vec<f64>,
    /// A file: the one the page wrote to be opened, or the one that was saved last.
    file: Vec<u8>,
    /// Why the last file was not opened, and what it had that the roll does not hold.
    reason: String,
    left_out: String,
}

impl Desk {
    fn new() -> Desk {
        Desk {
            document: Document::new(Clip::demo()),
            chosen: Vec::new(),
            numbers: Vec::new(),
            list: Vec::new(),
            file: Vec::new(),
            reason: String::new(),
            left_out: String::new(),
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

thread_local!(static TEXT: RefCell<String> = const { RefCell::new(String::new()) });

/// Keep a text for the page. Returns its length in bytes; [`text`] says where it is.
fn say(words: &str) -> usize {
    TEXT.with_borrow_mut(|text| {
        text.clear();
        text.push_str(words);
        text.len()
    })
}

fn name(name: Option<&'static str>) -> usize {
    say(name.unwrap_or(""))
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

/// Where the last text is, as UTF-8: a name, a reason, or what was left out.
#[unsafe(no_mangle)]
pub extern "C" fn text() -> *const u8 {
    TEXT.with_borrow(|text| text.as_ptr())
}

/// Room for a MIDI file of `length` bytes. Write the file there, then call [`open_file`]. Null if it is longer than
/// 1 MiB, which no file for sixteen bars is.
#[unsafe(no_mangle)]
pub extern "C" fn file_room(length: usize) -> *mut u8 {
    desk(|d| {
        d.file.clear();
        if length > midi::LARGEST {
            return std::ptr::null_mut();
        }
        d.file.resize(length, 0);
        d.file.as_mut_ptr()
    })
}

/// Open the file in [`file_room`] in place of what is there, as one step for Undo. False if it is refused: then
/// nothing has changed, and [`reason`] says why. If it is taken, [`left_out`] says what it had that the roll does
/// not hold.
#[unsafe(no_mangle)]
pub extern "C" fn open_file() -> bool {
    desk(|d| {
        let opened = midi::open(&d.file);
        d.file.clear();
        d.reason.clear();
        d.left_out.clear();
        match opened {
            Ok((clip, left)) => {
                d.left_out = left.to_string();
                // The same notes as before are no step, and still the file was taken.
                d.document.replace("Open", clip);
                true
            }
            Err(reason) => {
                d.reason = reason;
                false
            }
        }
    })
}

/// Why the last [`open_file`] refused its file. Returns the length of the sentence in bytes, 0 if it did not refuse;
/// [`text`] says where it is.
#[unsafe(no_mangle)]
pub extern "C" fn reason() -> usize {
    desk(|d| say(&d.reason))
}

/// What the file of the last [`open_file`] had that the roll does not hold, such as notes behind the sixteenth bar
/// or a second tempo. Returns the length of the sentence in bytes, 0 if the roll has all of it; [`text`] says where
/// it is.
#[unsafe(no_mangle)]
pub extern "C" fn left_out() -> usize {
    desk(|d| say(&d.left_out))
}

/// Write the notes as a MIDI file of one track, with the tempo, the meter and the length of the clip. Returns the
/// file's length in bytes; [`file()`] says where it is.
#[unsafe(no_mangle)]
pub extern "C" fn save_file() -> usize {
    desk(|d| {
        d.file = midi::save(d.document.clip()).unwrap_or_default();
        d.file.len()
    })
}

/// The file of the last [`save_file`].
#[unsafe(no_mangle)]
pub extern "C" fn file() -> *const u8 {
    desk(|d| d.file.as_ptr())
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

#[cfg(test)]
mod tests {
    use super::*;

    fn words(length: usize) -> String {
        TEXT.with_borrow(|text| {
            assert_eq!(text.len(), length);
            text.clone()
        })
    }

    fn write_file(bytes: &[u8]) -> bool {
        let room = file_room(bytes.len());
        if room.is_null() {
            return false;
        }
        desk(|d| d.file.copy_from_slice(bytes));
        true
    }

    fn all_notes() -> Vec<f64> {
        notes();
        desk(|d| d.list.clone())
    }

    #[test]
    fn a_file_is_saved_opened_and_refused_through_the_page_s_calls() {
        // Save the example as the page does: a length, and where the bytes are.
        let length = save_file();
        let saved = desk(|d| d.file.clone());
        assert!(length > 100 && saved.len() == length && saved.starts_with(b"MThd"));
        let before = all_notes();

        // Change the clip, then open what was saved: the notes are back, as one step with a name.
        assert!(set_tempo(140) && tempo() == 140);
        let chosen = chosen_room(1);
        assert!(!chosen.is_null());
        desk(|d| d.chosen[0] = before[0] as u32);
        assert!(remove() && all_notes().len() == before.len() - 5);
        assert!(write_file(&saved) && open_file());
        assert_eq!((reason(), left_out(), tempo()), (0, 0, 100));
        // The notes have new numbers. Everything else about them is as it was.
        let same =
            |a: &[f64], b: &[f64]| a.chunks(5).zip(b.chunks(5)).all(|(a, b)| a[1..] == b[1..]);
        let after = all_notes();
        assert!(after.len() == before.len() && same(&after, &before));
        // The file's bytes were let go: a second call has nothing to open, and changes nothing.
        assert!(!open_file() && reason() > 0 && all_notes() == after);
        assert_eq!(words(undo_name()), "Open");
        assert!(undo() && all_notes().len() == before.len() - 5);

        // A file that is none changes nothing and says why.
        let held = all_notes();
        assert!(write_file(b"not a song") && !open_file());
        assert_eq!(words(reason()), "not a MIDI file (at byte 0)");
        assert_eq!((left_out(), all_notes()), (0, held));
        // The room for a file was given back: a second call opens nothing.
        assert!(!open_file());
        assert_eq!(words(reason()), "not a MIDI file (at byte 0)");

        // A file with more than the roll holds is taken, and the page is told what it left out.
        let mut two = saved.clone();
        // A second tempo, a quarter note in: the delta time 0x81 0xD2 0x00 is 26 880 ticks.
        let end = two.len() - 4;
        assert_eq!(two[end..], [0, 0xFF, 0x2F, 0]);
        two.truncate(end);
        let track_length = u32::from_be_bytes([two[18], two[19], two[20], two[21]]);
        two.extend([
            0x81, 0xD2, 0x00, 0xFF, 0x51, 3, 0x07, 0xA1, 0x20, 0, 0xFF, 0x2F, 0,
        ]);
        two[18..22].copy_from_slice(&(track_length + 9).to_be_bytes());
        assert!(write_file(&two) && open_file());
        assert!(words(left_out()).starts_with("changes of tempo: 1"));

        // No room for a file larger than a megabyte.
        assert!(file_room(midi::LARGEST + 1).is_null() && !file_room(midi::LARGEST).is_null());
        assert!(!open_file());
    }
}
