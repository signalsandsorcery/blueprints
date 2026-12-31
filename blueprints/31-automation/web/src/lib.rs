//! The curves and their engine behind plain exported functions, for an AudioWorklet and for the page itself.
//!
//! The browser's audio thread runs one instance of this module: [`render`] is its callback, and everything else is called
//! between two callbacks. The page runs a second instance, which checks the same curves and works out the lines that
//! are drawn.
//!
//! The curves cross as one row of numbers, a plan: the tempo, then for each parameter the number of its points, and for
//! each point its tick, its value and the line that leads on to the next point (0 a step, 1 straight, 2 bent). The
//! page keeps the points as its own data and sends the whole plan after each change. A plan is taken whole or
//! refused whole, and [`refusal`] says why.
//!
//! JavaScript has one kind of number, so the plan is in 64-bit floating point. A tick of a plan is a 480th of a beat.
//! The engine's own tick is 56 times as fine, and a plan's tick may have a part: it is rounded to the engine's.

// Exporting a function under a fixed name is the only thing here that Rust calls unsafe.
#![expect(unsafe_code, reason = "exported names; there is no unsafe block")]

use std::cell::RefCell;
use std::fmt::Write;

use aethergate_web::WebRunner;
use automation::curves::{
    BARS, BEAT, BEATS, Curve, LENGTH, MOST_POINTS, PARAMETERS, Song, TABLE, TEMPOS, Ticks,
};
use automation::engine::{self, Control};
use blueprint_web::saving::{self, BLOCK, Saving, Sides};

/// The most frames [`render`] does at once: what browsers ask a worklet for.
const MAX_FRAMES: u32 = BLOCK as u32;
/// How often a second the page is told where the playhead is.
const READINGS: u32 = 30;
/// The most values [`trace`] gives.
const MOST_PLACES: usize = 4096;
/// The most numbers a plan can have: the tempo, and each curve full.
const MOST_NUMBERS: usize = 1 + PARAMETERS * (1 + 3 * MOST_POINTS);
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
    /// The frame on which the loop began, or will in a moment, and whether the page has been told of it.
    begun: u64,
    told: bool,
    /// The tick that played at the last reading. It stays when the loop stops.
    tick: Ticks,
    /// The value at which a hand holds each parameter.
    hands: [Option<f32>; PARAMETERS],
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
    /// The curves that were applied last. A new instance has the ones the blueprint comes with.
    static SONG: RefCell<Song> = RefCell::new(Song::demo());
    static PLAN: RefCell<Vec<f64>> = const { RefCell::new(Vec::new()) };
    static TRACE: RefCell<Vec<f32>> = const { RefCell::new(Vec::new()) };
    /// What [`about`] or [`refusal`] wrote last.
    static TEXT: RefCell<String> = const { RefCell::new(String::new()) };
    /// Why the last call was refused. Empty after one that was taken.
    static REFUSAL: RefCell<String> = const { RefCell::new(String::new()) };
}

fn with<T>(f: impl FnOnce(&mut Machine) -> T) -> Option<T> {
    MACHINE.with_borrow_mut(|machine| machine.as_mut().map(f))
}

/// Whether a call was taken. The reason of a refusal is kept for [`refusal`].
fn taken(done: Result<(), String>) -> bool {
    REFUSAL.set(done.err().unwrap_or_default());
    REFUSAL.with_borrow(String::is_empty)
}

/// A call of the audio thread: it needs the engine.
fn changed(change: impl FnOnce(&mut Machine) -> Result<(), String>) -> bool {
    let done = with(|m| {
        change(m)?;
        m.light = m.control.now();
        // A page takes back what it was told for frames that are still to come, so the beginning is told again.
        m.told &= m.begun < m.light;
        Ok(())
    });
    taken(done.unwrap_or_else(|| Err("the engine has not started".into())))
}

/// The plan's numbers as a song.
fn read(plan: &[f64]) -> Result<Song, String> {
    let mut numbers = plan.iter().copied();
    let mut next = || numbers.next().ok_or("the plan ends too soon");
    let mut song = Song::flat();
    song.set_tempo(next()? as f32)?;
    for (parameter, row) in TABLE.iter().enumerate() {
        let count = next()?;
        if !(0.0..=MOST_POINTS as f64).contains(&count) || count.fract() != 0.0 {
            return Err(format!(
                "the {} can have from 0 to {MOST_POINTS} points",
                row.id
            ));
        }
        let mut before = -1;
        for _ in 0..count as usize {
            let (tick, value, line) = (next()?, next()?, next()?);
            let tick = tick * FINER as f64;
            if !tick.is_finite() || tick.round() as Ticks <= before {
                return Err(format!("the points of the {} are not in order", row.id));
            }
            before = tick.round() as Ticks;
            let line = match line {
                0.0 => Curve::Hold,
                1.0 => Curve::Linear,
                2.0 => Curve::Exponential,
                _ => return Err("a line is 0, a step, 1, straight, or 2, bent".into()),
            };
            song.set_point(parameter, before, value as f32, line)?;
        }
    }
    match next() {
        Ok(_) => Err("the plan has more numbers than its points need".into()),
        Err(_) => Ok(song),
    }
}

/// A song as a plan's numbers.
fn write_plan(song: &Song, plan: &mut Vec<f64>) {
    plan.clear();
    plan.push(f64::from(song.tempos()[0].milli_bpm) / 1000.0);
    for parameter in 0..PARAMETERS {
        let points = song.points(parameter);
        plan.push(points.len() as f64);
        for point in points {
            let line = match point.curve {
                Curve::Hold => 0.0,
                Curve::Linear => 1.0,
                Curve::Exponential => 2.0,
            };
            plan.extend([point.at as f64 / FINER as f64, f64::from(point.value), line]);
        }
    }
}

// ───────────── What every engine of a page has ─────────────

/// Build the engine at the browser's sample rate. False if it cannot run at that rate.
#[unsafe(no_mangle)]
pub extern "C" fn start(sample_rate: u32) -> bool {
    let (process, ready) = engine::deferred(false);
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
        hands: [None; PARAMETERS],
    }));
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
/// [`value`] and [`held`].
///
/// The first reading after Play is the loop's beginning, on the frame on which it will be heard, which is a few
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
/// `{"bars","beats","ppq","points","tempo":[least, most],"params":[{"id","name","unit","min","max","start",
/// "factors","shapes"}]}`. `ppq` is how many of a plan's ticks a beat has, and `points` the most a curve can have.
/// `start` is the value of a parameter with no curve. `factors` says that equal distances on the lane are equal
/// factors, as for a frequency. `shapes` are the lines a point of this parameter can lead on with, by name: the
/// plan's 0 is "hold", 1 "line", 2 "bent".
#[unsafe(no_mangle)]
pub extern "C" fn about() -> usize {
    let mut text = format!(
        "{{\"bars\":{BARS},\"beats\":{BEATS},\"ppq\":{PPQ},\"points\":{MOST_POINTS},\"tempo\":[{},{}],\"params\":[",
        TEMPOS.0, TEMPOS.1
    );
    for (parameter, row) in TABLE.iter().enumerate() {
        let comma = if parameter == 0 { "" } else { "," };
        let bent = if row.bends { ",\"bent\"" } else { "" };
        // Writing into a String cannot fail.
        let _ = write!(
            text,
            "{comma}{{\"id\":\"{}\",\"name\":\"{}\",\"unit\":\"{}\",\"min\":{},\"max\":{},\"start\":{},\"factors\":{},\"shapes\":[\"hold\",\"line\"{bent}]}}",
            row.id, row.name, row.unit, row.low, row.high, row.rest, row.bends
        );
    }
    text.push_str("]}");
    TEXT.set(text);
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

/// Write the curves that the blueprint comes with as a plan. Returns how many numbers it has; [`plan`] says where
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

/// Take the plan that was written. On the audio thread it is heard from the next block on, also while it plays.
/// False if it was refused: then nothing has changed, and [`refusal`] says why.
///
/// The ticks of a curve's points rise, from 0 to the loop's length at most, and each value lies in its parameter's
/// range.
#[unsafe(no_mangle)]
pub extern "C" fn apply() -> bool {
    let song = PLAN.with_borrow(|plan| read(plan));
    let applied = song.and_then(|song| {
        // The page's own instance has no engine: there the curves are only kept.
        let sent = with(|m| {
            m.light = m.control.now();
            m.told &= m.begun < m.light;
            m.control.apply(&song).map(drop)
        });
        sent.unwrap_or(Ok(()))?;
        SONG.set(song);
        Ok(())
    });
    taken(applied)
}

/// The curve of a parameter as it was applied last, for drawing: `count` values at equal distances, the first at the
/// loop's beginning and the last at its end. Null if there is no such parameter, or for no values or more than 4096.
///
/// The last value is the one just before the end: the loop begins again there.
#[unsafe(no_mangle)]
pub extern "C" fn trace(parameter: usize, count: usize) -> *const f32 {
    if parameter >= PARAMETERS || !(1..=MOST_PLACES).contains(&count) {
        return std::ptr::null();
    }
    SONG.with_borrow(|song| {
        TRACE.with_borrow_mut(|trace| {
            trace.clear();
            let steps = count.max(2) as Ticks - 1;
            let tick = |place: usize| (LENGTH * place as Ticks / steps).min(LENGTH - 1);
            trace.extend((0..count).map(|place| song.value_at(parameter, tick(place))));
            trace.as_ptr()
        })
    })
}

// ───────────── On the audio thread ─────────────

/// Play from the loop's beginning, also while it plays. False with [`refusal`] if it cannot.
#[unsafe(no_mangle)]
pub extern "C" fn play() -> bool {
    changed(|m| {
        (m.begun, m.told) = (m.control.play(0)?, false);
        (m.step, m.tick) = (-1, 0);
        Ok(())
    })
}

/// Stop. Every parameter stays where it is. False with [`refusal`] if it cannot.
#[unsafe(no_mangle)]
pub extern "C" fn stop() -> bool {
    changed(|m| m.control.stop().map(drop))
}

/// A hand takes a parameter and holds it at a value, which is brought into the parameter's range. Call it again
/// while the hand moves. False with [`refusal`] if it cannot.
#[unsafe(no_mangle)]
pub extern "C" fn hold(parameter: usize, value: f32) -> bool {
    changed(|m| {
        m.control.touch(parameter, value)?;
        m.hands[parameter] = Some(value.clamp(TABLE[parameter].low, TABLE[parameter].high));
        Ok(())
    })
}

/// The hand lets go, and the curve is heard again. False with [`refusal`] if it cannot.
#[unsafe(no_mangle)]
pub extern "C" fn let_go(parameter: usize) -> bool {
    changed(|m| {
        m.control.release(parameter)?;
        m.hands[parameter] = None;
        Ok(())
    })
}

/// Where in the loop the last reading was, from 0 at its beginning to 1 at its end. It stays when the loop stops.
#[unsafe(no_mangle)]
pub extern "C" fn place() -> f64 {
    with(|m| m.tick as f64 / LENGTH as f64).unwrap_or(0.0)
}

/// What a parameter is at the last reading: the value a hand holds it at, else the curve's at [`place`], else, with
/// no curve, its `start`. NaN if there is no such parameter.
///
/// The five milliseconds over which the engine spreads a jump are not in it. On the page's own instance it is the
/// curve's value at the loop's beginning.
#[unsafe(no_mangle)]
pub extern "C" fn value(parameter: usize) -> f32 {
    if parameter >= PARAMETERS {
        return f32::NAN;
    }
    let (tick, hand) = with(|m| (m.tick, m.hands[parameter])).unwrap_or((0, None));
    hand.unwrap_or_else(|| SONG.with_borrow(|song| song.value_at(parameter, tick)))
}

/// Whether a hand holds a parameter: 1 or 0.
#[unsafe(no_mangle)]
pub extern "C" fn held(parameter: usize) -> u32 {
    let hand = with(|m| m.hands.get(parameter).copied().flatten());
    u32::from(hand.flatten().is_some())
}

/// Events that came late or were lost since [`start`]. It should stay 0.
#[unsafe(no_mangle)]
pub extern "C" fn trouble() -> f64 {
    with(|m| m.control.stats().trouble as f64).unwrap_or(0.0)
}

// ───────────── A file, on the page's own instance ─────────────

/// Begin a WAV file of the loop, with 24 bits, or 32 for floats: the curves that were applied last, with no hand on them.
/// It is the second round, so the echo of the loop's end is in its beginning, and it goes round as the loop does. False
/// with [`refusal`] if it cannot.
///
/// It makes an engine of its own, and the file has it: this instance has none afterwards.
#[unsafe(no_mangle)]
pub extern "C" fn save(sample_rate: u32, bits: u32) -> bool {
    let starts = start(sample_rate);
    let engine = MACHINE.take().filter(|_| starts);
    let begun = engine
        .ok_or_else(|| format!("the engine does not run at {sample_rate} Hz"))
        .and_then(|mut m| {
            let round = SONG.with_borrow(|song| song.tempo_map(sample_rate))?;
            let round = round.frame_at(LENGTH);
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

// ───────────── For callers in Rust ─────────────
//
// A test in Rust cannot read or write through the pointers above without unsafe code, so these three do it.

/// What a page does with [`plan_room`] and [`apply`]: give a plan to this instance.
pub fn give(numbers: &[f64]) -> bool {
    if plan_room(numbers.len()).is_null() {
        return taken(Err("a plan has no room for so many numbers".into()));
    }
    PLAN.with_borrow_mut(|plan| plan.copy_from_slice(numbers));
    apply()
}

/// What a page reads after [`example`]: the plan of the curves that the blueprint comes with.
pub fn example_numbers() -> Vec<f64> {
    example();
    PLAN.with_borrow(Vec::clone)
}

/// What a page reads after [`refusal`]: why the last call was refused, or nothing.
pub fn said() -> String {
    refusal();
    TEXT.with_borrow(String::clone)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// All four curves that it comes with, at 512 places each, as one number.
    const CURVES: u32 = 0x028d_4b35;

    fn traced(parameter: usize, count: usize) -> Vec<f32> {
        assert!(!trace(parameter, count).is_null());
        TRACE.with_borrow(Vec::clone)
    }

    #[test]
    fn it_says_what_it_is() {
        let length = about();
        let text = TEXT.with_borrow(String::clone);
        assert_eq!(length, text.len());
        assert!(text.starts_with(
            "{\"bars\":4,\"beats\":4,\"ppq\":480,\"points\":128,\"tempo\":[40,240],\"params\":[{\"id\":\"level\","
        ));
        assert!(text.contains(
            "{\"id\":\"cutoff\",\"name\":\"Cutoff\",\"unit\":\"Hz\",\"min\":40,\"max\":16000,\"start\":16000,\"factors\":true,\"shapes\":[\"hold\",\"line\",\"bent\"]}"
        ));
        assert!(text.ends_with("\"start\":0,\"factors\":false,\"shapes\":[\"hold\",\"line\"]}]}"));
        let count = |what: &str| text.matches(what).count();
        assert_eq!((count("\"id\""), count("{")), (4, count("}")));
    }

    #[test]
    fn the_example_is_a_plan_that_is_taken() {
        let (count, numbers) = (example(), example_numbers());
        assert_eq!(
            (count, numbers.len(), numbers[0], numbers[1]),
            (32, 32, 120.0, 2.0)
        );
        // The level: -18 dB at the beginning with a straight line, 0 dB from the second bar on.
        assert_eq!(numbers[2..8], [0.0, -18.0, 1.0, 1920.0, 0.0, 0.0]);
        assert!(give(&numbers) && said().is_empty());
        SONG.with_borrow(|song| assert_eq!(*song, Song::demo()));
    }

    #[test]
    fn a_plan_is_taken_whole_or_refused_whole() {
        assert!(give(&[120.0, 0.0, 0.0, 0.0, 0.0]));
        let beat = PPQ as f64;
        // A bent line from 100 Hz to 400 Hz: half the way is 200 Hz.
        assert!(give(&[
            97.3,
            0.0,
            2.0,
            0.0,
            100.0,
            2.0,
            4.0 * beat,
            400.0,
            0.0,
            0.0,
            0.0
        ]));
        assert_eq!(traced(1, 1), [100.0]);
        SONG.with_borrow(|song| {
            assert_eq!(
                (song.tempos()[0].milli_bpm, song.value_at(1, 2 * BEAT)),
                (97_300, 200.0)
            );
        });
        let before = SONG.with_borrow(Song::clone);
        let refused: [(&[f64], &str); 11] = [
            (
                &[120.0, 1.0, 0.0, -6.0, 2.0, 0.0, 0.0, 0.0],
                "the level has straight lines and steps",
            ),
            (
                &[
                    120.0, 0.0, 2.0, beat, 100.0, 1.0, beat, 200.0, 1.0, 0.0, 0.0,
                ],
                "the points of the cutoff are not in order",
            ),
            (
                &[120.0, 0.0, 1.0, f64::NAN, 100.0, 1.0, 0.0, 0.0],
                "the points of the cutoff are not in order",
            ),
            (
                &[120.0, 0.0, 1.0, 0.0, 100.0, 3.0, 0.0, 0.0],
                "a line is 0, a step, 1, straight, or 2, bent",
            ),
            (&[120.0, 0.0, 0.0, 0.0], "the plan ends too soon"),
            (
                &[120.0, 0.0, 0.0, 0.0, 0.0, 0.0],
                "the plan has more numbers than its points need",
            ),
            (
                &[120.0, 129.0, 0.0, 0.0, 0.0],
                "the level can have from 0 to 128 points",
            ),
            (
                &[120.0, 0.5, 0.0, 0.0, 0.0],
                "the level can have from 0 to 128 points",
            ),
            (
                &[120.0, 0.0, 0.0, 1.0, 0.0, 7.0, 0.0, 0.0],
                "the pan goes from -1 to 1",
            ),
            (
                &[120.0, 0.0, 1.0, 0.0, 1e6, 0.0, 0.0, 0.0],
                "the cutoff goes from 40 to 16000 Hz",
            ),
            (&[], "the plan ends too soon"),
        ];
        for (numbers, why) in refused {
            assert!(!give(numbers), "{numbers:?}");
            assert_eq!(said(), why);
            SONG.with_borrow(|song| assert_eq!(*song, before, "{numbers:?}"));
        }
        // No such tempo, and a point past the loop's end.
        for numbers in [[10.0, 0.0, 0.0, 0.0, 0.0], [f64::NAN, 0.0, 0.0, 0.0, 0.0]] {
            assert!(!give(&numbers) && !said().is_empty());
        }
        assert!(!give(&[120.0, 0.0, 0.0, 1.0, 17.0 * beat, 0.0, 0.0, 0.0]) && !said().is_empty());
        SONG.with_borrow(|song| assert_eq!(*song, before));
        assert!(plan_room(MOST_NUMBERS + 1).is_null() && !plan_room(MOST_NUMBERS).is_null());
        // After a plan that is taken there is no refusal, and a tick may have a part.
        assert!(give(&[120.0, 0.0, 0.0, 1.0, 0.5, 1.0, 0.0, 0.0]) && said().is_empty());
        SONG.with_borrow(|song| assert_eq!(song.points(2)[0].at, FINER / 2));
        assert_eq!(traced(2, 3), [1.0, 1.0, 1.0]);
    }

    #[test]
    fn a_curve_is_traced_from_the_beginning_to_the_end() {
        let end = (LENGTH / FINER) as f64;
        // The first point's value holds before it, and the last one's to the loop's end.
        assert!(give(&[
            120.0,
            0.0,
            0.0,
            2.0,
            0.25 * end,
            -1.0,
            1.0,
            0.75 * end,
            1.0,
            0.0,
            0.0
        ]));
        assert_eq!(traced(2, 5), [-1.0, -1.0, 0.0, 1.0, 1.0]);
        // A point on the end is where the line ends. Its own line leads nowhere.
        assert!(give(&[
            120.0, 0.0, 0.0, 2.0, 0.0, -1.0, 0.0, end, 1.0, 0.0, 0.0
        ]));
        assert_eq!(traced(2, 3), [-1.0, -1.0, -1.0]);
        assert!(give(&[
            120.0, 0.0, 0.0, 2.0, 0.0, -1.0, 1.0, end, 1.0, 0.0, 0.0
        ]));
        let line = traced(2, 3);
        assert!(
            line[..2] == [-1.0, 0.0] && line[2] > 0.9999 && line[2] < 1.0,
            "{line:?}"
        );
        assert!(trace(4, 8).is_null() && trace(0, 0).is_null() && trace(0, 4097).is_null());
        assert!(!trace(0, 4096).is_null());
    }

    /// The same number is in `page/test.js`, which works it out in the browser: the curves are the same numbers there.
    #[test]
    fn the_curves_it_comes_with_are_these_numbers() {
        example();
        assert!(apply());
        let mut print = 2_166_136_261u32;
        for parameter in 0..PARAMETERS {
            for byte in traced(parameter, 512)
                .iter()
                .flat_map(|value| value.to_le_bytes())
            {
                print = (print ^ u32::from(byte)).wrapping_mul(16_777_619);
            }
        }
        assert_eq!(print, CURVES, "{print:#x}");
    }

    #[test]
    fn the_calls_of_the_audio_thread_are_refused_before_it_starts() {
        assert!(!play() && said() == "the engine has not started");
        assert!(!stop() && !hold(0, 0.0) && !let_go(0));
        assert_eq!((light_step(), place(), held(0), held(9)), (-1, 0.0, 0, 0));
        assert!(value(9).is_nan() && !next_light());
        // With no engine, a parameter is what its curve says at the loop's beginning.
        example();
        assert!(apply());
        assert_eq!((value(0), value(1)), (-18.0, 220.0));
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
        assert!(start(48_000) && play());
        let begun = with(|m| m.begun).unwrap() as usize;
        let map = SONG.with_borrow(|song| song.tempo_map(48_000)).unwrap();
        let round = map.frame_at(LENGTH) as usize;
        let heard = heard(begun + 2 * round);
        assert!(save(48_000, 32), "{}", said());
        let filed = filed(round);
        assert!(filed.iter().any(|x| x.abs() > 0.05));
        assert!(filed == heard[begun + round..begun + 2 * round]);
        // Its engine went with it, and it can be made again.
        assert!(!play() && save(48_000, 24) && !save(1, 24));
        assert_eq!(said(), "the engine does not run at 1 Hz");
    }
}
