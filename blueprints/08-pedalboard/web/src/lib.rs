//! The pedalboard behind plain exported functions, for an AudioWorklet and for the page itself.
//!
//! The browser's audio thread runs one instance of this module: [`render`] is its callback, and the other functions of the
//! first part are called between two callbacks. The page runs a second instance, which knows the knobs and reads files.
//! The samples travel from one to the other in pieces.

// Exporting a function under a fixed name is the only thing here that Rust calls unsafe.
#![expect(unsafe_code, reason = "exported names; there is no unsafe block")]

use std::cell::RefCell;
use std::sync::Arc;

use aethergate_web::WebRunner;
use blueprint_web::saving::{self, BLOCK, Saving, Sides};
use pedalboard::demo;
use pedalboard::engine::{self, Control, Report};
use pedalboard::pedal::{Kind, Knob};
use pedalboard::sound::{PIECE, Reader, Sound};

/// The most frames [`render`] does at once: what browsers ask a worklet for.
const MAX_FRAMES: u32 = 128;

/// How long an echo rings out at the end of a file, in seconds.
const RING: usize = 2;

/// A pedal by its number, in the order in which the board begins.
fn kind(number: i32) -> Option<Kind> {
    Kind::ALL.get(usize::try_from(number).ok()?).copied()
}

// ───────────── On the audio thread ─────────────

struct Machine {
    runner: WebRunner,
    control: Control,
    /// A sound while it arrives, and where its next piece is put first.
    arriving: Option<Sound>,
    piece: [Vec<f32>; 2],
    report: Option<Report>,
}

impl Machine {
    /// The next `count` frames, for a file, put at `at` of a block.
    fn frames(&mut self, sides: &mut Sides, at: usize, count: usize) {
        self.runner.render_quantum(count);
        for (channel, side) in sides.iter_mut().enumerate() {
            if let Some(frames) = self.runner.planar_out_channel(channel, count) {
                side[at..at + count].copy_from_slice(frames);
            }
        }
        // Nobody reads the reports of this one, and they must not fill its queue.
        while self.control.report().is_some() {}
    }
}

thread_local! {
    static MACHINE: RefCell<Option<Box<Machine>>> = const { RefCell::new(None) };
    static DESK: RefCell<Desk> = const { RefCell::new(Desk::new()) };
}

fn with<T>(f: impl FnOnce(&mut Machine) -> T) -> Option<T> {
    MACHINE.with_borrow_mut(|machine| machine.as_deref_mut().map(f))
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
    let Ok(Ok(control)) = ready.try_recv() else {
        return false;
    };
    MACHINE.set(Some(Box::new(Machine {
        runner,
        control,
        arriving: None,
        piece: [vec![0.0; PIECE], vec![0.0; PIECE]],
        report: None,
    })));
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

/// Make room for a sound of this many frames, at its own sample rate. Its pieces follow, by [`arrived`].
#[unsafe(no_mangle)]
pub extern "C" fn expect(rate: u32, channels: usize, frames: usize) {
    with(|m| m.arriving = Some(Sound::with_room(rate, channels, frames)));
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

/// That was the last piece. The sound is played from now on.
#[unsafe(no_mangle)]
pub extern "C" fn complete() -> bool {
    with(|m| {
        let sound = Arc::new(m.arriving.take()?);
        m.control.set_sound(sound).ok()
    })
    .flatten()
    .is_some()
}

/// Turn a knob of a pedal, counted from 1, or switch the pedal with number 0.
#[unsafe(no_mangle)]
pub extern "C" fn set(pedal: i32, knob: usize, value: f32) -> bool {
    kind(pedal).is_some_and(|kind| order(|c| c.set(kind, knob, value)))
}

/// Put these pedals on the board in this order; −1 for none. It allocates, so it is called between two callbacks. Call
/// [`tend`] after it until that says false.
#[unsafe(no_mangle)]
pub extern "C" fn arrange(first: i32, second: i32, third: i32, fourth: i32) -> bool {
    let wanted: Vec<Kind> = [first, second, third, fourth]
        .into_iter()
        .filter_map(kind)
        .collect();
    order(|c| c.arrange(&wanted))
}

/// Go on with a new order. True as long as there is more to do.
#[unsafe(no_mangle)]
pub extern "C" fn tend() -> bool {
    with(|m| m.control.tend().unwrap_or(false)).unwrap_or(false)
}

/// Cables that were cut with no fade since the start: 0.
#[unsafe(no_mangle)]
pub extern "C" fn cut() -> u32 {
    with(|m| m.control.cut()).unwrap_or(0)
}

/// Play the sound from its beginning, again and again.
#[unsafe(no_mangle)]
pub extern "C" fn play() -> bool {
    order(Control::play)
}

/// Stop it.
#[unsafe(no_mangle)]
pub extern "C" fn stop() -> bool {
    order(Control::stop)
}

/// Go to the next report of the engine: see [`light_step`] and [`light_frame`]. Call it until it says false.
#[unsafe(no_mangle)]
pub extern "C" fn next_light() -> bool {
    with(|m| {
        m.report = m.control.report();
        m.report.is_some()
    })
    .unwrap_or(false)
}

fn report() -> Option<Report> {
    with(|m| m.report).flatten()
}

/// The part of the sound that is played from there on, 0 to 15, or −1 when it stops.
#[unsafe(no_mangle)]
pub extern "C" fn light_step() -> i32 {
    report().map_or(-1, |r| r.step)
}

/// The output frame of the report. With none it is infinite: a report is made when its sound is, so none is ever taken
/// back.
#[unsafe(no_mangle)]
pub extern "C" fn light_frame() -> f64 {
    report().map_or(f64::INFINITY, |r| r.frame as f64)
}

// ───────────── On the page's own thread ─────────────

struct Desk {
    bytes: Vec<u8>,
    reader: Option<Reader>,
    sound: Option<Arc<Sound>>,
    text: String,
}

impl Desk {
    const fn new() -> Desk {
        Desk {
            bytes: Vec::new(),
            reader: None,
            sound: None,
            text: String::new(),
        }
    }
}

fn desk<T>(f: impl FnOnce(&mut Desk) -> T) -> T {
    DESK.with_borrow_mut(f)
}

/// Put a pedal's name into [`text`]. False if there is no such pedal.
#[unsafe(no_mangle)]
pub extern "C" fn pedal(number: i32) -> bool {
    let name = kind(number).map(Kind::name);
    desk(|d| d.text = name.unwrap_or("").into());
    name.is_some()
}

fn knob_of(pedal: i32, knob: usize) -> Option<&'static Knob> {
    kind(pedal)?.knobs().get(knob.checked_sub(1)?)
}

/// Put a knob's name and its unit into [`text`], with a line break in between. False if there is no such knob.
#[unsafe(no_mangle)]
pub extern "C" fn knob(pedal: i32, knob: usize) -> bool {
    let found = knob_of(pedal, knob);
    desk(|d| {
        d.text = found.map_or(String::new(), |k| format!("{}\n{}", k.name, k.unit));
    });
    found.is_some()
}

/// The least a knob can be set to.
#[unsafe(no_mangle)]
pub extern "C" fn knob_least(pedal: i32, knob: usize) -> f32 {
    knob_of(pedal, knob).map_or(0.0, |k| k.least)
}

/// The most.
#[unsafe(no_mangle)]
pub extern "C" fn knob_most(pedal: i32, knob: usize) -> f32 {
    knob_of(pedal, knob).map_or(0.0, |k| k.most)
}

/// Where it stands at first.
#[unsafe(no_mangle)]
pub extern "C" fn knob_home(pedal: i32, knob: usize) -> f32 {
    knob_of(pedal, knob).map_or(0.0, |k| k.home)
}

/// Take one of the three riffs. Its name is in [`text`] then.
#[unsafe(no_mangle)]
pub extern "C" fn demo_sound(number: usize) {
    desk(|d| {
        let sound = demo::riff(number);
        d.text.clone_from(&sound.name);
        d.sound = Some(Arc::new(sound));
    });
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

/// Read the header of the file. If it is false, [`text`] says why, and the sound that was open stays.
#[unsafe(no_mangle)]
pub extern "C" fn open_file() -> bool {
    desk(|d| match Reader::open(std::mem::take(&mut d.bytes)) {
        Ok(reader) => {
            // Its memory first: two long sounds may not fit.
            (d.sound, d.reader) = (None, Some(reader));
            true
        }
        Err(why) => {
            d.text = why;
            false
        }
    })
}

/// Read the next piece of it. False when the sound is complete.
#[unsafe(no_mangle)]
pub extern "C" fn read_piece() -> bool {
    desk(|d| {
        if d.reader.as_mut().is_some_and(Reader::piece) {
            return true;
        }
        if let Some(reader) = d.reader.take() {
            d.sound = Some(Arc::new(reader.into_sound()));
        }
        false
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

/// The sound's sample rate.
#[unsafe(no_mangle)]
pub extern "C" fn rate() -> u32 {
    desk(|d| d.sound.as_ref().map_or(0, |sound| sound.hertz()))
}

/// Its channels, 1 or 2.
#[unsafe(no_mangle)]
pub extern "C" fn channels() -> usize {
    desk(|d| d.sound.as_ref().map_or(0, |sound| sound.samples().len()))
}

/// Its length in frames.
#[unsafe(no_mangle)]
pub extern "C" fn frames() -> usize {
    desk(|d| d.sound.as_ref().map_or(0, |sound| sound.samples()[0].len()))
}

/// Where a channel's samples are.
#[unsafe(no_mangle)]
pub extern "C" fn sound_samples(channel: usize) -> *const f32 {
    desk(|d| {
        let sound = d.sound.as_ref();
        sound
            .and_then(|sound| sound.samples().get(channel))
            .map_or(std::ptr::null(), |samples| samples.as_ptr())
    })
}

// ───────────── A file, on the page's own thread ─────────────

/// Begin a WAV file with 24 bits, or 32 for floats: the open sound once through the board, and two seconds more for an echo to
/// ring out. Before it, [`start`] this instance at the sound's own [`rate`] and give it the board with [`set`] and
/// [`arrange`], as the worklet is given it. The file has the engine: this instance has none afterwards. False with no
/// sound, no engine, or an engine at another rate.
#[unsafe(no_mangle)]
pub extern "C" fn save(bits: u32) -> bool {
    let sound = desk(|d| d.sound.clone());
    let (Some(mut m), Some(sound)) = (MACHINE.take(), sound) else {
        return false;
    };
    let rate = m.control.rate();
    if sound.hertz() != rate {
        return false;
    }
    // The first cables fade in before the sound begins.
    for _ in 0..(rate as usize / 20).div_ceil(BLOCK) {
        m.frames(&mut [[0.0; BLOCK]; 2], 0, BLOCK);
        if m.control.tend().is_err() {
            return false;
        }
    }
    let frames = sound.samples()[0].len();
    if m.control.set_sound(sound).is_err() || m.control.play().is_err() {
        return false;
    }
    let mut done = 0;
    let render = move |sides: &mut Sides| {
        let mut at = 0;
        while at < BLOCK {
            // The last piece of the sound is a short one, so that it does not begin again.
            let count = match frames.saturating_sub(done) {
                0 => BLOCK - at,
                left => left.min(BLOCK - at),
            };
            if done == frames {
                // The queue is empty by now, so it cannot be full.
                let _ = m.control.stop();
            }
            m.frames(sides, at, count);
            at += count;
            done += count;
        }
    };
    let long = (frames + RING * rate as usize) as u64;
    saving::begin(Saving::new(rate, 0, long, bits, render))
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

#[cfg(test)]
mod tests {
    use super::*;

    /// The left side of the next frames that the worklet would play.
    fn heard(frames: usize) -> Vec<f32> {
        let mut all = Vec::new();
        while all.len() < frames {
            tend();
            render(BLOCK);
            let block = with(|m| m.runner.planar_out_channel(0, BLOCK).map(<[f32]>::to_vec));
            all.extend(block.flatten().unwrap_or_default());
        }
        all
    }

    /// The left side of a file of floats.
    fn filed() -> Vec<f32> {
        let file = saving::whole();
        let at = file.windows(4).position(|four| four == b"data").unwrap() + 8;
        let sound = file[at..].as_chunks::<8>().0;
        let left = sound.iter().map(|f| [f[0], f[1], f[2], f[3]]);
        left.map(f32::from_le_bytes).collect()
    }

    /// The board with the echo alone, or with all four pedals.
    fn board(all: bool) {
        assert!(start(rate()));
        assert!(if all {
            arrange(0, 1, 2, 3)
        } else {
            arrange(3, -1, -1, -1)
        });
    }

    #[test]
    fn the_sound_is_saved_once_as_it_is_heard_and_rings_out() {
        for (riff, all) in [(0, true), (1, true), (2, false)] {
            demo_sound(riff);
            let long = frames();
            board(all);
            heard((rate() as usize / 20).next_multiple_of(BLOCK));
            let sound = desk(|d| d.sound.clone()).unwrap();
            with(|m| m.control.set_sound(sound)).unwrap().unwrap();
            assert!(play());
            let heard = heard(long);
            board(all);
            assert!(save(32));
            let file = filed();
            assert_eq!(file.len(), long + 2 * rate() as usize);
            assert!(heard.iter().any(|x| x.abs() > 0.05));
            // The worklet's last block goes round, and the file's does not.
            let whole = long / BLOCK * BLOCK;
            assert!(file[..whole] == heard[..whole], "riff {riff}");
            let loudest = |part: &[f32]| part.iter().fold(0.0f32, |most, x| most.max(x.abs()));
            let ring = &file[long + rate() as usize / 20..];
            let [early, late] = [&ring[..20_000], &ring[ring.len() - 2000..]].map(loudest);
            assert!(early > 1e-3 && late < 0.2 * early, "{early} and {late}");
        }
    }

    #[test]
    fn what_cannot_be_saved_is_refused() {
        assert!(!save(24), "no engine");
        assert!(start(48_000) && !save(24), "no sound");
        demo_sound(0);
        assert!(start(rate() + 100) && !save(24), "another rate");
        // Its engine goes with the file, and it can be made again.
        board(true);
        assert!(save(24) && !play());
        board(true);
        assert!(save(24));
    }
}
