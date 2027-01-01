//! The mixer behind plain exported functions, for an AudioWorklet and for the page itself.
//!
//! The browser's audio thread runs one instance of this module: [`render`] is its callback, and everything else is called
//! between two callbacks. The page runs a second instance, which makes the eight tracks, knows our mix and makes a file of
//! the mix on the page.

// Exporting a function under a fixed name is the only thing here that Rust calls unsafe.
#![expect(unsafe_code, reason = "exported names; there is no unsafe block")]

use std::cell::RefCell;
use std::sync::Arc;

use aethergate_web::WebRunner;
use blueprint_web::saving::{self, BLOCK, Saving, Sides};
use mixer::engine::{self, Control};
use mixer::music;
use mixer::settings::{Insert, Settings, TRACKS};

/// The most frames [`render`] does at once: what browsers ask a worklet for.
const MAX_FRAMES: u32 = 128;
/// Meter readings a second.
const READINGS: u32 = 30;

struct Machine {
    runner: WebRunner,
    control: Control,
    /// The settings being written by `strip`, until `apply`.
    draft: Settings,
    /// The tracks that have arrived, until the engine has all eight.
    sounds: Vec<Vec<f32>>,
    loaded: bool,
    /// The frame of the last reading, and how many there were.
    read: u64,
    readings: i32,
    meters: [[f32; 4]; TRACKS + 1],
}

impl Machine {
    /// The next block, for a file.
    fn block(&mut self, sides: &mut Sides) {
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
    static MADE: RefCell<Vec<f32>> = const { RefCell::new(Vec::new()) };
}

fn with<T>(f: impl FnOnce(&mut Machine) -> T) -> Option<T> {
    MACHINE.with_borrow_mut(|machine| machine.as_mut().map(f))
}

// ───────────── On the audio thread ─────────────

/// Build the engine at the browser's sample rate. False if it cannot run at that rate.
#[unsafe(no_mangle)]
pub extern "C" fn start(sample_rate: u32) -> bool {
    let (process, ready) = engine::deferred(true);
    // `WebRunner::new` prepares the process, and that sends the control side back.
    let runner = WebRunner::new(process, sample_rate, 2, MAX_FRAMES);
    let Ok(Ok(control)) = ready.try_recv() else {
        return false;
    };
    MACHINE.set(Some(Machine {
        runner,
        control,
        draft: Settings::OURS,
        sounds: Vec::with_capacity(TRACKS),
        loaded: false,
        read: 0,
        readings: 0,
        meters: [[0.0; 4]; TRACKS + 1],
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

/// How many frames a track has at the engine's rate: four bars. 0 before [`start`].
#[unsafe(no_mangle)]
pub extern "C" fn sound_frames() -> usize {
    with(|m| music::frames(m.control.rate())).unwrap_or(0)
}

/// Room for the next track, [`sound_frames`] long. Write its frames there, then call [`arrived`]. Null when eight are
/// waiting, when the engine has its eight, or before [`start`].
#[unsafe(no_mangle)]
pub extern "C" fn sound_room() -> *mut f32 {
    with(|m| {
        if m.loaded || m.sounds.len() >= TRACKS {
            return std::ptr::null_mut();
        }
        let mut room = vec![0.0; music::frames(m.control.rate())];
        let at = room.as_mut_ptr();
        m.sounds.push(room);
        at
    })
    .unwrap_or(std::ptr::null_mut())
}

/// The track is there. After the eighth the mixer is ready.
#[unsafe(no_mangle)]
pub extern "C" fn arrived() -> bool {
    with(|m| {
        if m.sounds.len() < TRACKS {
            return true;
        }
        let sounds: Vec<Arc<[f32]>> = m.sounds.drain(..).map(Arc::from).collect();
        m.loaded = m.control.load(&sounds).is_ok();
        m.loaded
    })
    .unwrap_or(false)
}

/// Write a track's next settings: levels in dB, pan from −1 to 1, and the number of an effect for its insert, from 0 for
/// nothing to 4. See [`look_up`].
#[unsafe(no_mangle)]
pub extern "C" fn strip(
    at: usize,
    level: f32,
    pan: f32,
    echo: f32,
    room: f32,
    insert: usize,
    mute: bool,
    solo: bool,
) {
    with(|m| {
        if let Some(strip) = m.draft.strips.get_mut(at) {
            (strip.level_db, strip.pan) = (level, pan);
            (strip.echo_db, strip.room_db) = (echo, room);
            strip.insert = Insert::ALL
                .get(insert)
                .map_or(strip.insert, |known| known.0);
            (strip.mute, strip.solo) = (mute, solo);
        }
    });
}

/// Turn all knobs to what was written, and the master to this level in dB. Another insert asks for memory here, between
/// two callbacks.
#[unsafe(no_mangle)]
pub extern "C" fn apply(master: f32) {
    with(|m| {
        m.draft.master_db = master;
        m.control.set(&m.draft);
    });
}

/// Play on from where it stood.
#[unsafe(no_mangle)]
pub extern "C" fn play() -> bool {
    with(|m| m.control.play()).is_some()
}

/// Stand still.
#[unsafe(no_mangle)]
pub extern "C" fn stop() -> bool {
    with(|m| {
        m.control.pause();
        // Told at once.
        m.read = 0;
    })
    .is_some()
}

/// Send what the hands have set and give back the memory of effects that have gone. Between two callbacks, never in one:
/// call it when a message has been handled, and from a message a few times a second while it plays.
#[unsafe(no_mangle)]
pub extern "C" fn tend() {
    with(|m| m.control.tick());
}

/// Read the meters, thirty times a second while it plays. True if there is a new reading: see [`meters`],
/// [`light_step`], [`light_frame`] and [`place`].
#[unsafe(no_mangle)]
pub extern "C" fn next_light() -> bool {
    with(|m| {
        let (now, playing) = (m.control.now(), m.control.is_playing());
        let due = now >= m.read + u64::from(m.control.rate() / READINGS);
        if m.readings < 0 && !playing || !due {
            return false;
        }
        m.read = now;
        m.readings = if playing { (m.readings + 1).max(0) } else { -1 };
        m.meters = m.control.meters();
        true
    })
    .unwrap_or(false)
}

/// The number of the last reading, or -1 when it stands still.
#[unsafe(no_mangle)]
pub extern "C" fn light_step() -> i32 {
    with(|m| m.readings).unwrap_or(-1)
}

/// The frame it was taken on, counted from the first frame rendered.
#[unsafe(no_mangle)]
pub extern "C" fn light_frame() -> f64 {
    with(|m| m.read as f64).unwrap_or(0.0)
}

/// The last reading: for each track and then the master the peaks left and right and the averages left and right. 1 is
/// full level.
#[unsafe(no_mangle)]
pub extern "C" fn meters() -> *const f32 {
    with(|m| m.meters.as_flattened().as_ptr()).unwrap_or(std::ptr::null())
}

/// Where in the loop it is, from 0 to 1.
#[unsafe(no_mangle)]
pub extern "C" fn place() -> f64 {
    with(|m| m.control.place()).unwrap_or(0.0)
}

// ───────────── On the page's own thread ─────────────

/// Make a track at a sample rate. Returns how many frames it has; [`made`] says where it is.
#[unsafe(no_mangle)]
pub extern "C" fn make(track: usize, sample_rate: u32) -> usize {
    MADE.set(music::track(track, sample_rate));
    MADE.with_borrow(Vec::len)
}

/// The track that was made last.
#[unsafe(no_mangle)]
pub extern "C" fn made() -> *const f32 {
    MADE.with_borrow(|made| made.as_ptr())
}

/// A number of our mix, or of the one where nothing is mixed yet. `track` 8 is the master. `which`: 0 the level, 1 the
/// pan, 2 the echo, 3 the room, 4 the number of its insert.
#[unsafe(no_mangle)]
pub extern "C" fn mix(ours: bool, track: usize, which: usize) -> f32 {
    let settings = if ours { Settings::OURS } else { Settings::FLAT };
    let Some(strip) = settings.strips.get(track) else {
        return settings.master_db;
    };
    match which {
        0 => strip.level_db,
        1 => strip.pan,
        2 => strip.echo_db,
        3 => strip.room_db,
        _ => strip.insert as usize as f32,
    }
}

thread_local! {
    static NAME: RefCell<&'static str> = const { RefCell::new("") };
}

/// Look up a name: a track's, or with `insert` that of an effect. Returns its length in bytes; [`name`] says where it is.
#[unsafe(no_mangle)]
pub extern "C" fn look_up(insert: bool, number: usize) -> usize {
    let found = if insert {
        Insert::ALL.get(number).map(|known| known.1)
    } else {
        music::NAMES.get(number).copied()
    };
    NAME.set(found.unwrap_or(""));
    NAME.with_borrow(|name| name.len())
}

/// The name that was looked up last, in UTF-8.
#[unsafe(no_mangle)]
pub extern "C" fn name() -> *const u8 {
    NAME.with_borrow(|name| name.as_ptr())
}

// ───────────── A file, on the page's own instance ─────────────

/// Give this instance's own mixer the track that was made last, as [`arrived`] gives the worklet's one a track.
#[unsafe(no_mangle)]
pub extern "C" fn take_made() -> bool {
    let track = MADE.take();
    with(|m| m.sounds.push(track)).is_some() && arrived()
}

/// Begin a WAV file of the four bars, with 24 bits, or 32 for floats. It is their second round, so the echo and the room of
/// the end are in the beginning, and it goes round as the loop does. Before it, [`start`] this instance, give it the mix
/// with [`strip`] and [`apply`], and its eight tracks with [`make`] and [`take_made`]. The file has the mixer: this instance
/// has none afterwards. False if a track is missing.
#[unsafe(no_mangle)]
pub extern "C" fn save(bits: u32) -> bool {
    let Some(mut m) = MACHINE.take().filter(|m| m.loaded) else {
        return false;
    };
    let rate = m.control.rate();
    let round = music::frames(rate) as u64;
    let skip = u64::from(m.control.late()) + round;
    m.control.play();
    let render = move |sides: &mut Sides| {
        m.control.tick();
        m.block(sides);
    };
    saving::begin(Saving::new(rate, skip, round, bits, render))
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

    /// Our mix with the lead muted, and the eight tracks.
    fn set_up(rate: u32) {
        assert!(start(rate));
        for track in 0..TRACKS {
            let [level, pan, echo, room, insert] = [0, 1, 2, 3, 4].map(|n| mix(true, track, n));
            let muted = track == TRACKS - 1;
            strip(track, level, pan, echo, room, insert as usize, muted, false);
        }
        apply(-3.0);
        for track in 0..TRACKS {
            make(track, rate);
            assert!(take_made());
        }
    }

    #[test]
    fn the_file_is_the_second_round_as_it_is_heard() {
        for rate in [44_100, 48_000] {
            set_up(rate);
            assert!(play());
            let (round, late) = (sound_frames(), with(|m| m.control.late()).unwrap() as usize);
            let heard = heard(late + 2 * round);
            set_up(rate);
            assert!(save(32));
            let file = filed();
            assert!(file.len() == round && file.iter().any(|x| x.abs() > 0.05));
            assert!(file[..] == heard[late + round..late + 2 * round], "{rate}");
            // The first round has no echo of an end.
            assert!(file[..] != heard[late..late + round]);
        }
    }

    #[test]
    fn without_all_tracks_there_is_no_file() {
        assert!(!save(24) && !take_made());
        assert!(start(48_000));
        make(0, 48_000);
        assert!(take_made() && !save(24));
        set_up(48_000);
        assert!(save(24) && !play());
    }
}
