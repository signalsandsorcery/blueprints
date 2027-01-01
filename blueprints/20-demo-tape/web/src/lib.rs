//! The demo tape behind plain exported functions, for an AudioWorklet and for the page itself.
//!
//! The browser's audio thread runs one instance of this module: [`render`] is its callback, and everything else is
//! called between two callbacks. It plays, and it records what the worklet writes to [`input`] before each callback.
//! The page runs a second instance, which never renders: it holds a copy of the takes, gives the test melody and
//! writes the WAV file.
//!
//! In a browser the input and the output are one stream on one clock, so nothing has to be lined up. How late the
//! sound of the loudspeaker comes back in is one number, `late`, and the page gives it with [`record`].
//!
//! A take crosses as plain samples. The worklet's instance hands a new take over as it grows ([`fresh`]), thirty
//! times a second if the page asks that often, so nothing large is copied when it is complete. The other way, a take
//! is written to [`take_room`] and joined with [`take_set`].

// Exporting a function under a fixed name is the only thing here that Rust calls unsafe.
#![expect(unsafe_code, reason = "exported names; there is no unsafe block")]

use std::cell::{Cell, RefCell};
use std::sync::Arc;

use aethergate_web::WebRunner;
use demo_tape::beat::{BARS, BEATS, Beat, TEMPO, TEMPOS, melody as melody_of, steps};
use demo_tape::player::{Duplex, FADE_SECONDS, LEVELS, Mix, SLOTS, parts};
use demo_tape::tape::{Lineup, State, Tape, place as moved};
use scriptorium_codec::{SampleFormat, encode_wav};

/// The largest block a browser asks for.
const MAX_FRAMES: u32 = 128;

struct Machine {
    runner: WebRunner,
    tape: Tape,
    rate: u32,
    tempo: f32,
    /// Frames rendered so far, by this engine and by those before it: the frame of the next call, as the page counts.
    /// Every frame that the page is told or tells is on this count.
    now: u64,
    /// The page's frame on which this engine was made. The player and the tape count from there: a new tempo makes
    /// them anew, and their first call is their frame 0.
    made: u64,
    /// Whether the worklet wrote an input for the next call.
    there: bool,
    /// The frame of the downbeat that the last [`record`] set.
    downbeat: u64,
    /// The frame from which nothing is heard any more after a [`stop`].
    quiet: u64,
    /// The beat that [`next_light`] told last, or −1, the frame it began on, and whether one was told at all.
    step: i32,
    light: u64,
    told: Option<u64>,
    /// Where a take is written before [`take_set`], and for which slot and how many frames it was asked.
    room: Vec<f32>,
    asked: Option<(usize, usize)>,
    /// What [`fresh`] found last: where, from which frame of the take, and how many.
    fresh: (*const f32, usize, usize),
}

thread_local! {
    static MACHINE: RefCell<Option<Machine>> = const { RefCell::new(None) };
    /// The tempo and the mix that were set last. A new engine begins with them.
    static BPM: Cell<f32> = const { Cell::new(TEMPO) };
    static MIX: Cell<Mix> = const { Cell::new(Mix::START) };
    static MELODY: RefCell<Vec<f32>> = const { RefCell::new(Vec::new()) };
    static SAVED: RefCell<Vec<u8>> = const { RefCell::new(Vec::new()) };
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

/// A call that needs the engine.
fn changed(change: impl FnOnce(&mut Machine) -> Result<(), String>) -> bool {
    taken(with(change).unwrap_or_else(|| Err("the engine has not started".into())))
}

impl Machine {
    fn new(rate: u32, tempo: f32) -> Result<Machine, String> {
        let beat = Arc::new(Beat::new(rate, tempo)?);
        let frames = beat.round.frames();
        let (player, capture, ends) = parts(beat.clone(), None)?;
        let duplex = Duplex { player, capture };
        let mut tape = Tape::new(beat, ends, Lineup::OneClock);
        tape.mix(MIX.get())?;
        Ok(Machine {
            runner: WebRunner::with_input(Box::new(duplex), rate, 2, MAX_FRAMES),
            tape,
            rate,
            tempo,
            now: 0,
            made: 0,
            there: false,
            downbeat: 0,
            quiet: 0,
            step: -1,
            light: 0,
            told: None,
            room: vec![0.0; frames],
            asked: None,
            fresh: (std::ptr::null(), 0, 0),
        })
    }

    /// The frames of a fade.
    fn fade(&self) -> u64 {
        (FADE_SECONDS * self.rate as f32) as u64
    }

    /// The frame of the next call as the player and the tape count it.
    fn inner(&self) -> u64 {
        self.now - self.made
    }

    /// The last frame that was rendered, as the page counts.
    fn last(&self) -> u64 {
        self.now.saturating_sub(1)
    }

    /// What it does on the last frame that was rendered. After a stop it plays until the fade is over.
    fn state(&self) -> State {
        match self.tape.state(self.inner().saturating_sub(1)) {
            State::Rest if self.now < self.quiet => State::Plays,
            state => state,
        }
    }

    /// Where the last frame that was rendered lies: whether it is in the count-in, the frame its bar or its round of
    /// the loop began on, as the page counts, and how many frames into that it is.
    fn place(&self) -> Option<(bool, u64, usize)> {
        // The tape says where it began on its own count. On the page's count that is later by `made`.
        let (start, lead) = self.tape.run()?;
        let (start, frame) = (start + self.made, self.last());
        if self.inner() == 0 || frame < start {
            None
        } else if frame < start + lead {
            Some((true, start, (frame - start) as usize))
        } else {
            let at = (frame - start - lead) % self.tape.frames() as u64;
            Some((false, frame - at, at as usize))
        }
    }

    /// The quarter note that the last rendered frame is in, counted through the count-in's bar or through the loop,
    /// and the frame it began on.
    fn quarter(&self) -> Option<(usize, u64)> {
        let (_, began, at) = self.place()?;
        let beat = self.tape.beat();
        let quarter = beat.step_at(at) / 4;
        Some((quarter, began + beat.steps[quarter * 4] as u64))
    }
}

// ───────────── What every engine of a page has ─────────────

/// Build the engine at the browser's sample rate, with the tempo and the mix that were set last. False if it cannot
/// run at that rate. Both instances call it; a second call begins anew, without takes.
#[unsafe(no_mangle)]
pub extern "C" fn start(sample_rate: u32) -> bool {
    let made = Machine::new(sample_rate, BPM.get()).map(|machine| MACHINE.set(Some(machine)));
    taken(made)
}

/// Where a channel's rendered frames are. Null before [`start`]. It moves when [`tempo`] makes the engine anew.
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

/// Where the worklet writes what came in, one channel, before each [`render`]: room for 128 frames. Null before
/// [`start`]. It moves when [`tempo`] makes the engine anew.
#[unsafe(no_mangle)]
pub extern "C" fn input() -> *mut f32 {
    with(|m| m.runner.planar_in_channel_mut(0).map(<[f32]>::as_mut_ptr))
        .flatten()
        .unwrap_or(std::ptr::null_mut())
}

/// Whether the browser gave an input for the next [`render`]: 1 after writing to [`input`], 0 when there was none.
/// Without one, a take that is being recorded gets silence of the same length, counted in [`lost`].
#[unsafe(no_mangle)]
pub extern "C" fn input_there(there: u32) {
    with(|m| m.there = there != 0);
}

/// Render the next `frames` frames (at most 128), and take in the input that was written for them.
#[unsafe(no_mangle)]
pub extern "C" fn render(frames: usize) {
    with(|m| {
        if std::mem::take(&mut m.there) {
            m.runner.input_ready(frames);
        }
        m.now += m.runner.render_quantum(frames) as u64;
        m.tape.pump();
    });
}

/// Look whether a new beat has begun. True if so: see [`light_step`] and [`light_frame`]. True once more when it has
/// stopped and nothing is heard any more.
#[unsafe(no_mangle)]
pub extern "C" fn next_light() -> bool {
    with(|m| {
        if m.state() == State::Rest {
            let was = std::mem::replace(&mut m.step, -1);
            (m.light, m.told) = (m.last(), None);
            return was >= 0;
        }
        match m.quarter() {
            Some((quarter, began)) if m.told != Some(began) => {
                (m.step, m.light, m.told) = (quarter as i32, began, Some(began));
                true
            }
            _ => false,
        }
    })
    .unwrap_or(false)
}

/// The beat that [`next_light`] told last: the quarter note, 0 to 15 through the four bars and 0 to 3 through the
/// count-in. −1 when it stands still.
#[unsafe(no_mangle)]
pub extern "C" fn light_step() -> i32 {
    with(|m| m.step).unwrap_or(-1)
}

/// The frame that beat began on, counted from the first frame rendered.
#[unsafe(no_mangle)]
pub extern "C" fn light_frame() -> f64 {
    with(|m| m.light as f64).unwrap_or(0.0)
}

// ───────────── On both instances ─────────────

/// Write what this engine is as JSON, for [`text`]. Returns its length in bytes.
///
/// `{"bars","beats","countIn","tempo":[least, most, start],"takes","level":[..],"pan":[..],"beat":[..]}`. The three
/// rows at the end are the least, the most and the start of the take's level in dB, of its pan and of the beat's
/// level in dB. A level at its least is silent.
#[unsafe(no_mangle)]
pub extern "C" fn about() -> usize {
    let (low, high) = LEVELS;
    TEXT.set(format!(
        "{{\"bars\":{BARS},\"beats\":{BEATS},\"countIn\":1,\"tempo\":[{},{},{TEMPO}],\"takes\":{SLOTS},\
         \"level\":[{low},{high},0],\"pan\":[-1,1,0],\"beat\":[{low},{high},0]}}",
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

/// Set the tempo in beats a minute. Refused while there is a take, because it would not fit, and while it plays or
/// records, because a new tempo makes the beat anew: that is up to sixteen seconds of sound, too much to make
/// between two callbacks while something is heard. Stop, wait for the report that it stands still, then set it.
///
/// The engine is made anew: [`output`] and [`input`] move.
#[unsafe(no_mangle)]
pub extern "C" fn tempo(bpm: f32) -> bool {
    let done = MACHINE.with_borrow_mut(|machine| {
        // A tempo outside the range is refused in the same words by whoever is asked.
        steps(48_000, bpm)?;
        if let Some(m) = machine.as_mut() {
            if (0..SLOTS).any(|slot| m.tape.take(slot).is_some()) || m.tape.reported().is_some() {
                return Err("there is a take: at another tempo it would not fit".to_string());
            }
            if m.state() != State::Rest {
                return Err("stop first: a new tempo makes the beat anew".to_string());
            }
            if bpm != m.tempo {
                let mut fresh = Machine::new(m.rate, bpm)?;
                // The frames go on counting: what the page was told stays true.
                (fresh.now, fresh.made) = (m.now, m.now);
                *m = fresh;
            }
        }
        BPM.set(bpm);
        Ok(())
    });
    taken(done)
}

/// How many frames the four bars have, at this sample rate and tempo. 0 before [`start`].
#[unsafe(no_mangle)]
pub extern "C" fn frames() -> usize {
    with(|m| m.tape.frames()).unwrap_or(0)
}

/// Set the mix: the take that is heard (−1 for none), its level in dB, its pan from −1 to 1, and the beat's level
/// in dB. While it plays, a change is heard over ten milliseconds. A slot without a take may be chosen: it is heard
/// as soon as it has one.
#[unsafe(no_mangle)]
pub extern "C" fn mix(chosen: i32, take_db: f32, pan: f32, beat_db: f32) -> bool {
    let mix = Mix {
        chosen: usize::try_from(chosen).ok(),
        take_db,
        pan,
        beat_db,
    };
    changed(|m| {
        m.tape.mix(mix)?;
        MIX.set(mix);
        Ok(())
    })
}

/// Room to write a take of `frames` frames into, one channel, frame 0 on the downbeat. Null if it is refused: the
/// slot has a take ([`take_clear`] first), or `frames` is more than [`frames`]. Then call [`take_set`].
#[unsafe(no_mangle)]
pub extern "C" fn take_room(slot: usize, frames: usize) -> *mut f32 {
    let mut room = std::ptr::null_mut();
    changed(|m| {
        m.asked = None;
        if slot >= SLOTS {
            return Err(format!("there are {SLOTS} takes"));
        }
        if m.tape.take(slot).is_some() || m.tape.recording() == Some(slot) {
            return Err("that take is there: clear it first".to_string());
        }
        if frames > m.room.len() {
            return Err(format!(
                "{frames} frames are more than the four bars have: {}",
                m.room.len()
            ));
        }
        m.asked = Some((slot, frames));
        room = m.room.as_mut_ptr();
        Ok(())
    });
    room
}

/// The samples written to [`take_room`] are the take of `slot`. They are copied once.
#[unsafe(no_mangle)]
pub extern "C" fn take_set(slot: usize) -> bool {
    changed(|m| match m.asked.take() {
        Some((asked, frames)) if asked == slot => m.tape.put(slot, &m.room[..frames]),
        _ => Err("ask for the take's room first".to_string()),
    })
}

/// As [`take_set`], and the take lies `later` frames later in the four bars, or earlier if `later` is negative.
///
/// Give it the samples as they were recorded each time, and keep those: this moves the copy in the room. What is
/// pushed past the end of the four bars is dropped, and so is what is pushed before their beginning. It does not come
/// round at the other end. A take moved later rises over 3 ms where its sound begins, as every take does when it
/// plays; one moved earlier is shorter, and the player's fades are at its new ends. So neither begins with a click.
#[unsafe(no_mangle)]
pub extern "C" fn take_set_at(slot: usize, later: i32) -> bool {
    changed(|m| match m.asked.take() {
        Some((asked, frames)) if asked == slot => {
            let kept = moved(&mut m.room, frames, i64::from(later), m.rate);
            m.tape.put(slot, &m.room[..kept])
        }
        _ => Err("ask for the take's room first".to_string()),
    })
}

/// Take a take away.
#[unsafe(no_mangle)]
pub extern "C" fn take_clear(slot: usize) -> bool {
    changed(|m| m.tape.clear(slot))
}

// ───────────── On the page's instance ─────────────

/// Make the test melody at this tempo and sample rate: one channel, frame 0 on the downbeat, as long as the four
/// bars. Returns its length in frames; [`melody_samples`] says where it is.
#[unsafe(no_mangle)]
pub extern "C" fn melody() -> usize {
    let mut frames = 0;
    changed(|m| {
        let sound = melody_of(m.rate, m.tempo)?;
        frames = sound.len();
        MELODY.set(sound);
        Ok(())
    });
    frames
}

/// Where the melody is that [`melody`] made last.
#[unsafe(no_mangle)]
pub extern "C" fn melody_samples() -> *const f32 {
    MELODY.with_borrow(|sound| sound.as_ptr())
}

/// Write the four bars once as a WAV file with two channels, of 16 or 24 bits: the beat and the chosen take with the
/// mix as it is, the same numbers as are heard. The take fades over its last ten milliseconds, where the beat is
/// silent, so the file ends in silence. Returns the file's length in bytes, 0 if refused; [`saved`] says where it is.
#[unsafe(no_mangle)]
pub extern "C" fn save(bits: u32) -> usize {
    let mut length = 0;
    changed(|m| {
        let format = match bits {
            16 => SampleFormat::I16,
            24 => SampleFormat::I24,
            _ => return Err("a file of 16 or of 24 bits".to_string()),
        };
        let sound = m.tape.mixdown()?;
        let file = encode_wav(&[&sound.left, &sound.right], m.rate, format)
            .map_err(|error| format!("the file could not be written: {error:?}"))?;
        length = file.len();
        SAVED.set(file);
        Ok(())
    });
    length
}

/// Where the file is that [`save`] wrote last.
#[unsafe(no_mangle)]
pub extern "C" fn saved() -> *const u8 {
    SAVED.with_borrow(|file| file.as_ptr())
}

// ───────────── On the audio thread's instance ─────────────

/// Play the four bars round and round, from their beginning.
#[unsafe(no_mangle)]
pub extern "C" fn play() -> bool {
    changed(|m| m.tape.play())
}

/// Stop, with a fade of ten milliseconds. A recording keeps what is there from the downbeat on; before the downbeat
/// it leaves nothing.
#[unsafe(no_mangle)]
pub extern "C" fn stop() -> bool {
    changed(|m| {
        let sounding = m.state() != State::Rest;
        m.tape.stop()?;
        if sounding {
            m.quiet = m.now + m.fade();
        }
        Ok(())
    })
}

/// Count one bar in, then record the four bars into `slot`. Refused if the slot has a take.
///
/// The input that arrives `late` frames after the downbeat is the take's frame 0, so the recording goes on `late`
/// frames into the next round. The count-in begins ten milliseconds after this call: what plays fades out first.
/// [`downbeat`] is valid at once. The input is never played back while it is recorded.
#[unsafe(no_mangle)]
pub extern "C" fn record(slot: usize, late: u32) -> bool {
    changed(|m| {
        // The tape is told on its own count, the page on the page's.
        let at = m.inner() + m.fade();
        m.tape.record(slot, i64::from(late), Some(at))?;
        m.downbeat = m.made + at + m.tape.beat().count_in.frames() as u64;
        Ok(())
    })
}

/// The frame of the downbeat after the last [`record`]: the frame of the engine on which the loop begins. A sound
/// that the page starts so that it arrives on this frame plus `late` is the take from its first sample.
#[unsafe(no_mangle)]
pub extern "C" fn downbeat() -> f64 {
    with(|m| m.downbeat as f64).unwrap_or(0.0)
}

// ───────────── Reports: what is true after the last render ─────────────

/// Where it is: 0 to 1 through the four bars, or through the bar of the count-in. 0 when it stands still.
#[unsafe(no_mangle)]
pub extern "C" fn place() -> f64 {
    with(|m| {
        let (counting, _, at) = m.place()?;
        let beat = m.tape.beat();
        let whole = if counting {
            beat.count_in.frames()
        } else {
            beat.round.frames()
        };
        Some(at as f64 / whole as f64)
    })
    .flatten()
    .unwrap_or(0.0)
}

/// What it does: 0 rests, 1 counts in, 2 records, 3 plays. After [`stop`] it plays until nothing is heard any more.
#[unsafe(no_mangle)]
pub extern "C" fn state() -> u32 {
    with(|m| match m.state() {
        State::Rest => 0,
        State::CountIn => 1,
        State::Records => 2,
        State::Plays => 3,
    })
    .unwrap_or(0)
}

/// The beat of the bar: 0 to 3.
#[unsafe(no_mangle)]
pub extern "C" fn beat() -> u32 {
    with(|m| {
        m.quarter()
            .map_or(0, |(quarter, _)| (quarter % BEATS) as u32)
    })
    .unwrap_or(0)
}

/// The loudest sample of the input since this was last asked.
#[unsafe(no_mangle)]
pub extern "C" fn peak() -> f32 {
    with(|m| m.tape.peak()).unwrap_or(0.0)
}

/// Frames of the take that is recorded, or of the last one, whose time has passed and that never came in. They are
/// silence.
#[unsafe(no_mangle)]
pub extern "C" fn lost() -> f64 {
    with(|m| m.tape.lost() as f64).unwrap_or(0.0)
}

/// The slot of the take that is recorded, and of one that is complete until [`fresh`] has given the last of it.
/// −1 for none.
#[unsafe(no_mangle)]
pub extern "C" fn slot() -> i32 {
    with(|m| m.tape.reported().map_or(-1, |slot| slot as i32)).unwrap_or(-1)
}

/// The samples of the take that came since this was last asked: where they are, or null if there are none.
/// [`fresh_at`] says which frame of the take the first of them is and [`fresh_frames`] how many they are. Read them
/// before the next call that changes a take.
#[unsafe(no_mangle)]
pub extern "C" fn fresh() -> *const f32 {
    with(|m| {
        m.fresh = match m.tape.fresh() {
            Some(fresh) if !fresh.samples.is_empty() => {
                (fresh.samples.as_ptr(), fresh.at, fresh.samples.len())
            }
            _ => (std::ptr::null(), 0, 0),
        };
        m.fresh.0
    })
    .unwrap_or(std::ptr::null())
}

/// The take's frame of the first sample that [`fresh`] found last.
#[unsafe(no_mangle)]
pub extern "C" fn fresh_at() -> usize {
    with(|m| m.fresh.1).unwrap_or(0)
}

/// How many samples [`fresh`] found last.
#[unsafe(no_mangle)]
pub extern "C" fn fresh_frames() -> usize {
    with(|m| m.fresh.2).unwrap_or(0)
}

// ───────────── For callers in Rust ─────────────
//
// A test in Rust cannot read or write through the pointers above without unsafe code, so these do it.

/// What a worklet does before [`render`]: write what came in, at most 128 frames.
pub fn feed(samples: &[f32]) {
    with(|m| {
        if let Some(room) = m.runner.planar_in_channel_mut(0) {
            let n = samples.len().min(room.len());
            room[..n].copy_from_slice(&samples[..n]);
        }
    });
    input_there(1);
}

/// What a worklet reads after [`render`]: one side of the last `frames` frames.
pub fn heard(channel: usize, frames: usize) -> Vec<f32> {
    with(|m| {
        m.runner
            .planar_out_channel(channel, frames)
            .map(<[f32]>::to_vec)
    })
    .flatten()
    .unwrap_or_default()
}

/// What a page does with [`take_room`] and [`take_set`].
pub fn put(slot: usize, samples: &[f32]) -> bool {
    if take_room(slot, samples.len()).is_null() {
        return false;
    }
    with(|m| m.room[..samples.len()].copy_from_slice(samples));
    take_set(slot)
}

/// What a page does with [`take_room`] and [`take_set_at`].
pub fn put_at(slot: usize, samples: &[f32], later: i32) -> bool {
    if take_room(slot, samples.len()).is_null() {
        return false;
    }
    with(|m| m.room[..samples.len()].copy_from_slice(samples));
    take_set_at(slot, later)
}

/// What a page does with [`fresh`], [`fresh_at`] and [`fresh_frames`]: the take's frame of the first new sample, and
/// the new samples.
pub fn fresh_samples() -> (usize, Vec<f32>) {
    with(|m| {
        let found = m.tape.fresh();
        let found = found.map_or((0, Vec::new()), |fresh| (fresh.at, fresh.samples.to_vec()));
        m.fresh = (std::ptr::null(), found.0, found.1.len());
        found
    })
    .unwrap_or_default()
}

/// What a page reads after [`save`] and [`melody`].
pub fn saved_file() -> Vec<u8> {
    SAVED.with_borrow(Vec::clone)
}

/// The melody that [`melody`] made last.
pub fn melody_sound() -> Vec<f32> {
    MELODY.with_borrow(Vec::clone)
}

/// What a page reads after [`about`].
pub fn about_text() -> String {
    about();
    TEXT.with_borrow(String::clone)
}

/// What a page reads after [`refusal`]: why the last call was refused, or nothing.
pub fn said() -> String {
    refusal();
    TEXT.with_borrow(String::clone)
}
