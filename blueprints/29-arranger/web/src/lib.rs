//! The arranger behind plain exported functions, for an AudioWorklet and for the page itself.
//!
//! The browser's audio thread runs one instance of this module: [`render`] is its callback, and the other functions of the
//! first part are called between two callbacks. The page runs a second instance. It reads files, holds the document with
//! its Undo, and saves. Each sound travels once from one to the other; after that an arrangement is only a few numbers for
//! each clip.

// Exporting a function under a fixed name is the only thing here that Rust calls unsafe.
#![expect(unsafe_code, reason = "exported names; there is no unsafe block")]

use std::cell::RefCell;
use std::sync::Arc;

use aethergate_web::WebRunner;
use arranger::arrangement::Arrangement;
use arranger::demo;
use arranger::document::{Document, Hold};
use arranger::engine::{self, Control, Now, Report};
use arranger::save::{SampleFormat, Saving};
use arranger::sound::{PIECE, Reader, Sound};

/// The most frames [`render`] does at once: what browsers ask a worklet for.
const MAX_FRAMES: u32 = 128;

// ───────────── On the audio thread ─────────────

struct Machine {
    runner: WebRunner,
    control: Control,
    sounds: Vec<Arc<Sound>>,
    /// A sound while it arrives, and where its next piece is put first.
    arriving: Option<Sound>,
    piece: [Vec<f32>; 2],
    plan: Vec<f64>,
    report: Option<Report>,
    reports: i32,
}

thread_local! {
    static MACHINE: RefCell<Option<Machine>> = const { RefCell::new(None) };
    static DESK: RefCell<Option<Desk>> = const { RefCell::new(None) };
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

/// Make room for sound number `id` of this many frames, at the engine's own rate. Its pieces follow, by [`arrived`].
#[unsafe(no_mangle)]
pub extern "C" fn expect(id: u32, channels: usize, frames: usize) {
    with(|m| {
        let mut sound = Sound::with_room(m.control.rate(), channels, frames);
        sound.id = id;
        m.arriving = Some(sound);
    });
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
        if let Some(sound) = &mut m.arriving {
            let frames = frames.min(PIECE);
            sound.push([&m.piece[0][..frames], &m.piece[1][..frames]]);
        }
    });
}

/// That was the last piece. Clips can use the sound.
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

/// Make room for an arrangement of this many numbers, and say where to write them: see [`packed`].
#[unsafe(no_mangle)]
pub extern "C" fn plan_room(numbers: usize) -> *mut f64 {
    with(|m| {
        m.plan.clear();
        m.plan.resize(numbers, 0.0);
        m.plan.as_mut_ptr()
    })
    .unwrap_or(std::ptr::null_mut())
}

/// Play this arrangement from now on. False if a sound of it has not arrived.
#[unsafe(no_mangle)]
pub extern "C" fn plan() -> bool {
    with(|m| {
        let song = Arrangement::unpack(&m.plan, &m.sounds)?;
        m.control.show(Arc::new(song)).ok()
    })
    .flatten()
    .is_some()
}

/// Give the page's arrangement to the engine, where both are on one thread. A browser copies the numbers instead, from
/// [`packed`] to [`plan_room`]. For the native test.
pub fn hand_over() -> bool {
    pack(false);
    let numbers = desk(|d| d.numbers.clone());
    with(|m| m.plan = numbers);
    plan()
}

/// Play from a frame, whether it plays already or not.
#[unsafe(no_mangle)]
pub extern "C" fn play(at: usize) -> bool {
    order(|c| c.play(at))
}

/// Stop.
#[unsafe(no_mangle)]
pub extern "C" fn stop() -> bool {
    order(Control::stop)
}

/// Begin again at the end, or stop there.
#[unsafe(no_mangle)]
pub extern "C" fn set_again(again: bool) -> bool {
    order(|c| c.set_again(again))
}

/// Go to the next report of the engine: see [`light_step`], [`light_frame`], [`place`], [`ended`] and [`too_loud`]. Call it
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

fn reported(now: Now) -> bool {
    report().is_some_and(|r| r.now == now)
}

/// A number from 1 up, another one for each report, if it plays from the reported frame on. −1 if it stands.
#[unsafe(no_mangle)]
pub extern "C" fn light_step() -> i32 {
    if reported(Now::Playing) || reported(Now::TooLoud) {
        with(|m| m.reports).unwrap_or(1)
    } else {
        -1
    }
}

/// Whether it stands because the arrangement is over.
#[unsafe(no_mangle)]
pub extern "C" fn ended() -> bool {
    reported(Now::Ended)
}

/// Whether the report is about samples above full level.
#[unsafe(no_mangle)]
pub extern "C" fn too_loud() -> bool {
    reported(Now::TooLoud)
}

/// The output frame of the report. With none it is infinite: a report is made when its sound is, so none is ever taken
/// back.
#[unsafe(no_mangle)]
pub extern "C" fn light_frame() -> f64 {
    report().map_or(f64::INFINITY, |r| r.frame as f64)
}

/// The place in the arrangement, in frames.
#[unsafe(no_mangle)]
pub extern "C" fn place() -> f64 {
    report().map_or(0.0, |r| r.at as f64)
}

// ───────────── On the page's own thread ─────────────

#[derive(Default)]
struct Desk {
    bytes: Vec<u8>,
    reader: Option<Reader>,
    /// The sounds, by their number from 1.
    sounds: Vec<Arc<Sound>>,
    document: Document,
    numbers: Vec<f64>,
    view: Vec<[f32; 2]>,
    saving: Option<Saving>,
    text: String,
}

impl Desk {
    fn sound(&self, id: u32) -> Option<&Arc<Sound>> {
        self.sounds.iter().find(|sound| sound.id == id)
    }
}

fn desk<T>(f: impl FnOnce(&mut Desk) -> T) -> T {
    DESK.with_borrow_mut(|desk| f(desk.get_or_insert_default()))
}

/// Begin with the seven sounds and the song made of them.
#[unsafe(no_mangle)]
pub extern "C" fn demo_song() {
    desk(|d| {
        d.sounds = demo::sounds();
        d.document = Document::new(demo::song(&d.sounds));
    });
}

/// Take every clip away, as one step.
#[unsafe(no_mangle)]
pub extern "C" fn clear() -> bool {
    desk(|d| d.document.clear())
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

/// Read the header of the file. If it is false, [`text`] says why.
#[unsafe(no_mangle)]
pub extern "C" fn open_file() -> bool {
    desk(|d| match Reader::open(std::mem::take(&mut d.bytes)) {
        Ok(reader) => {
            d.reader = Some(reader);
            true
        }
        Err(why) => {
            d.text = why;
            false
        }
    })
}

/// Read the next piece of it. False when it is complete: then [`take_sound`].
#[unsafe(no_mangle)]
pub extern "C" fn read_piece() -> bool {
    desk(|d| d.reader.as_mut().is_some_and(Reader::piece))
}

/// Make the file that was read a sound of the song, at the song's sample rate. Returns its number, or 0: then [`text`]
/// says why.
#[unsafe(no_mangle)]
pub extern "C" fn take_sound() -> u32 {
    desk(|d| {
        let Some(mut sound) = d.reader.take().map(Reader::into_sound) else {
            return 0;
        };
        if sound.hertz() != demo::RATE {
            sound = match sound.converted(demo::RATE) {
                Ok(sound) => sound,
                Err(why) => {
                    d.text = why;
                    return 0;
                }
            };
        }
        sound.id = d.sounds.len() as u32 + 1;
        let id = sound.id;
        d.sounds.push(Arc::new(sound));
        id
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

/// How many sounds there are. Their numbers begin at 1.
#[unsafe(no_mangle)]
pub extern "C" fn sounds() -> u32 {
    desk(|d| d.sounds.len() as u32)
}

/// Put the name of a sound into [`text`].
#[unsafe(no_mangle)]
pub extern "C" fn sound_name(id: u32) {
    desk(|d| d.text = d.sound(id).map(|s| s.name.clone()).unwrap_or_default());
}

/// The channels of a sound, 1 or 2.
#[unsafe(no_mangle)]
pub extern "C" fn sound_channels(id: u32) -> usize {
    desk(|d| d.sound(id).map_or(0, |sound| sound.samples().len()))
}

/// Its length in frames.
#[unsafe(no_mangle)]
pub extern "C" fn sound_frames(id: u32) -> usize {
    desk(|d| d.sound(id).map_or(0, |sound| sound.samples()[0].len()))
}

/// Where a channel's samples are.
#[unsafe(no_mangle)]
pub extern "C" fn sound_samples(id: u32, channel: usize) -> *const f32 {
    desk(|d| {
        let sound = d.sound(id);
        sound
            .and_then(|sound| sound.samples().get(channel))
            .map_or(std::ptr::null(), |samples| samples.as_ptr())
    })
}

/// Look at the frames of a sound from `from` up to `to` in this many columns. Returns where they are: for each the lowest
/// and the highest sample.
#[unsafe(no_mangle)]
pub extern "C" fn view(id: u32, from: usize, to: usize, columns: usize) -> *const f32 {
    desk(|d| {
        d.view.clear();
        d.view.resize(columns, [0.0; 2]);
        if let Some(sound) = d.sounds.iter().find(|sound| sound.id == id) {
            sound.view(from, to, &mut d.view);
        }
        d.view.as_ptr().cast()
    })
}

/// Write the clips as numbers, eleven for each, by track and then by time. With `heard`, each has the fades and the length
/// that it has where it overlaps with another one. Returns how many numbers there are; [`packed`] says where.
#[unsafe(no_mangle)]
pub extern "C" fn pack(heard: bool) -> usize {
    desk(|d| {
        let song = d.document.arrangement();
        let clips = if heard { song.heard() } else { song.clips() };
        Arrangement::pack(clips, &mut d.numbers);
        d.numbers.len()
    })
}

/// Where the numbers are: the clip's number, its track, its start; the sound's number, the first frame of it, how many;
/// the level; the length of the fade in and how much of that was before the clip; the same of the fade out.
#[unsafe(no_mangle)]
pub extern "C" fn packed() -> *const f64 {
    desk(|d| d.numbers.as_ptr())
}

/// The arrangement's length in frames.
#[unsafe(no_mangle)]
pub extern "C" fn length() -> usize {
    desk(|d| d.document.arrangement().frames())
}

/// Place a whole sound. Returns the clip's number, or 0.
#[unsafe(no_mangle)]
pub extern "C" fn place_sound(id: u32, track: usize, start: usize) -> u32 {
    desk(|d| {
        let sound = Arc::clone(d.sound(id)?);
        d.document.place(sound, track, start)
    })
    .unwrap_or(0)
}

/// Cut a clip before a frame, or with 0 every clip that is there. Returns the number of the new part, or 0.
#[unsafe(no_mangle)]
pub extern "C" fn cut(id: u32, at: usize) -> u32 {
    desk(|d| d.document.cut((id > 0).then_some(id), at)).unwrap_or(0)
}

/// Take a clip away.
#[unsafe(no_mangle)]
pub extern "C" fn delete(id: u32) -> bool {
    desk(|d| d.document.delete(id))
}

/// Place a clip again, right behind itself. Returns its number, or 0.
#[unsafe(no_mangle)]
pub extern "C" fn repeat(id: u32) -> u32 {
    desk(|d| d.document.repeat(id)).unwrap_or(0)
}

/// A clip at another level, in decibels.
#[unsafe(no_mangle)]
pub extern "C" fn set_level(id: u32, level_db: f32) -> bool {
    desk(|d| d.document.set_level(id, level_db))
}

/// Take hold of a clip: 0 all of it, 1 its beginning, 2 its end, 3 its fade in, 4 its fade out.
#[unsafe(no_mangle)]
pub extern "C" fn grab(id: u32, hold: u32) -> bool {
    let hold = match hold {
        0 => Hold::Clip,
        1 => Hold::Beginning,
        2 => Hold::End,
        3 => Hold::FadeIn,
        4 => Hold::FadeOut,
        _ => return false,
    };
    desk(|d| d.document.grab(id, hold))
}

/// Drag it this far from where it was.
#[unsafe(no_mangle)]
pub extern "C" fn drag(frames: f64, tracks: i32) {
    desk(|d| d.document.drag(frames as isize, tracks as isize));
}

/// Let go of it. False if nothing is different.
#[unsafe(no_mangle)]
pub extern "C" fn release() -> bool {
    desk(|d| d.document.release())
}

/// Let go of it and put it back.
#[unsafe(no_mangle)]
pub extern "C" fn cancel() {
    desk(|d| d.document.cancel());
}

/// Take the last step back.
#[unsafe(no_mangle)]
pub extern "C" fn undo() -> bool {
    desk(|d| d.document.undo())
}

/// Do a step again that was taken back.
#[unsafe(no_mangle)]
pub extern "C" fn redo() -> bool {
    desk(|d| d.document.redo())
}

/// Put the name of the step that Undo would take back into [`text`], or of the one that Redo would do again. False if there
/// is none.
#[unsafe(no_mangle)]
pub extern "C" fn step_name(redo: bool) -> bool {
    desk(|d| {
        let name = if redo {
            d.document.redo_name()
        } else {
            d.document.undo_name()
        };
        d.text = name.unwrap_or_default().into();
        name.is_some()
    })
}

/// Begin to save, with 24 bits, or 32 for floats. The first bytes are ready then, see [`saved`].
#[unsafe(no_mangle)]
pub extern "C" fn save(bits: u32) -> bool {
    let format = if bits == 32 {
        SampleFormat::F32
    } else {
        SampleFormat::I24
    };
    desk(|d| {
        let song = Arc::clone(d.document.arrangement());
        d.saving = Saving::new(song, demo::RATE, format).ok();
        d.saving.is_some()
    })
}

/// How much the file is turned down, because the song is louder than a file can be. 1 is not at all.
#[unsafe(no_mangle)]
pub extern "C" fn saved_gain() -> f32 {
    desk(|d| d.saving.as_ref().map_or(1.0, Saving::gain))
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
