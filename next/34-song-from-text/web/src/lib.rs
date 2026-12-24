//! Song from text behind plain exported functions, for a worker and for an AudioWorklet.
//!
//! The page runs this module twice. In a worker it reads the text and makes the song, which can take seconds. On the
//! browser's audio thread it plays the song that the worker made: [`render`] is the callback, and the other functions are
//! called between two callbacks.
//!
//! In the worker:
//!
//! 1. [`room`] gives the place for the text, and the page writes it there.
//! 2. [`check`] reads it, or [`compose`] makes the song. The answer is a JSON text at [`text`]: see `song_from_text::json`.
//! 3. [`song`] is the file, after [`compose`].
//!
//! On the audio thread: [`start`] once, [`room`] and [`load`] for a song, then [`play`], [`go`] and [`stop`]. What
//! happens is told by [`next_light`].

// Exporting a function under a fixed name is the only thing here that Rust calls unsafe. The names are fixed in the
// browser's build alone: on a computer some of them are the system's own.
#![cfg_attr(
    target_family = "wasm",
    expect(unsafe_code, reason = "exported names; there is no unsafe block")
)]

mod deck;
#[cfg(test)]
mod tests;

use std::cell::RefCell;
use std::ptr;

use song_from_text::{Problem, json, song, text};

use deck::{Deck, MAX_FRAMES, Report, What};

#[derive(Default)]
struct Desk {
    /// What the page wrote: a text, or a song for [`load`].
    file: Vec<u8>,
    /// Whether there was no room for it.
    no_room: bool,
    text: String,
    song: Vec<u8>,
}

thread_local! {
    static DESK: RefCell<Desk> = RefCell::default();
    static DECK: RefCell<Option<Deck>> = const { RefCell::new(None) };
}

fn desk<T>(f: impl FnOnce(&mut Desk) -> T) -> T {
    DESK.with_borrow_mut(f)
}

fn deck<T>(f: impl FnOnce(&mut Deck) -> T) -> Option<T> {
    DECK.with_borrow_mut(|deck| deck.as_mut().map(f))
}

/// Room for so many bytes: write them there, then call [`check`], [`compose`] or [`load`], which take them away.
/// Null if the browser does not give the memory. Write nothing then: the next call says so.
#[cfg_attr(target_family = "wasm", unsafe(no_mangle))]
pub extern "C" fn room(bytes: usize) -> *mut u8 {
    desk(|d| {
        d.file = Vec::new();
        d.no_room = d.file.try_reserve_exact(bytes).is_err();
        if d.no_room {
            return ptr::null_mut();
        }
        d.file.resize(bytes, 0);
        d.file.as_mut_ptr()
    })
}

// ───────────── In the worker ─────────────

impl Desk {
    fn tune(&mut self) -> Result<text::Tune, Problem> {
        let file = std::mem::take(&mut self.file);
        if std::mem::take(&mut self.no_room) {
            return Err(Problem::Song(
                "this page did not get the memory for the text".into(),
            ));
        }
        let words = String::from_utf8(file);
        let words = words.map_err(|_| Problem::Song("the text is not in UTF-8".into()))?;
        Ok(text::read(&words)?)
    }

    fn answer(&mut self, answer: Result<String, Problem>) -> usize {
        self.text = answer.unwrap_or_else(|problem| json::problem(&problem));
        self.text.len()
    }
}

/// Read the text in [`room`] and say what is in it, or what is wrong. Quick enough for every key that is pressed. Returns
/// how many bytes [`text`] has.
///
/// A text that is right here can still make a song that [`compose`] refuses, as one that is too loud.
#[cfg_attr(target_family = "wasm", unsafe(no_mangle))]
pub extern "C" fn check() -> usize {
    desk(|d| {
        let answer = d.tune().and_then(|tune| json::tune(&tune, None));
        d.answer(answer)
    })
}

/// Make the song of the text in [`room`]. It can take seconds. Returns how many bytes [`text`] has. The song made before
/// is let go, also if there is no new one.
#[cfg_attr(target_family = "wasm", unsafe(no_mangle))]
pub extern "C" fn compose() -> usize {
    desk(|d| {
        d.song = Vec::new();
        let answer = d.tune().and_then(|tune| {
            let made = song::make(&tune)?;
            let answer = json::tune(&tune, Some(made.frames()))?;
            // The name for programs stays the same: a page has no name for the file until it is saved.
            d.song = made.write("song-from-text")?;
            Ok(answer)
        });
        d.answer(answer)
    })
}

/// Where the answer of [`check`] or [`compose`] is, as UTF-8.
#[cfg_attr(target_family = "wasm", unsafe(no_mangle))]
pub extern "C" fn text() -> *const u8 {
    desk(|d| d.text.as_ptr())
}

/// Where the `.sasplay` file is.
#[cfg_attr(target_family = "wasm", unsafe(no_mangle))]
pub extern "C" fn song() -> *const u8 {
    desk(|d| d.song.as_ptr())
}

/// How many bytes it has. 0 if there is no song.
#[cfg_attr(target_family = "wasm", unsafe(no_mangle))]
pub extern "C" fn song_bytes() -> usize {
    desk(|d| d.song.len())
}

// ───────────── On the audio thread ─────────────

/// Make the player. False for any rate but 48,000: that is the rate of every song, so the page asks the browser for it.
#[cfg_attr(target_family = "wasm", unsafe(no_mangle))]
pub extern "C" fn start(sample_rate: u32) -> bool {
    let deck = Deck::new(sample_rate);
    let ready = deck.is_some();
    DECK.set(deck);
    ready
}

/// Take the song in [`room`] that [`compose`] made. It is checked and decoded whole, which takes longer than a block
/// lasts. So it is refused while anything sounds: call [`stop`] first and wait for the report 2 of [`what`]. False too
/// if it is not a song; then the one before stays.
#[cfg_attr(target_family = "wasm", unsafe(no_mangle))]
pub extern "C" fn load() -> bool {
    let file = desk(|d| std::mem::take(&mut d.file));
    deck(|d| d.load(&file)).unwrap_or(false)
}

/// Play the song from its first scene. What plays now fades out first. False without a song.
#[cfg_attr(target_family = "wasm", unsafe(no_mangle))]
pub extern "C" fn play() -> bool {
    deck(|d| d.play(0)).unwrap_or(false)
}

/// Go to a scene, by its place in the text from 0. While the song plays, the scene comes when the one that plays is over,
/// and the song goes on from there. The scene that plays takes back what waits. If nothing plays, the song begins with
/// the scene. False if there is no such scene.
#[cfg_attr(target_family = "wasm", unsafe(no_mangle))]
pub extern "C" fn go(scene: usize) -> bool {
    deck(|d| d.go(scene)).unwrap_or(false)
}

/// Fade out and stop, in 5 ms.
#[cfg_attr(target_family = "wasm", unsafe(no_mangle))]
pub extern "C" fn stop() {
    deck(Deck::stop);
}

/// Where a channel's rendered frames are. Null before [`start`].
#[cfg_attr(target_family = "wasm", unsafe(no_mangle))]
pub extern "C" fn output(channel: usize) -> *const f32 {
    deck(|d| d.output(channel).map(<[f32]>::as_ptr))
        .flatten()
        .unwrap_or(ptr::null())
}

/// Render the next `frames` frames (at most 128).
#[cfg_attr(target_family = "wasm", unsafe(no_mangle))]
pub extern "C" fn render(frames: usize) {
    deck(|d| d.render(frames.min(MAX_FRAMES)));
}

/// Go to the next report: see [`what`]. Call it until it says false.
#[cfg_attr(target_family = "wasm", unsafe(no_mangle))]
pub extern "C" fn next_light() -> bool {
    deck(Deck::next_report).unwrap_or(false)
}

fn report() -> Option<Report> {
    deck(|d| d.report()).flatten()
}

/// A number from 1 up, another one for each report. −1 if nothing plays any more.
#[cfg_attr(target_family = "wasm", unsafe(no_mangle))]
pub extern "C" fn light_step() -> i32 {
    match report() {
        None => -1,
        Some(report) if report.what == What::Rest => -1,
        Some(report) => report.number,
    }
}

/// The output frame of the report. With none it is infinite: a report is made when its sound is, so none is ever taken
/// back.
#[cfg_attr(target_family = "wasm", unsafe(no_mangle))]
pub extern "C" fn light_frame() -> f64 {
    report().map_or(f64::INFINITY, |report| report.frame as f64)
}

/// What the report is about:
///
/// | | | [`scene`] | [`place`] | [`number`] |
/// | --- | --- | --- | --- | --- |
/// | 0 | a scene begins, on the report's frame | which | its place in the order | how many frames it lasts |
/// | 1 | a scene waits, or −1 if none does any more | which | | the output frame on which it will begin |
/// | 2 | nothing plays any more | | | |
///
/// −1 if there is no report.
#[cfg_attr(target_family = "wasm", unsafe(no_mangle))]
pub extern "C" fn what() -> i32 {
    match report().map(|report| report.what) {
        None => -1,
        Some(What::Begins { .. }) => 0,
        Some(What::Waits { .. }) => 1,
        Some(What::Rest) => 2,
    }
}

/// The scene that the report is about, by its place in the text from 0, or −1.
#[cfg_attr(target_family = "wasm", unsafe(no_mangle))]
pub extern "C" fn scene() -> i32 {
    match report().map(|report| report.what) {
        Some(What::Begins { scene, .. }) => scene as i32,
        Some(What::Waits { scene, .. }) => scene.map_or(-1, |scene| scene as i32),
        _ => -1,
    }
}

/// The place in the order that begins, from 0. −1 for every other report.
#[cfg_attr(target_family = "wasm", unsafe(no_mangle))]
pub extern "C" fn place() -> i32 {
    match report().map(|report| report.what) {
        Some(What::Begins { place, .. }) => place as i32,
        _ => -1,
    }
}

/// The report's number: see [`what`].
#[cfg_attr(target_family = "wasm", unsafe(no_mangle))]
pub extern "C" fn number() -> f64 {
    match report().map(|report| report.what) {
        Some(What::Begins { frames, .. }) => frames as f64,
        Some(What::Waits { at, .. }) => at as f64,
        _ => 0.0,
    }
}
