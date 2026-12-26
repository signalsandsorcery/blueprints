//! The patch bay behind plain exported functions, for an AudioWorklet and for the page itself.
//!
//! Two instances of this module hold the same patch, and both are told of a change in the same words: the lines that the
//! terminal takes and that a saved patch is made of. The page's instance says what is refused. The one on the browser's
//! audio thread, where [`start`] was called, plays.
//!
//! A text goes in through [`text_room`] and comes out through [`text`].

// Exporting a function under a fixed name is the only thing here that Rust calls unsafe.
#![expect(unsafe_code, reason = "exported names; there is no unsafe block")]

use std::cell::RefCell;

use aethergate_web::WebRunner;
use patch_bay::bay::{self, Bay};
use patch_bay::module::BAR;
use patch_bay::patch::{DEMO, Kind, Patch, Refused};

/// The most frames [`render`] does at once: what browsers ask a worklet for.
const MAX_FRAMES: u32 = 128;
/// The lights in a bar.
const BEATS: u64 = 4;
/// The longest text that is taken. The largest patch has less than a tenth of it.
const LONGEST: usize = 65_536;

thread_local! {
    static MACHINE: RefCell<Option<Machine>> = const { RefCell::new(None) };
    static DESK: RefCell<Desk> = RefCell::new(Desk {
        patch: Patch::from_text(DEMO).unwrap_or_default(),
        room: Vec::new(),
        refusal: String::new(),
        text: String::new(),
    });
}

// ───────────── The patch, on both instances ─────────────

struct Desk {
    patch: Patch,
    /// What JavaScript has written.
    room: Vec<u8>,
    refusal: String,
    /// What it reads.
    text: String,
}

fn desk<T>(f: impl FnOnce(&mut Desk) -> T) -> T {
    DESK.with_borrow_mut(f)
}

impl Desk {
    /// Does with the patch and the text what `f` says, or keeps the words for why not.
    fn attempt(&mut self, f: impl FnOnce(&mut Patch, &str) -> Result<(), String>) -> bool {
        let text = String::from_utf8_lossy(&self.room);
        let done = f(&mut self.patch, &text);
        self.refusal = done.err().unwrap_or_default();
        self.refusal.is_empty()
    }

    fn answer(&mut self, text: String) -> usize {
        self.text = text;
        self.text.len()
    }
}

/// Room for a text of this many bytes: write it there, then call [`tell`], [`allows`] or [`take_over`]. Null if it is too
/// long.
#[unsafe(no_mangle)]
pub extern "C" fn text_room(bytes: usize) -> *mut u8 {
    if bytes > LONGEST {
        return std::ptr::null_mut();
    }
    desk(|d| {
        d.room.clear();
        d.room.resize(bytes, 0);
        d.room.as_mut_ptr()
    })
}

/// What JavaScript does with [`text_room`], for a caller in Rust.
pub fn write(text: &str) {
    desk(|d| {
        d.room.clear();
        d.room.extend_from_slice(text.as_bytes());
    });
}

/// Do what one line says. False if it is refused, and then nothing has changed.
#[unsafe(no_mangle)]
pub extern "C" fn tell() -> bool {
    changed(desk(|d| {
        d.attempt(|patch, line| patch.tell(line).map_err(|why| why.to_string()))
    }))
}

/// Go over to another patch, a whole one. Every module that this one has too, by its name, goes on as it is and keeps
/// what it remembers. False if the text cannot be read, and then nothing has changed.
#[unsafe(no_mangle)]
pub extern "C" fn take_over() -> bool {
    changed(desk(|d| {
        d.attempt(|patch, text| {
            *patch = Patch::from_text(text)?.in_place_of(patch);
            Ok(())
        })
    }))
}

/// Whether a cable could be put in now: a line `osc1 > filter1`. It changes nothing.
#[unsafe(no_mangle)]
pub extern "C" fn allows() -> bool {
    let ask = |patch: &Patch, line: &str| match line.split_whitespace().collect::<Vec<_>>()[..] {
        [from, ">", to] => patch.allows(patch.find(from)?, patch.find(to)?),
        _ => Err(Refused::NoCommand(line.into())),
    };
    desk(|d| d.attempt(|patch, line| ask(patch, line).map_err(|why| why.to_string())))
}

/// Where the text is that one of the next three has made.
#[unsafe(no_mangle)]
pub extern "C" fn text() -> *const u8 {
    desk(|d| d.text.as_ptr())
}

/// Why the last [`tell`], [`take_over`], [`allows`] or [`turn`] was refused, as a [`text`] of this many bytes.
#[unsafe(no_mangle)]
pub extern "C" fn refusal() -> usize {
    desk(|d| d.answer(d.refusal.clone()))
}

/// The patch, as a [`text`] of this many bytes that [`take_over`] reads.
#[unsafe(no_mangle)]
pub extern "C" fn patch() -> usize {
    desk(|d| d.answer(d.patch.to_text()))
}

/// The knobs of each kind of module, in their order, as JSON in a [`text`] of this many bytes.
#[unsafe(no_mangle)]
pub extern "C" fn kinds() -> usize {
    // Every name in it is plain ASCII, which Rust and JSON quote alike.
    let kinds = Kind::ADDED.into_iter().chain([Kind::Out]).map(|kind| {
        let knobs = kind.knobs().iter().map(|k| {
            format!(
                r#"{{"id":{:?},"unit":{:?},"min":{},"max":{},"start":{},"factors":{},"choices":{:?}}}"#,
                k.id, k.unit, k.min, k.max, k.start, k.factors, k.choices
            )
        });
        let knobs = knobs.collect::<Vec<_>>().join(",");
        format!("{:?}:[{knobs}]", kind.id())
    });
    let json = format!("{{{}}}", kinds.collect::<Vec<_>>().join(","));
    desk(|d| d.answer(json))
}

// ───────────── On the audio thread ─────────────

struct Machine {
    runner: WebRunner,
    bay: Bay,
    /// The graph has not been told of everything yet.
    news: bool,
    rate: u64,
    /// Frames.
    rendered: u64,
    /// The beats that were announced, and the frame of the last one.
    beats: u64,
    beat_at: u64,
}

fn with<T>(f: impl FnOnce(&mut Machine) -> T) -> Option<T> {
    MACHINE.with_borrow_mut(|machine| machine.as_mut().map(f))
}

/// Hands a new patch to the bay, if there is one here.
fn changed(done: bool) -> bool {
    if done {
        with(|m| {
            m.bay.patch = desk(|d| d.patch.clone());
            m.news = true;
        });
    }
    done
}

/// Build the engine at the browser's sample rate. False if it cannot run at that rate.
#[unsafe(no_mangle)]
pub extern "C" fn start(sample_rate: u32) -> bool {
    let (process, ready) = bay::deferred();
    // `WebRunner::new` prepares the process, and that sends the graph's control side back.
    let runner = WebRunner::new(process, sample_rate, 2, MAX_FRAMES);
    let Ok(Ok(engine)) = ready.try_recv() else {
        return false;
    };
    MACHINE.set(Some(Machine {
        runner,
        bay: Bay::new(engine, desk(|d| d.patch.clone())),
        news: true,
        rate: sample_rate.into(),
        rendered: 0,
        beats: 0,
        beat_at: 0,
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

/// Give the graph what is new. Call it before each [`render`]: several changes between two blocks are then one, and what
/// has to wait for a cable that still fades is tried again. With nothing new it does nothing. Working out a change asks for
/// memory, and [`render`] never does.
///
/// False if the graph cannot make the change: see [`refusal`]. The sound goes on as it was.
#[unsafe(no_mangle)]
pub extern "C" fn turn() -> bool {
    let done = with(|m| {
        if m.news {
            m.news = !m.bay.turn()?;
        }
        Ok(())
    });
    let Some(Err(why)) = done else {
        return true;
    };
    with(|m| m.news = false);
    desk(|d| d.refusal = why);
    false
}

/// Render the next `frames` frames (at most 128).
#[unsafe(no_mangle)]
pub extern "C" fn render(frames: usize) {
    with(|m| {
        m.runner.render_quantum(frames);
        m.rendered += frames as u64;
    });
}

/// Go to the next beat that was rendered. Call it until it says false.
#[unsafe(no_mangle)]
pub extern "C" fn next_light() -> bool {
    with(|m| {
        // Each beat from the first frame: at an odd rate a beat's length is no whole number.
        let next = (m.beats * u64::from(BAR) * m.rate).div_ceil(BEATS);
        let heard = next < m.rendered;
        if heard {
            (m.beats, m.beat_at) = (m.beats + 1, next);
        }
        heard
    })
    .unwrap_or(false)
}

/// Which beat of the bar it is, from 0 to 3. −1 before the first.
#[unsafe(no_mangle)]
pub extern "C" fn light_step() -> i32 {
    with(|m| m.beats.checked_sub(1).map_or(-1, |n| (n % BEATS) as i32)).unwrap_or(-1)
}

/// The output frame it is on.
#[unsafe(no_mangle)]
pub extern "C" fn light_frame() -> f64 {
    with(|m| m.beat_at as f64).unwrap_or(0.0)
}
