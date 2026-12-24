//! The sound check behind plain exported functions, for an AudioWorklet and for the page itself.
//!
//! The browser's audio thread runs one instance of this module: the functions of the first part. The page runs a second
//! one, which turns what was measured into words.

// Exporting a function under a fixed name is the only thing here that Rust calls unsafe.
#![expect(unsafe_code, reason = "exported names; there is no unsafe block")]

use std::cell::RefCell;

use aethergate_web::WebRunner;
use sound_check::result::Measured;
use sound_check::tone::{LEVEL_DB, SECONDS, Switch, Tone};
use sound_check::watch::{Groups, MOST, Watch};

/// The most frames [`render`] does at once: what browsers ask a worklet for.
const MAX_FRAMES: u32 = 128;

// ───────────── On the audio thread ─────────────

struct Machine {
    runner: WebRunner,
    switch: Switch,
    rate: u32,
    /// The first second of a count goes by to learn the device's block.
    groups: Option<(Groups, u32)>,
    period: u32,
    /// A watch for each period there can be.
    spare: Vec<Option<Watch>>,
    watch: Option<Watch>,
    /// Frames rendered, and at how many of them the next report is due.
    frames: u64,
    due: u64,
    told: u64,
}

thread_local! {
    static MACHINE: RefCell<Option<Machine>> = const { RefCell::new(None) };
    static PAPER: RefCell<Paper> = const { RefCell::new(Paper { system: Vec::new(), text: String::new() }) };
}

fn with<T>(f: impl FnOnce(&mut Machine) -> T) -> Option<T> {
    MACHINE.with_borrow_mut(|machine| machine.as_mut().map(f))
}

/// Build the tone at the browser's sample rate. False if it cannot be played at that rate.
#[unsafe(no_mangle)]
pub extern "C" fn start(sample_rate: u32) -> bool {
    if !(8_000..=192_000).contains(&sample_rate) {
        return false;
    }
    let (tone, switch) = Tone::new();
    MACHINE.set(Some(Machine {
        runner: WebRunner::new(Box::new(tone), sample_rate, 2, MAX_FRAMES),
        switch,
        rate: sample_rate,
        groups: None,
        period: 0,
        spare: Vec::new(),
        watch: None,
        frames: 0,
        due: 0,
        told: 0,
    }));
    true
}

/// Where a channel's rendered frames are. Null before [`start`].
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

/// Let the tone come, or go.
#[unsafe(no_mangle)]
pub extern "C" fn tone(on: bool) {
    with(|m| m.switch.set(on));
}

/// Begin to count, or end it. For a second it learns how many frames the device takes at a time, see [`period`]. From
/// then on calls are counted.
#[unsafe(no_mangle)]
pub extern "C" fn count(on: bool) {
    with(|m| {
        (m.watch, m.period) = (None, 0);
        m.groups = on.then(|| (Groups::new(m.rate, MAX_FRAMES), m.rate / MAX_FRAMES));
        // Made now, because the callback may not ask for memory.
        m.spare = (1..=MOST as u32)
            .map(|n| Some(Watch::new(m.rate, n * MAX_FRAMES)))
            .collect();
    });
}

/// The frames the device takes at a time. 0 while that is not known.
#[unsafe(no_mangle)]
pub extern "C" fn period() -> u32 {
    with(|m| m.period).unwrap_or(0)
}

/// A call began at this time, in milliseconds. It belongs right before [`render`].
#[unsafe(no_mangle)]
pub extern "C" fn called(milliseconds: f64) {
    with(|m| {
        let time = (milliseconds * 1e6) as u64;
        if let Some(watch) = &mut m.watch {
            watch.call(MAX_FRAMES, time);
        } else if let Some((groups, left)) = &mut m.groups {
            groups.call(time);
            *left = left.saturating_sub(1);
            if *left == 0
                && let Some(period) = groups.period()
            {
                m.period = period;
                m.watch = m
                    .spare
                    .get_mut((period / MAX_FRAMES - 1) as usize)
                    .and_then(Option::take);
            }
        }
    });
}

/// Render the next `frames` frames (at most 128).
#[unsafe(no_mangle)]
pub extern "C" fn render(frames: usize) {
    with(|m| {
        m.runner.render_quantum(frames);
        m.frames += frames as u64;
    });
}

/// Calls counted so far.
#[unsafe(no_mangle)]
pub extern "C" fn calls() -> f64 {
    with(|m| m.watch.as_ref().map_or(0.0, |w| w.calls() as f64)).unwrap_or(0.0)
}

/// Late ones among them.
#[unsafe(no_mangle)]
pub extern "C" fn late() -> f64 {
    with(|m| m.watch.as_ref().map_or(0.0, |w| w.late() as f64)).unwrap_or(0.0)
}

/// Whether a tenth of a second has passed since this last said so. Then the page is told the counts.
#[unsafe(no_mangle)]
pub extern "C" fn next_light() -> bool {
    with(|m| {
        if m.frames < m.due {
            return false;
        }
        m.told = m.due;
        m.due += u64::from(m.rate / 10);
        true
    })
    .unwrap_or(false)
}

/// The frame of that report.
#[unsafe(no_mangle)]
pub extern "C" fn light_frame() -> f64 {
    with(|m| m.told as f64).unwrap_or(0.0)
}

/// Always 0: the light is on while the sound runs.
#[unsafe(no_mangle)]
pub extern "C" fn light_step() -> i32 {
    0
}

// ───────────── On the page's own thread ─────────────

struct Paper {
    system: Vec<u8>,
    text: String,
}

/// How long a check takes, in seconds.
#[unsafe(no_mangle)]
pub extern "C" fn seconds() -> u32 {
    SECONDS
}

/// How far the tone is below full level, in dB.
#[unsafe(no_mangle)]
pub extern "C" fn softer() -> f32 {
    -LEVEL_DB
}

/// Where to write the browser's name, which has this many bytes.
#[unsafe(no_mangle)]
pub extern "C" fn system_room(bytes: usize) -> *mut u8 {
    PAPER.with_borrow_mut(|p| {
        p.system = vec![b' '; bytes.min(1_000)];
        p.system.as_mut_ptr()
    })
}

/// Put what was measured into words. NaN stands for what the browser does not tell. Returns how many bytes [`text`] has:
/// the sentence, then each figure on a line of its own as name, tab, value, and after an empty line the text to copy.
#[unsafe(no_mangle)]
pub extern "C" fn words(
    seconds: f64,
    complete: bool,
    rate: f64,
    period: f64,
    delay_ms: f64,
    whole_delay: bool,
    calls: f64,
    late: f64,
    gaps: f64,
    behind_ms: f64,
    hidden: f64,
) -> usize {
    let whole = |x: f64| (x >= 0.0).then(|| x.round() as u64);
    let some = |x: f64| x.is_finite().then_some(x);
    PAPER.with_borrow_mut(|p| {
        let measured = Measured {
            system: String::from_utf8_lossy(&p.system).into_owned(),
            seconds,
            complete,
            rate: whole(rate).map(|x| x as u32),
            block: Some(MAX_FRAMES),
            period: whole(period).map(|x| x as u32),
            delay_ms: some(delay_ms),
            delay_without: (!whole_delay).then(|| "the device's own".into()),
            calls: whole(calls),
            late: whole(late),
            gaps: whole(gaps),
            behind_ms: some(behind_ms),
            thread: None,
            hidden: some(hidden),
        };
        p.text = measured.sentence();
        for (name, value) in measured.lines() {
            p.text += &format!("\n{name}\t{value}");
        }
        p.text += "\n\n";
        p.text += &measured.text();
        p.text.len()
    })
}

/// Where the text is.
#[unsafe(no_mangle)]
pub extern "C" fn text() -> *const u8 {
    PAPER.with_borrow(|p| p.text.as_ptr())
}
