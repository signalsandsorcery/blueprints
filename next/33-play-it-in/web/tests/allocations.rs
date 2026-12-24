//! The exported calls do what they say, in the order a page and its worklet make them, and the callback asks for no
//! memory.
//!
//! `runecraft-rt`'s guarded allocator does not build for the browser, so this runs the same exported functions
//! natively and counts there. No test harness: nothing else may be running. One instance stands for both the
//! worklet's and the page's.
//!
//! The clock is made up, so the answers are known: frame `f` is at the loudspeaker `WAIT_MS` after the page's time
//! `f / 48` ms, and the browser's readings say so.

use blueprint_testkit::{AllocWatch, Outcome, Report, as_callback};
use play_it_in_web as web;

#[global_allocator]
static GUARD: runecraft_rt::alloc_guard::GuardedAlloc = runecraft_rt::alloc_guard::GuardedAlloc;

const RATE: f64 = 48_000.0;
const QUANTUM: usize = 128;
/// The page's clock at the first frame, and how much later a frame is at the loudspeaker.
const T0_MS: f64 = 2_000.0;
const WAIT_MS: f64 = 30.0;
/// At 100 quarter notes a minute.
const BEAT_FRAMES: u64 = 28_800;
const ROUND_FRAMES: u64 = 16 * BEAT_FRAMES;

fn said(good: bool, text: String) -> Outcome {
    if good { Ok(text) } else { Err(text) }
}

/// The page's time at which a frame is heard.
fn heard_ms(frame: u64) -> f64 {
    T0_MS + WAIT_MS + frame as f64 / (RATE / 1_000.0)
}

/// Ticks in a number of frames at 100 quarter notes a minute.
fn ticks(frames: u64) -> f64 {
    frames as f64 * web::ppq() / BEAT_FRAMES as f64
}

/// The worklet: the frame of its next call, the beats that were told, and the left side of what it rendered.
struct Worklet {
    now: u64,
    lights: Vec<(i32, u64)>,
    out: Vec<f32>,
    keep: bool,
}

impl Worklet {
    fn call(&mut self) {
        // Ten times a second the page says what the browser says of the loudspeaker.
        if self.now.is_multiple_of(37 * QUANTUM as u64) {
            web::clock(self.now as f64, heard_ms(self.now));
        }
        as_callback(|| web::render(QUANTUM));
        self.now += QUANTUM as u64;
        let mut told = 0;
        while told < 8 && web::next_light() {
            told += 1;
            if self.lights.len() < self.lights.capacity() {
                self.lights
                    .push((web::light_step(), web::light_frame() as u64));
            }
        }
        if self.keep && self.out.len() + QUANTUM <= self.out.capacity() {
            self.out.extend(web::heard(0, QUANTUM));
        }
    }

    fn run_to(&mut self, frame: u64) {
        while self.now < frame {
            self.call();
        }
    }

    /// Run until a moment of the page's clock.
    fn until(&mut self, ms: f64) {
        self.run_to(((ms - T0_MS) * RATE / 1_000.0).ceil().max(0.0) as u64);
    }

    /// A key goes down and up on the frames that are heard then. The page hears of each 12 ms later.
    fn stroke(&mut self, key: u32, down: u64, up: u64) -> Option<(f64, f64)> {
        self.until(heard_ms(down) + 12.0);
        if !web::key_down(key, 100, heard_ms(down)) {
            return None;
        }
        self.until(heard_ms(up) + 12.0);
        web::key_up(key, heard_ms(up)).then(|| (web::played_start(), web::played_length()))
    }

    /// The first frame of what was kept that is not silent, counted from `from`.
    fn first_sound(&self, kept_from: u64, from: u64) -> Option<u64> {
        let skip = (from - kept_from) as usize;
        let at = self.out.iter().skip(skip).position(|x| *x != 0.0)?;
        Some(from + at as u64)
    }
}

fn main() {
    let mut report = Report::new();
    let ready = web::start(RATE as u32) && web::beat(0) && web::play();
    // A reading from before the engine's first frame was heard: 1,440 frames before it, 30 ms earlier. It is true, and
    // it is no frame of the engine. Taken for frame 0, it would put every key of the first second 30 ms late.
    web::clock(-1_440.0, T0_MS);
    let mut worklet = Worklet {
        now: 0,
        lights: Vec::with_capacity(4_096),
        out: Vec::with_capacity(4 * ROUND_FRAMES as usize),
        keep: false,
    };
    worklet.run_to(2_000);
    let began = worklet.lights.first().copied();
    report.check(
        "the engine starts, and tells the round's first beat",
        said(
            ready && began.is_some_and(|(step, _)| step == 0),
            format!("ready: {ready}; the first beat told: {began:?}"),
        ),
    );
    let Some((_, start)) = began else {
        print!("{}", report.render());
        std::process::exit(1);
    };

    // ── A key lies where it was heard ──
    // In the first second, 10,000 frames after the first beat was heard.
    let early = worklet.stroke(62, start + 10_000, start + 13_000);
    let frame = ticks(1);
    report.check(
        "a key in the first second lies where it was heard: a reading that is no frame of the engine is left out",
        said(
            early.is_some_and(|(at, _)| (at - ticks(10_000)).abs() <= frame + 1.0),
            format!("{early:?}, expected {:.0}", ticks(10_000)),
        ),
    );
    // 1,000 frames after the third beat was heard, held for 6,000 frames.
    let (down, held) = (start + 2 * BEAT_FRAMES + 1_000, 6_000);
    let note = worklet.stroke(60, down, down + held);
    let expected = (2.0 * web::ppq() + ticks(1_000), ticks(held));
    report.check(
        "a key lies on the tick that was heard as it went down, by the browser's word alone",
        said(
            note.is_some_and(|(at, long)| {
                (at - expected.0).abs() <= frame + 1.0 && (long - expected.1).abs() <= frame + 1.0
            }),
            format!(
                "{note:?}, expected {:.0} and {:.0} (a frame is {frame:.2} ticks)",
                expected.0, expected.1
            ),
        ),
    );
    let (at, long) = note.unwrap_or_default();

    // ── The desk takes it, and the engine plays it when the round comes round ──
    let taken = web::played(at, long, 60, 100);
    let (count, numbers) = (web::sounding(), web::listed());
    let handed = web::hand_over();
    worklet.run_to(start + ROUND_FRAMES - 4_096);
    let kept_from = worklet.now;
    worklet.keep = true;
    worklet.run_to(start + 2 * ROUND_FRAMES - 4_096);
    let sounds = worklet.first_sound(kept_from, kept_from);
    let wanted = start + ROUND_FRAMES + 2 * BEAT_FRAMES + 1_000;
    report.check(
        "the desk keeps the note, and in the next round it sounds on the frame it was played on",
        said(
            taken
                && count == 1
                && numbers == [1.0, at, long, 60.0, 100.0]
                && handed
                && sounds.is_some_and(|frame| frame.abs_diff(wanted) <= 2),
            format!(
                "the desk says {numbers:?}; it sounds from frame {sounds:?}, played on {wanted}"
            ),
        ),
    );

    // ── Tighten, and Undo ──
    web::tighten(1_000);
    let tight = (web::sounding(), web::listed());
    let handed = web::hand_over();
    let kept_from = worklet.now;
    worklet.out.clear();
    worklet.run_to(start + 3 * ROUND_FRAMES - 4_096);
    let sounds = worklet.first_sound(kept_from, kept_from);
    let on_the_line = start + 2 * ROUND_FRAMES + 2 * BEAT_FRAMES;
    let undone = web::undo() && web::tighten_now() == 0;
    let back = (web::sounding(), web::listed());
    let again = web::redo() && web::tighten_now() == 1_000;
    report.check(
        "Tighten at 100 % puts it on the line, where it sounds in the next round, and Undo takes that back",
        said(
            tight.1[1] == 2.0 * web::ppq()
                && handed
                && sounds.is_some_and(|frame| frame.abs_diff(on_the_line) <= 2)
                && undone
                && back.1[1] == at
                && again,
            format!(
                "tightened it begins on tick {:.0} and sounds from frame {sounds:?}, the line is on {on_the_line}; \
                 after Undo on tick {:.0}",
                tight.1[1], back.1[1]
            ),
        ),
    );
    worklet.keep = false;

    // ── What cannot be ──
    let refused = [
        ("a key 128", !web::key_down(128, 100, heard_ms(worklet.now))),
        (
            "a time that is no number",
            !web::key_down(60, 100, f64::NAN),
        ),
        ("a time before the page", !web::key_down(60, 100, -1.0)),
        (
            "a key that was not down",
            !web::key_up(61, heard_ms(worklet.now)),
        ),
        (
            "how far after the beat a key lies that is not down",
            web::after_the_beat(61).is_nan(),
        ),
        (
            "a note on key 200 at the desk",
            !web::played(0.0, 100.0, 200, 100),
        ),
        (
            "a note of no length at the desk",
            !web::played(0.0, 0.0, 60, 100),
        ),
        (
            "a note that begins nowhere",
            !web::played(f64::NAN, 100.0, 60, 100),
        ),
        ("lines of fifths", !web::lines(5, 0, 500)),
        ("another tempo while there are notes", !web::tempo(120)),
        ("the tempo that it has, with notes", web::tempo(100)),
        ("an offset of two seconds", !web::offset(2_000.0)),
    ];
    let wrong: Vec<&str> = refused
        .iter()
        .filter(|(_, good)| !good)
        .map(|(name, _)| *name)
        .collect();
    report.check(
        "what cannot be is refused",
        said(
            wrong.is_empty(),
            format!(
                "{} of {} as they should be {wrong:?}",
                refused.len() - wrong.len(),
                refused.len()
            ),
        ),
    );

    // ── Tap along ──
    // The keyboard stamps every press 25 ms late, which nobody says. Eight taps on the beat find it.
    let late = 25.0;
    let round = (worklet.now - start) / ROUND_FRAMES + 1;
    let mut left = web::along_taps();
    let mut found = Vec::new();
    for beat in 0..8u64 {
        let on = start + round * ROUND_FRAMES + (4 + beat) * BEAT_FRAMES;
        worklet.until(heard_ms(on) + late + 5.0);
        web::key_down(72, 100, heard_ms(on) + late);
        let after = web::after_the_beat(72);
        found.push(after);
        left = web::along_tap(after);
        web::key_up(72, heard_ms(on) + late + 50.0);
    }
    let answer = web::along_answer();
    let set = web::offset(answer);
    let on = start + (round + 1) * ROUND_FRAMES + 3 * BEAT_FRAMES;
    worklet.until(heard_ms(on) + late + 5.0);
    web::key_down(72, 100, heard_ms(on) + late);
    let now = web::after_the_beat(72);
    web::key_up(72, heard_ms(on) + late + 50.0);
    report.check(
        "tap along: eight taps on the beat find what the keyboard hides, and with that offset a tap lies on the beat",
        said(
            left == 0 && (answer - late).abs() < 0.1 && set && now.abs() < 0.1,
            format!("the taps lay {found:.2?} ms after the beat; the answer is {answer:.2} ms; then a tap lies {now:.2} ms after it"),
        ),
    );
    // Uneven taps say nothing, and why.
    for tap in [0.0, 100.0, 0.0, 100.0, 0.0, 100.0, 0.0, 100.0] {
        left = web::along_tap(tap);
    }
    let (nothing, why) = (web::along_answer(), web::along_said());
    report.check(
        "taps that are too uneven give no offset, and a reason",
        said(
            left == 0 && nothing.is_nan() && why.contains("uneven"),
            why.clone(),
        ),
    );
    web::offset(0.0);

    // ── A MIDI file ──
    let bytes = web::save_file(100);
    let file = web::saved_file();
    report.check(
        "the notes that sound as a MIDI file",
        said(
            bytes == file.len() && file.starts_with(b"MThd") && bytes > 30,
            format!("{bytes} bytes"),
        ),
    );

    // ── No memory ──
    let watch = AllocWatch::start();
    let from = worklet.now;
    let mut written = 0;
    for stroke in 0..8u64 {
        let down = from + 30_000 + stroke * 20_000;
        written += usize::from(
            worklet
                .stroke(48 + stroke as u32, down, down + 9_000)
                .is_some(),
        );
    }
    worklet.run_to(from + 240_000);
    report.check(
        "five seconds with eight keys: the callback asks for no memory",
        watch.check_none(),
    );
    let trouble = web::trouble();
    report.check(
        "and they were written, with no trouble on the audio side",
        said(
            written == 8 && trouble == 0.0,
            format!("{written} of 8 written; trouble {trouble}"),
        ),
    );

    // ── Stop, and a change before the next call ──
    // Stop and a turn of a knob can reach the engine between the same two calls. The playhead must still go out.
    let _ = web::play();
    worklet.run_to(worklet.now + 30_000);
    let (told, lit) = (worklet.lights.len(), worklet.lights.last().copied());
    let stopped = web::stop() && web::beat(1) && web::beat(0);
    let at = worklet.now;
    worklet.run_to(at + 4_800);
    let after = worklet.lights.get(told..).unwrap_or_default();
    report.check(
        "Stop and a change between the same two calls: the playhead goes out, once",
        said(
            stopped
                && lit.is_some_and(|(beat, _)| beat >= 0)
                && matches!(after, [(-1, frame)] if (at..at + 2_400).contains(frame)),
            format!("lit before: {lit:?}; told after the Stop on frame {at}: {after:?}"),
        ),
    );

    print!("{}", report.render());
    std::process::exit(report.exit_code());
}
