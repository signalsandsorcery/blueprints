//! The explorer behind plain exported functions, for an AudioWorklet and for the page itself.
//!
//! The browser's audio thread runs one instance of this module: [`render`] is its callback, and everything else is called
//! between two callbacks. The page runs another one, which it asks about a key with [`describe`] and which makes a file with
//! [`save`]. So the page has no theory of its own.

// Exporting a function under a fixed name is the only thing here that Rust calls unsafe.
#![expect(unsafe_code, reason = "exported names; there is no unsafe block")]

use std::cell::RefCell;

use aethergate_web::WebRunner;
use blueprint_web::saving::{self, BLOCK, Saving, Sides};
use blueprint_web::{DARK, Lights};
use music_theory_explorer::engine::{self, Control};
use music_theory_explorer::song::{Bar, Song};
use music_theory_explorer::theory::{self, Key, Scale};

/// The most frames [`render`] does at once: what browsers ask a worklet for.
const MAX_FRAMES: u32 = 128;

struct Machine {
    runner: WebRunner,
    control: Control,
    /// The song being written by `set_bar`, until `apply`.
    draft: Song,
    lights: Lights,
}

fn beat_at(control: &Control, frame: u64) -> i32 {
    control.beat_at(frame).map_or(DARK, |beat| beat as i32)
}

impl Machine {
    /// Give the engine a change. It is heard a little ahead of the audio.
    fn change(&mut self, change: impl FnOnce(&mut Control) -> bool) -> bool {
        let from = self.control.earliest();
        self.lights.take_back(from, |f| beat_at(&self.control, f));
        change(&mut self.control)
    }

    /// The next block, for a file.
    fn block(&mut self, sides: &mut Sides) {
        // As `render` does it.
        let _ = self.control.pump();
        self.runner.render_quantum(BLOCK);
        for (channel, side) in sides.iter_mut().enumerate() {
            if let Some(block) = self.runner.planar_out_channel(channel, BLOCK) {
                side.copy_from_slice(block);
            }
        }
    }
}

thread_local! {
    static MACHINE: RefCell<Option<Machine>> = const { RefCell::new(None) };
    static TEXT: RefCell<String> = const { RefCell::new(String::new()) };
}

fn with<T>(f: impl FnOnce(&mut Machine) -> T) -> Option<T> {
    MACHINE.with_borrow_mut(|machine| machine.as_mut().map(f))
}

fn key(pitch: i32, scale: usize) -> Key {
    Key::on(pitch, Scale::ALL[scale % Scale::ALL.len()])
}

/// Write a key's scale, its chords and every move between them as JSON. Returns the text's length in bytes; [`text`] says
/// where it is. `scale` counts [`Scale::ALL`].
#[unsafe(no_mangle)]
pub extern "C" fn describe(pitch: i32, scale: usize, sevenths: bool) -> usize {
    let text = theory::describe(&key(pitch, scale), sevenths);
    let length = text.len();
    TEXT.set(text);
    length
}

/// Where the text of the last [`describe`] is.
#[unsafe(no_mangle)]
pub extern "C" fn text() -> *const u8 {
    TEXT.with_borrow(|text| text.as_ptr())
}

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
        draft: Song::demo(),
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
        // Sending events fails only on a song the engine has already refused in `apply`.
        let _ = m.control.pump();
        m.runner.render_quantum(frames);
    });
}

/// Go to the next beat that begins within 50 ms, for the page's light: see [`light_step`] and [`light_frame`]. Call it
/// until it says false. After a change, beats from [`light_frame`] on are announced again.
#[unsafe(no_mangle)]
pub extern "C" fn next_light() -> bool {
    with(|m| {
        let until = m.control.now() + u64::from(m.control.rate() / 20);
        m.lights.next(until, |f| beat_at(&m.control, f))
    })
    .unwrap_or(false)
}

/// The beat announced last, counted from 0 through all bars, or -1 when stopped.
#[unsafe(no_mangle)]
pub extern "C" fn light_step() -> i32 {
    with(|m| m.lights.step()).unwrap_or(DARK)
}

/// The frame that beat begins on, counted from the first frame rendered.
#[unsafe(no_mangle)]
pub extern "C" fn light_frame() -> f64 {
    with(|m| m.lights.frame() as f64).unwrap_or(0.0)
}

/// Write one bar of the next song: its chord, counted from 0, and its meter, by its place in the list of meters.
#[unsafe(no_mangle)]
pub extern "C" fn set_bar(at: usize, degree: usize, meter: usize) {
    with(|m| {
        if let Some(bar) = m.draft.bars.get_mut(at) {
            *bar = Bar { degree, meter };
        }
    });
}

/// Choose the key of the next song, and whether its chords have four notes.
#[unsafe(no_mangle)]
pub extern "C" fn set_key(pitch: i32, scale: usize, sevenths: bool) {
    with(|m| {
        m.draft.key = key(pitch, scale);
        m.draft.sevenths = sevenths;
    });
}

/// Make the first `count` bars written the song, at this tempo, with the chords, the clicks, both or neither. False if
/// the engine refused it.
#[unsafe(no_mangle)]
pub extern "C" fn apply(count: usize, tempo: u32, chords: bool, clicks: bool) -> bool {
    with(|m| {
        m.draft = Song {
            count,
            tempo,
            chords,
            clicks,
            ..m.draft
        }
        .in_range();
        let draft = m.draft;
        m.change(|control| control.apply(&draft).is_ok())
    })
    .unwrap_or(false)
}

/// Play from the first bar.
#[unsafe(no_mangle)]
pub extern "C" fn play() -> bool {
    with(|m| m.change(|control| control.play().is_ok())).unwrap_or(false)
}

/// Stop, and go back to the first bar.
#[unsafe(no_mangle)]
pub extern "C" fn stop() -> bool {
    with(|m| m.change(|control| control.stop().is_ok())).unwrap_or(false)
}

/// Strike a chord of a key in the next block, in place of what was struck before.
#[unsafe(no_mangle)]
pub extern "C" fn press_chord(pitch: i32, scale: usize, sevenths: bool, degree: usize) -> bool {
    let keys = key(pitch, scale).chord(degree, sevenths).keys();
    with(|m| m.control.press(&keys)).unwrap_or(false)
}

/// Strike one piano key in the next block, in place of what was struck before.
#[unsafe(no_mangle)]
pub extern "C" fn press_key(key: u8) -> bool {
    with(|m| m.control.press(&[key])).unwrap_or(false)
}

// ───────────── A file, on the page's own instance ─────────────

/// Begin a WAV file of the song last applied, with 24 bits, or 32 for floats. It is the second round of the bars, so the
/// last chord rings on into the first, and it goes round as the bars do. Before it, [`start`] this instance and give it
/// the song with [`set_bar`], [`set_key`] and [`apply`], as the worklet is given it. The file has the engine: this
/// instance has none afterwards. False if there is no engine.
#[unsafe(no_mangle)]
pub extern "C" fn save(bits: u32) -> bool {
    let Some(mut m) = MACHINE.take() else {
        return false;
    };
    let (rate, song) = (m.control.rate(), *m.control.song());
    let (Ok(map), Ok(from)) = (song.tempo_map(rate), m.control.play()) else {
        return false;
    };
    let round = map.frame_at(song.ticks());
    let render = move |sides: &mut Sides| m.block(sides);
    saving::begin(Saving::new(rate, from + round, round, bits, render))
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

    /// Seven bars in every meter at a tempo whose beats are no whole number of frames.
    fn song(rate: u32) {
        assert!(start(rate));
        for at in 0..7 {
            set_bar(at, at, at % 5);
        }
        set_key(3, 2, true);
        assert!(apply(7, 133, true, true));
    }

    #[test]
    fn the_file_is_the_second_round_as_it_is_heard() {
        for rate in [44_100, 48_000] {
            song(rate);
            let from = with(|m| m.control.play()).unwrap().unwrap() as usize;
            let song_now = with(|m| *m.control.song()).unwrap();
            let round = song_now.tempo_map(rate).unwrap().frame_at(song_now.ticks()) as usize;
            let heard = heard(from + 2 * round);
            song(rate);
            assert!(save(32));
            let file = filed();
            assert_eq!(file.len(), round);
            assert!(file.iter().any(|x| x.abs() > 0.05));
            assert!(file[..] == heard[from + round..from + 2 * round], "{rate}");
            // The first round has no last chord before it, so it is another sound.
            assert!(file[..] != heard[from..from + round]);
        }
    }

    #[test]
    fn its_engine_goes_with_the_file() {
        assert!(!save(24));
        song(48_000);
        assert!(save(24) && !play() && !save(24));
    }
}
