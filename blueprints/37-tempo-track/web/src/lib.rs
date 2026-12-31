//! The tempo track behind plain exported functions, for an AudioWorklet and for the page itself.
//!
//! The browser's audio thread runs one instance of this module: [`render`] is its callback, and everything else is called
//! between two callbacks. The page runs a second instance, the desk. It checks the same tempo line, works out the
//! curve that is drawn, and reads a file that is dropped on the page.
//!
//! The tempo line crosses as one row of numbers, a plan: for each point its tick, its tempo and how the line goes on
//! (0 holds, 1 is a ramp to the next point). The page keeps the points as its own data and sends the whole plan after
//! each change. A plan is taken whole or refused whole, and [`refusal`] says why.
//!
//! JavaScript has one kind of number, so the plan is in 64-bit floating point. A tick of a plan is a 480th of a beat.
//! The engine's own tick is 56 times as fine, and a plan's tick may have a part: it is rounded to the engine's.
//!
//! A loop crosses as samples: [`loop_room`] makes room, the page writes each channel where [`loop_channel`] says, and
//! [`loop_take`] takes it. The desk reads a file's bytes into such samples first ([`file_room`], [`file_read`]).

// Exporting a function under a fixed name is the only thing here that Rust calls unsafe.
#![expect(unsafe_code, reason = "exported names; there is no unsafe block")]

use std::cell::RefCell;

use aethergate_web::WebRunner;
use blueprint_web::saving::{self, BLOCK, Saving, Sides};
use orrery_time::TempoMap;
use tempo_track::engine::{self, Control};
use tempo_track::loops::Loop;
use tempo_track::song::{BARS, BEAT, BEATS, LENGTH, MOST_POINTS, Song, TEMPOS, Tempo, Ticks};

/// The most frames [`render`] does at once: what browsers ask a worklet for.
const MAX_FRAMES: u32 = BLOCK as u32;
/// How often a second the page is told where the playhead is.
const READINGS: u32 = 30;
/// The most values [`trace`] gives, and the most columns [`loop_view`] does.
const MOST_PLACES: usize = 4096;
/// The most numbers a plan can have: three for each point.
const MOST_NUMBERS: usize = 3 * MOST_POINTS;
/// The most bytes a file can have, and the most frames a channel of a loop: 32 beats at 70 beats a minute and 96 kHz.
const MOST_BYTES: usize = 64 << 20;
const MOST_FRAMES: usize = 2_640_000;
/// The sample rate the desk makes its own loop and its curve at. Both are only looked at there.
const DESK_RATE: u32 = 48_000;
/// A beat in a plan's ticks, and how many of the engine's ticks one of them is.
const PPQ: Ticks = 480;
const FINER: Ticks = BEAT / PPQ;
const _: () = assert!(BEAT % PPQ == 0);

struct Machine {
    runner: WebRunner,
    control: Control,
    /// The number of the last reading, or -1 when it stands still.
    step: i32,
    /// The frame of the last reading or of the last change, and the frame on which the next reading is due.
    light: u64,
    next: u64,
    /// The frame on which the song began, or will in a moment, and whether the page has been told of it.
    begun: u64,
    told: bool,
    /// The tick that played at the last reading. It stays when the song stops.
    tick: Ticks,
}

impl Machine {
    /// The next `frames` frames.
    fn render(&mut self, frames: usize) {
        // Sending events fails only on a song the engine has already refused.
        let _ = self.control.pump();
        self.runner.render_quantum(frames);
    }

    /// The next block, for a file.
    fn block(&mut self, sides: &mut Sides) {
        self.render(BLOCK);
        for (channel, side) in sides.iter_mut().enumerate() {
            if let Some(from) = self.runner.planar_out_channel(channel, BLOCK) {
                side.copy_from_slice(from);
            }
        }
    }
}

thread_local! {
    static MACHINE: RefCell<Option<Machine>> = const { RefCell::new(None) };
    /// The tempo line that was applied last, and its map. A new instance has the line the blueprint comes with.
    static SONG: RefCell<Song> = RefCell::new(Song::demo());
    static MAP: RefCell<Option<TempoMap>> = const { RefCell::new(None) };
    /// The desk's loop: the one it comes with, or the file read last.
    static DRUMS: RefCell<Option<Loop>> = const { RefCell::new(None) };
    /// A file's bytes, and the channels of a loop on their way in.
    static FILE: RefCell<Vec<u8>> = const { RefCell::new(Vec::new()) };
    static LANDING: RefCell<Vec<Vec<f32>>> = const { RefCell::new(Vec::new()) };
    static PLAN: RefCell<Vec<f64>> = const { RefCell::new(Vec::new()) };
    /// What [`trace`] or [`loop_view`] wrote last.
    static NUMBERS: RefCell<Vec<f32>> = const { RefCell::new(Vec::new()) };
    /// What [`about`] or [`refusal`] wrote last.
    static TEXT: RefCell<String> = const { RefCell::new(String::new()) };
    /// Why the last call was refused. Empty after one that was taken.
    static REFUSAL: RefCell<String> = const { RefCell::new(String::new()) };
}

fn with<T>(f: impl FnOnce(&mut Machine) -> T) -> Option<T> {
    MACHINE.with_borrow_mut(|machine| machine.as_mut().map(f))
}

/// The sample rate of this instance: the engine's, or the desk's.
fn rate() -> u32 {
    with(|m| m.control.rate()).unwrap_or(DESK_RATE)
}

/// Whether a call was taken. The reason of a refusal is kept for [`refusal`].
fn taken(done: Result<(), String>) -> bool {
    REFUSAL.set(done.err().unwrap_or_default());
    REFUSAL.with_borrow(String::is_empty)
}

/// Something was changed. A page takes back what it was told for frames that are still to come, from the next block
/// on, so the song's beginning is told again if it is among them.
fn touched(m: &mut Machine) {
    m.light = m.control.now();
    m.told &= m.begun < m.light;
}

/// A call of the audio thread: it needs the engine.
fn changed(change: impl FnOnce(&mut Machine) -> Result<(), String>) -> bool {
    let done = with(|m| {
        change(m)?;
        touched(m);
        Ok(())
    });
    taken(done.unwrap_or_else(|| Err("the engine has not started".into())))
}

/// The plan's numbers as a song.
fn read(plan: &[f64]) -> Result<Song, String> {
    if !plan.len().is_multiple_of(3) {
        return Err("a plan has three numbers for each point".into());
    }
    let mut tempos = Vec::with_capacity(plan.len() / 3);
    for point in plan.as_chunks::<3>().0 {
        let tick = point[0] * FINER as f64;
        if !(0.0..LENGTH as f64).contains(&tick) {
            return Err("the points of the tempo line lie in order, inside the eight bars".into());
        }
        let ramp = match point[2] {
            0.0 => false,
            1.0 => true,
            _ => return Err("a line is 0, which holds, or 1, a ramp".into()),
        };
        tempos.push(Tempo::new(tick.round() as Ticks, point[1] as f32, ramp));
    }
    Song::new(&tempos)
}

/// A song as a plan's numbers.
fn write_plan(song: &Song, plan: &mut Vec<f64>) {
    plan.clear();
    for tempo in song.tempos() {
        let ramp = if tempo.ramp { 1.0 } else { 0.0 };
        plan.extend([tempo.at as f64 / FINER as f64, f64::from(tempo.bpm()), ramp]);
    }
}

/// The tempo on a tick of the line that was applied last.
fn tempo_at(tick: Ticks) -> f32 {
    MAP.with_borrow_mut(|map| {
        if map.is_none() {
            *map = SONG.with_borrow(|song| song.tempo_map(rate()).ok());
        }
        map.as_ref()
            .map_or(0.0, |map| map.milli_bpm_at(tick) as f32 / 1000.0)
    })
}

/// The desk's loop. It has the one it comes with until a file is read.
fn drums<T>(f: impl FnOnce(&Loop) -> T) -> T {
    DRUMS.with_borrow_mut(|drums| f(drums.get_or_insert_with(|| Loop::built_in(DESK_RATE))))
}

// ───────────── What every engine of a page has ─────────────

/// Build the engine at the browser's sample rate. False if it cannot run at that rate.
#[unsafe(no_mangle)]
pub extern "C" fn start(sample_rate: u32) -> bool {
    let (process, ready) = engine::deferred();
    // `WebRunner::new` prepares the process, and that sends the control side back.
    let runner = WebRunner::new(process, sample_rate, 2, MAX_FRAMES);
    let Ok(Ok(mut control)) = ready.try_recv() else {
        return false;
    };
    let applied = SONG.with_borrow(|song| control.apply(song));
    MACHINE.set(Some(Machine {
        runner,
        control,
        step: -1,
        light: 0,
        next: 0,
        begun: 0,
        told: true,
        tick: 0,
    }));
    MAP.set(None);
    applied.is_ok()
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
    with(|m| m.render(frames));
}

/// Look where the playhead is. True if there is a new reading: see [`light_step`], [`light_frame`], [`place`],
/// [`tempo`] and [`off`].
///
/// The first reading after Play is the song's beginning, on the frame on which it will be heard, which is a few
/// milliseconds ahead. Then there is one thirty times a second, on the last frame that was rendered, and a last
/// one when it has stopped.
#[unsafe(no_mangle)]
pub extern "C" fn next_light() -> bool {
    with(|m| {
        let (now, playing) = (m.control.now(), m.control.is_playing());
        let period = u64::from(m.control.rate() / READINGS);
        let last = now.saturating_sub(1);
        if playing && !m.told {
            (m.told, m.step, m.light, m.next, m.tick) = (true, 0, m.begun, m.begun + period, 0);
        } else if playing && now >= m.next {
            (m.step, m.light, m.next) = (m.step + 1, last, now + period);
            m.tick = m.control.tick_at(last).unwrap_or(0).clamp(0, LENGTH - 1);
        } else if !playing && m.step >= 0 {
            (m.step, m.light) = (-1, last);
        } else {
            return false;
        }
        true
    })
    .unwrap_or(false)
}

/// The number of the last reading, counted from 0 since Play, or -1 when it stands still.
#[unsafe(no_mangle)]
pub extern "C" fn light_step() -> i32 {
    with(|m| m.step).unwrap_or(-1)
}

/// The frame of the last reading, counted from the first frame rendered. After a call that changed something it is
/// the frame of the next block, until the next reading.
#[unsafe(no_mangle)]
pub extern "C" fn light_frame() -> f64 {
    with(|m| m.light as f64).unwrap_or(0.0)
}

// ───────────── On both instances ─────────────

/// Write what this engine is as JSON, for [`text`]. Returns its length in bytes.
///
/// `{"bars","beats","ppq","points","tempo":[least, most]}`. `ppq` is how many of a plan's ticks a beat has, and
/// `points` the most the tempo line can have.
#[unsafe(no_mangle)]
pub extern "C" fn about() -> usize {
    TEXT.set(format!(
        "{{\"bars\":{BARS},\"beats\":{BEATS},\"ppq\":{PPQ},\"points\":{MOST_POINTS},\"tempo\":[{},{}]}}",
        TEMPOS.0, TEMPOS.1
    ));
    TEXT.with_borrow(String::len)
}

/// Write why the last call was refused, for [`text`]. Returns its length in bytes, 0 after a call that was taken.
#[unsafe(no_mangle)]
pub extern "C" fn refusal() -> usize {
    TEXT.set(REFUSAL.with_borrow(String::clone));
    TEXT.with_borrow(String::len)
}

/// Where the text is that [`about`] or [`refusal`] wrote last, in UTF-8.
#[unsafe(no_mangle)]
pub extern "C" fn text() -> *const u8 {
    TEXT.with_borrow(|text| text.as_ptr())
}

/// Write the tempo line that the blueprint comes with as a plan. Returns how many numbers it has; [`plan`] says where
/// they are. It changes nothing: give the numbers to [`plan_room`] and [`apply`] to hear them.
#[unsafe(no_mangle)]
pub extern "C" fn example() -> usize {
    PLAN.with_borrow_mut(|plan| {
        write_plan(&Song::demo(), plan);
        plan.len()
    })
}

/// Where the plan's numbers are.
#[unsafe(no_mangle)]
pub extern "C" fn plan() -> *const f64 {
    PLAN.with_borrow(|plan| plan.as_ptr())
}

/// Make room for a plan of `count` numbers and say where to write them. Null for more than a plan can have.
#[unsafe(no_mangle)]
pub extern "C" fn plan_room(count: usize) -> *mut f64 {
    if count > MOST_NUMBERS {
        return std::ptr::null_mut();
    }
    PLAN.with_borrow_mut(|plan| {
        plan.clear();
        plan.resize(count, 0.0);
        plan.as_mut_ptr()
    })
}

/// Take the plan that was written. On the audio thread it is heard from the next block on, also while it plays: the
/// notes and the loop go on from the same place in the bars. False if it was refused: then nothing has changed, and
/// [`refusal`] says why.
#[unsafe(no_mangle)]
pub extern "C" fn apply() -> bool {
    let song = PLAN.with_borrow(|plan| read(plan));
    let applied = song.and_then(|song| {
        // The desk has no engine: there the line is only kept.
        let sent = with(|m| {
            touched(m);
            m.control.apply(&song).map(drop)
        });
        sent.unwrap_or(Ok(()))?;
        SONG.set(song);
        MAP.set(None);
        Ok(())
    });
    taken(applied)
}

/// The tempo line as it was applied last, for drawing: `count` tempos at equal distances, the first at the song's
/// beginning and the last at its end. Null for no values or more than 4096.
///
/// A ramp moves the tempo evenly over time. Over the bars, which is how it is drawn, it is therefore slightly bent:
/// the faster half of a ramp takes fewer seconds.
#[unsafe(no_mangle)]
pub extern "C" fn trace(count: usize) -> *const f32 {
    if !(1..=MOST_PLACES).contains(&count) {
        return std::ptr::null();
    }
    let steps = count.max(2) as Ticks - 1;
    let tick = |place: usize| LENGTH * place as Ticks / steps;
    let values: Vec<f32> = (0..count).map(|place| tempo_at(tick(place))).collect();
    NUMBERS.set(values);
    NUMBERS.with_borrow(|numbers| numbers.as_ptr())
}

/// Make room for a loop of one or two channels of `frames` frames each. False if a loop cannot be so.
#[unsafe(no_mangle)]
pub extern "C" fn loop_room(channels: usize, frames: usize) -> bool {
    let fits = (1..=2).contains(&channels) && (1..=MOST_FRAMES).contains(&frames);
    LANDING.set(if fits {
        vec![vec![0.0; frames]; channels]
    } else {
        Vec::new()
    });
    taken(if fits {
        Ok(())
    } else {
        Err("a loop has one or two channels, and lasts at most 27.4 seconds".into())
    })
}

/// Where to write a channel's samples after [`loop_room`]. Null if there is no such channel.
#[unsafe(no_mangle)]
pub extern "C" fn loop_channel(channel: usize) -> *mut f32 {
    LANDING.with_borrow_mut(|channels| {
        channels
            .get_mut(channel)
            .map_or(std::ptr::null_mut(), |channel| channel.as_mut_ptr())
    })
}

/// Take the samples that were written as the loop, recorded at `sample_rate`. On the audio thread it is heard from the
/// next block on, at its place in the bars. False with [`refusal`] if it cannot be a loop, or if the engine runs at
/// another sample rate.
#[unsafe(no_mangle)]
pub extern "C" fn loop_take(sample_rate: u32) -> bool {
    let channels = LANDING.take();
    taken(Loop::new(sample_rate, channels).and_then(keep))
}

/// Go back to the loop that the blueprint comes with. False with [`refusal`] if it cannot.
#[unsafe(no_mangle)]
pub extern "C" fn loop_own() -> bool {
    taken(keep(Loop::built_in(rate())))
}

/// Give a loop to the engine, or on the desk keep it to look at.
fn keep(drums: Loop) -> Result<(), String> {
    let mut drums = Some(drums);
    let sent = with(|m| {
        touched(m);
        drums
            .take()
            .map_or(Ok(()), |drums| m.control.set_loop(drums).map(drop))
    });
    if let Some(drums) = drums {
        DRUMS.set(Some(drums));
    }
    sent.unwrap_or(Ok(()))
}

// ───────────── On the desk ─────────────

/// Make room for a file of `bytes` bytes and say where to write them. Null for more than 64 MB.
#[unsafe(no_mangle)]
pub extern "C" fn file_room(bytes: usize) -> *mut u8 {
    if bytes > MOST_BYTES {
        return std::ptr::null_mut();
    }
    FILE.with_borrow_mut(|file| {
        file.clear();
        file.resize(bytes, 0);
        file.as_mut_ptr()
    })
}

/// Read the file that was written, a WAV or AIFF file, as the desk's loop. False with [`refusal`] if it is none: then
/// the desk has the loop it had.
#[unsafe(no_mangle)]
pub extern "C" fn file_read() -> bool {
    let file = FILE.take();
    taken(Loop::read(&file).map(|drums| DRUMS.set(Some(drums))))
}

/// The desk's loop: its sample rate.
#[unsafe(no_mangle)]
pub extern "C" fn loop_rate() -> u32 {
    drums(Loop::rate)
}

/// The desk's loop: how many frames it has.
#[unsafe(no_mangle)]
pub extern "C" fn loop_frames() -> usize {
    drums(Loop::len)
}

/// The desk's loop: how many channels it has, 1 or 2.
#[unsafe(no_mangle)]
pub extern "C" fn loop_channels() -> usize {
    drums(|drums| drums.samples().len())
}

/// The desk's loop: how many beats it is taken to be.
#[unsafe(no_mangle)]
pub extern "C" fn loop_beats() -> u32 {
    drums(Loop::beats)
}

/// The desk's loop: its own tempo, in beats a minute.
#[unsafe(no_mangle)]
pub extern "C" fn loop_tempo() -> f64 {
    drums(Loop::bpm)
}

/// The desk's loop: where a channel's samples are. Null if there is no such channel.
#[unsafe(no_mangle)]
pub extern "C" fn loop_samples(channel: usize) -> *const f32 {
    drums(|drums| {
        drums
            .samples()
            .get(channel)
            .map_or(std::ptr::null(), |channel| channel.as_ptr())
    })
}

/// The desk's loop as a picture: for each of `columns` equal parts of the frames `from..to` the lowest and the highest
/// sample, one after the other. Null for no columns or more than 4096.
#[unsafe(no_mangle)]
pub extern "C" fn loop_view(from: usize, to: usize, columns: usize) -> *const f32 {
    if !(1..=MOST_PLACES).contains(&columns) {
        return std::ptr::null();
    }
    let mut view = vec![[0.0f32; 2]; columns];
    drums(|drums| drums.view(from, to, &mut view));
    NUMBERS.set(view.into_iter().flatten().collect());
    NUMBERS.with_borrow(|numbers| numbers.as_ptr())
}

/// Begin a WAV file of the eight bars, with 24 bits, or 32 for floats: the desk's tempo line and its loop, with the two
/// levels as gains. It is the second round, so it goes round as the song does. False with [`refusal`] if it cannot: a
/// loop from a file is played at its own sample rate only.
///
/// It makes an engine of its own, and the file has it: the desk has none afterwards.
#[unsafe(no_mangle)]
pub extern "C" fn save(sample_rate: u32, bits: u32, notes: f32, loudness: f32) -> bool {
    let drums = drums(Loop::clone);
    let starts = start(sample_rate);
    let engine = MACHINE.take().filter(|_| starts);
    MAP.set(None);
    let begun = engine
        .ok_or_else(|| format!("the engine does not run at {sample_rate} Hz"))
        .and_then(|mut m| {
            // The engine has the loop that it comes with, made for its own sample rate.
            if drums != Loop::built_in(drums.rate()) {
                m.control.set_loop(drums)?;
            }
            m.control.set_levels(notes, loudness)?;
            let round = m.control.song().tempo_map(sample_rate)?.frame_at(LENGTH);
            let skip = m.control.play(0)? + round;
            let render = move |sides: &mut Sides| m.block(sides);
            let saving = Saving::new(sample_rate, skip, round, bits, render);
            if saving::begin(saving) {
                Ok(())
            } else {
                Err("there is no file of nothing".into())
            }
        });
    taken(begun)
}

/// Make the next bytes of the file. False when it is complete.
#[unsafe(no_mangle)]
pub extern "C" fn save_piece() -> bool {
    saving::piece()
}

/// Where the bytes are that are ready.
#[unsafe(no_mangle)]
pub extern "C" fn saved() -> *const u8 {
    saving::at()
}

/// How many there are.
#[unsafe(no_mangle)]
pub extern "C" fn saved_bytes() -> usize {
    saving::count()
}

// ───────────── On the audio thread ─────────────

/// Play from the song's beginning, also while it plays. False with [`refusal`] if it cannot.
#[unsafe(no_mangle)]
pub extern "C" fn play() -> bool {
    changed(|m| {
        (m.begun, m.told) = (m.control.play(0)?, false);
        (m.step, m.tick) = (-1, 0);
        Ok(())
    })
}

/// Stop. The note that sounds dies away, and the loop fades. False with [`refusal`] if it cannot.
#[unsafe(no_mangle)]
pub extern "C" fn stop() -> bool {
    changed(|m| m.control.stop().map(drop))
}

/// How loud the notes are and how loud the loop is, as gains from 0 to 2. False with [`refusal`] if it cannot.
#[unsafe(no_mangle)]
pub extern "C" fn levels(notes: f32, drums: f32) -> bool {
    changed(|m| m.control.set_levels(notes, drums).map(drop))
}

/// Where in the song the last reading was, from 0 at its beginning to 1 at its end. It stays when the song stops.
#[unsafe(no_mangle)]
pub extern "C" fn place() -> f64 {
    with(|m| m.tick as f64 / LENGTH as f64).unwrap_or(0.0)
}

/// The tempo at the last reading, in beats a minute. On the desk it is the tempo at the song's beginning.
#[unsafe(no_mangle)]
pub extern "C" fn tempo() -> f32 {
    tempo_at(with(|m| m.tick).unwrap_or(0))
}

/// How far the loop was from its place when the engine last looked, in milliseconds. Above nought it is ahead.
#[unsafe(no_mangle)]
pub extern "C" fn off() -> f32 {
    with(|m| m.control.stats().off_ms).unwrap_or(0.0)
}

/// Events that came late or were lost since [`start`]. It should stay 0.
#[unsafe(no_mangle)]
pub extern "C" fn trouble() -> f64 {
    with(|m| m.control.stats().trouble as f64).unwrap_or(0.0)
}

// ───────────── For callers in Rust ─────────────
//
// A test in Rust cannot read or write through the pointers above without unsafe code, so these do it.

/// What a page does with [`plan_room`] and [`apply`]: give a plan to this instance.
pub fn give(numbers: &[f64]) -> bool {
    if plan_room(numbers.len()).is_null() {
        return taken(Err("a plan has no room for so many numbers".into()));
    }
    PLAN.with_borrow_mut(|plan| plan.copy_from_slice(numbers));
    apply()
}

/// What a page reads after [`example`]: the plan of the tempo line that the blueprint comes with.
pub fn example_numbers() -> Vec<f64> {
    example();
    PLAN.with_borrow(Vec::clone)
}

/// What a page reads after [`refusal`]: why the last call was refused, or nothing.
pub fn said() -> String {
    refusal();
    TEXT.with_borrow(String::clone)
}

/// What a page reads after [`trace`] or [`loop_view`].
pub fn numbers() -> Vec<f32> {
    NUMBERS.with_borrow(Vec::clone)
}

/// What a page does with [`loop_room`], [`loop_channel`] and [`loop_take`]: give a loop to this instance.
pub fn give_loop(sample_rate: u32, channels: &[&[f32]]) -> bool {
    let frames = channels.first().map_or(0, |channel| channel.len());
    if channels.iter().any(|channel| channel.len() != frames) || !loop_room(channels.len(), frames)
    {
        return false;
    }
    LANDING.with_borrow_mut(|room| {
        for (room, channel) in room.iter_mut().zip(channels) {
            room.copy_from_slice(channel);
        }
    });
    loop_take(sample_rate)
}

/// What a page does with [`file_room`] and [`file_read`]: give a file's bytes to the desk.
pub fn give_file(bytes: &[u8]) -> bool {
    if file_room(bytes.len()).is_null() {
        return taken(Err("the file is larger than 64 MB".into()));
    }
    FILE.with_borrow_mut(|file| file.copy_from_slice(bytes));
    file_read()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn it_says_what_it_is() {
        let length = about();
        let text = TEXT.with_borrow(String::clone);
        assert_eq!(length, text.len());
        assert_eq!(
            text,
            "{\"bars\":8,\"beats\":4,\"ppq\":480,\"points\":16,\"tempo\":[70,140]}"
        );
    }

    #[test]
    fn the_example_is_a_plan_that_is_taken() {
        let (count, numbers) = (example(), example_numbers());
        assert_eq!((count, numbers.len()), (15, 15));
        // 92 at the beginning, and from the third bar a ramp to 126 at the fifth.
        assert_eq!(
            numbers[..9],
            [0.0, 92.0, 0.0, 3840.0, 92.0, 1.0, 7680.0, 126.0, 0.0]
        );
        assert!(give(&numbers) && said().is_empty());
        SONG.with_borrow(|song| assert_eq!(*song, Song::demo()));
    }

    #[test]
    fn a_plan_is_taken_whole_or_refused_whole() {
        let beat = PPQ as f64;
        assert!(give(&[0.0, 97.3, 1.0, 4.0 * beat, 120.0, 0.0]));
        SONG.with_borrow(|song| {
            let tempos = song.tempos();
            assert_eq!(
                (tempos[0].milli_bpm, tempos[0].ramp, tempos[1].at),
                (97_300, true, 4 * BEAT)
            );
        });
        let before = SONG.with_borrow(Song::clone);
        let refused: [(&[f64], &str); 11] = [
            (&[], "the tempo line has from 1 to 16 points"),
            (&[0.0, 100.0], "a plan has three numbers for each point"),
            (
                &[beat, 100.0, 0.0],
                "the first point of the tempo line lies at the beginning",
            ),
            (
                &[0.0, 100.0, 0.0, 0.0, 110.0, 0.0],
                "the points of the tempo line lie in order, inside the eight bars",
            ),
            (
                &[0.0, 100.0, 0.0, 32.0 * beat, 110.0, 0.0],
                "the points of the tempo line lie in order, inside the eight bars",
            ),
            (
                &[0.0, 100.0, 0.0, f64::NAN, 110.0, 0.0],
                "the points of the tempo line lie in order, inside the eight bars",
            ),
            (
                &[f64::NAN, 100.0, 0.0],
                "the points of the tempo line lie in order, inside the eight bars",
            ),
            (&[0.0, 100.0, 2.0], "a line is 0, which holds, or 1, a ramp"),
            (
                &[0.0, 69.0, 0.0],
                "a tempo is from 70 to 140 beats a minute",
            ),
            (
                &[0.0, 141.0, 0.0],
                "a tempo is from 70 to 140 beats a minute",
            ),
            (
                &[0.0, f64::NAN, 0.0],
                "a tempo is from 70 to 140 beats a minute",
            ),
        ];
        for (numbers, why) in refused {
            assert!(!give(numbers), "{numbers:?}");
            assert_eq!(said(), why);
            SONG.with_borrow(|song| assert_eq!(*song, before, "{numbers:?}"));
        }
        assert!(plan_room(MOST_NUMBERS + 1).is_null() && !plan_room(MOST_NUMBERS).is_null());
        // After a plan that is taken there is no refusal, and a tick may have a part.
        assert!(give(&[0.0, 100.0, 0.0, 0.5, 110.0, 0.0]) && said().is_empty());
        SONG.with_borrow(|song| assert_eq!(song.tempos()[1].at, FINER / 2));
    }

    #[test]
    fn the_line_is_traced_from_the_beginning_to_the_end() {
        let end = (LENGTH / FINER) as f64;
        assert!(give(&[0.0, 80.0, 0.0, 0.5 * end, 120.0, 0.0]));
        assert!(!trace(5).is_null());
        assert_eq!(numbers(), [80.0, 80.0, 120.0, 120.0, 120.0]);
        // A ramp: even over time, so in the middle of the bars it is a little past the middle of the tempos.
        assert!(give(&[0.0, 80.0, 1.0, 0.5 * end, 120.0, 0.0]));
        assert!(!trace(5).is_null());
        let line = numbers();
        assert!(
            line[0] == 80.0 && (101.0..103.0).contains(&line[1]) && line[2..] == [120.0; 3],
            "{line:?}"
        );
        assert!(trace(0).is_null() && trace(4097).is_null() && !trace(4096).is_null());
        assert_eq!(tempo(), 80.0);
    }

    #[test]
    fn the_desk_has_a_loop_and_reads_a_file() {
        assert_eq!((loop_rate(), loop_channels(), loop_beats()), (48_000, 1, 8));
        assert!(
            (loop_tempo() - 105.0).abs() < 0.01
                && !loop_samples(0).is_null()
                && loop_samples(1).is_null()
        );
        assert!(!loop_view(0, loop_frames(), 100).is_null());
        let view = numbers();
        assert_eq!(view.len(), 200);
        assert!(view.chunks(2).all(|pair| pair[0] <= 0.0 && pair[1] >= 0.0) && view[1] > 0.2);
        assert!(loop_view(0, 1, 0).is_null() && loop_view(0, 1, 4097).is_null());

        assert!(!give_file(b"not a sound at all, but text") && said() == "not a WAV or AIFF file");
        assert_eq!(loop_beats(), 8);
        // Two seconds of two channels at 44.1 kHz: four beats at 120.
        let (left, right) = (vec![0.25f32; 88_200], vec![-0.5f32; 88_200]);
        assert!(give_loop(44_100, &[&left, &right]) && said().is_empty());
        assert_eq!(
            (
                loop_rate(),
                loop_frames(),
                loop_channels(),
                loop_beats(),
                loop_tempo()
            ),
            (44_100, 88_200, 2, 4, 120.0)
        );
        // What cannot be a loop is refused, and the desk has the one it had.
        assert!(!give_loop(44_100, &[&left[..100]]) && said().contains("0.00 seconds"));
        assert!(!give_file(b"not a sound at all, but text") && said() == "not a WAV or AIFF file");
        assert!(file_room(MOST_BYTES + 1).is_null() && loop_frames() == 88_200);
        assert!(
            !loop_room(3, 100)
                && !loop_room(1, 0)
                && !loop_room(1, MOST_FRAMES + 1)
                && loop_channel(0).is_null()
        );
        assert!(!loop_take(44_100));
        assert_eq!(loop_frames(), 88_200);
        assert!(loop_own() && loop_beats() == 8);
    }

    #[test]
    fn the_calls_of_the_audio_thread_are_refused_before_it_starts() {
        assert!(!play() && said() == "the engine has not started");
        assert!(!stop() && !levels(1.0, 1.0));
        assert_eq!(
            (light_step(), place(), off(), trouble()),
            (-1, 0.0, 0.0, 0.0)
        );
        assert!(!next_light() && output(0).is_null());
    }

    /// The left side of the next frames that the worklet would play.
    fn heard(frames: usize) -> Vec<f32> {
        let mut all = Vec::new();
        while all.len() < frames {
            render(BLOCK);
            let block = with(|m| m.runner.planar_out_channel(0, BLOCK).map(<[f32]>::to_vec));
            all.extend(block.flatten().unwrap_or_default());
        }
        all
    }

    /// The left side of the last frames of a file of floats.
    fn filed(frames: usize) -> Vec<f32> {
        let file = saving::whole();
        let sound = file[file.len() - 8 * frames..].as_chunks::<8>().0;
        let left = sound.iter().map(|f| [f[0], f[1], f[2], f[3]]);
        left.map(f32::from_le_bytes).collect()
    }

    #[test]
    fn the_file_is_the_second_round_as_it_is_heard() {
        let line = [0.0, 139.0, 1.0, 3_840.0, 120.0, 0.0];
        // The loop that it comes with, and one from a file at another sample rate.
        let clicks: Vec<f32> = (0..44_100)
            .map(|n| if n % 11_025 < 100 { 0.5 } else { 0.0 })
            .collect();
        for rate in [48_000, 44_100] {
            assert!(give(&line) && start(rate));
            if rate == 44_100 {
                assert!(give_loop(rate, &[&clicks]));
            }
            assert!(levels(0.4, 1.2) && play(), "{}", said());
            let begun = with(|m| m.begun).unwrap() as usize;
            let map = SONG.with_borrow(|song| song.tempo_map(rate)).unwrap();
            let round = map.frame_at(LENGTH) as usize;
            let heard = heard(begun + 2 * round);
            MACHINE.set(None);
            // On the desk the loop is kept, and [`save`] gives it to its engine.
            if rate == 44_100 {
                assert!(give_loop(rate, &[&clicks]));
            }
            assert!(save(rate, 32, 0.4, 1.2), "{}", said());
            let filed = filed(round);
            assert!(filed.iter().any(|x| x.abs() > 0.05));
            assert!(filed == heard[begun + round..begun + 2 * round], "{rate}");
        }
        // The desk's loop is at 44 100 Hz now.
        assert!(!save(48_000, 24, 1.0, 1.0));
        assert_eq!(said(), "the loop is at 44100 Hz and the device at 48000 Hz");
    }
}
