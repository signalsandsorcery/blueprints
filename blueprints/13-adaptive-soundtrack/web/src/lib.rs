//! The soundtrack behind plain exported functions, for an AudioWorklet and for the page itself.
//!
//! The browser's audio thread runs one instance of this module: [`render`] is its callback, and the other functions of the
//! first part are called between two callbacks. The page runs a second instance. It makes the music there, so that
//! composing never keeps the audio thread waiting, and it moves the walker and the wolf.

// Exporting a function under a fixed name is the only thing here that Rust calls unsafe.
#![expect(unsafe_code, reason = "exported names; there is no unsafe block")]

use std::cell::RefCell;
use std::sync::Arc;

use adaptive_soundtrack::engine::{self, Control, Mixer, Report};
use adaptive_soundtrack::music;
use adaptive_soundtrack::song::{Song, Sound};
use adaptive_soundtrack::sound::RATE;
use adaptive_soundtrack::world::{Point, SITES, World};
use aethergate_web::WebRunner;

/// The most frames [`render`] does at once: what browsers ask a worklet for.
const MAX_FRAMES: u32 = 128;
/// The most frames that travel to the audio thread at once.
const PIECE: usize = 12_000;
/// The mixer the page uses. Set it to [`Mixer::Plain`] to hear the parts without the graph.
const MIXER: Mixer = Mixer::Graph;

// ───────────── On the audio thread ─────────────

struct Machine {
    runner: WebRunner,
    control: Control,
    song: Song,
    /// The song's sounds, as far as they have arrived.
    sounds: Vec<Arc<Sound>>,
    /// The one that is arriving, and where its next piece is put first.
    arriving: Option<Sound>,
    piece: [Vec<f32>; 2],
    /// The song's number for each place on the map.
    places: [usize; SITES.len()],
    report: Option<Report>,
}

thread_local! {
    static MACHINE: RefCell<Option<Machine>> = const { RefCell::new(None) };
    static MAP: RefCell<Map> = RefCell::new(Map::default());
}

fn with<T>(f: impl FnOnce(&mut Machine) -> T) -> Option<T> {
    MACHINE.with_borrow_mut(|machine| machine.as_mut().map(f))
}

/// The song's number for each place on the map.
fn places(song: &Song) -> Option<[usize; SITES.len()]> {
    let mut places = [0; SITES.len()];
    for (site, place) in SITES.iter().zip(&mut places) {
        *place = song.places.iter().position(|p| p.name == site.name)?;
    }
    Some(places)
}

/// Build the engine at the browser's sample rate. False if it cannot run at that rate.
#[unsafe(no_mangle)]
pub extern "C" fn start(sample_rate: u32) -> bool {
    let (process, ready) = engine::deferred(MIXER);
    // `WebRunner::new` prepares the process, and that sends the control side back.
    let runner = WebRunner::new(process, sample_rate, 2, MAX_FRAMES);
    let Ok(Ok(control)) = ready.try_recv() else {
        return false;
    };
    let Ok(song) = Song::parse(music::MANIFEST) else {
        return false;
    };
    let Some(places) = places(&song) else {
        return false;
    };
    MACHINE.set(Some(Machine {
        runner,
        control,
        song,
        sounds: Vec::new(),
        arriving: None,
        piece: [vec![0.0; PIECE], vec![0.0; PIECE]],
        places,
        report: None,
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

/// Decide what comes and render the next `frames` frames (at most 128).
#[unsafe(no_mangle)]
pub extern "C" fn render(frames: usize) {
    with(|m| {
        m.control.tick();
        m.runner.render_quantum(frames);
    });
}

/// Make room for the next sound of the song. Its pieces follow, by [`arrived`].
#[unsafe(no_mangle)]
pub extern "C" fn expect(channels: usize, frames: usize) {
    with(|m| m.arriving = Some(Sound::with_room(RATE, channels, frames)));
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

/// That was the sound's last piece. After the last sound the mixer is built. False if it could not be.
#[unsafe(no_mangle)]
pub extern "C" fn complete() -> bool {
    with(|m| {
        m.sounds.extend(m.arriving.take().map(Arc::new));
        m.sounds.len() < m.song.files.len() || m.control.load(m.song.clone(), &m.sounds).is_ok()
    })
    .unwrap_or(false)
}

/// Play on, from the beginning at first.
#[unsafe(no_mangle)]
pub extern "C" fn play() -> bool {
    with(|m| m.control.play()).is_some()
}

/// Stand still.
#[unsafe(no_mangle)]
pub extern "C" fn stop() -> bool {
    with(|m| m.control.pause()).is_some()
}

/// Wish for the music of a place on the map. False if there is no such place, or no music yet.
#[unsafe(no_mangle)]
pub extern "C" fn go(site: usize) -> bool {
    with(|m| m.places.get(site).is_some_and(|place| m.control.go(*place))).unwrap_or(false)
}

/// How near the wolf is, from 0 to 1.
#[unsafe(no_mangle)]
pub extern "C" fn danger(value: f32) -> bool {
    with(|m| m.control.danger(value)).unwrap_or(false)
}

/// Go to the next report of the engine: see [`light_step`], [`light_frame`] and what follows them. Call it until it says
/// false.
#[unsafe(no_mangle)]
pub extern "C" fn next_light() -> bool {
    with(|m| {
        m.report = m.control.report();
        m.report.is_some()
    })
    .unwrap_or(false)
}

fn report<T>(f: impl FnOnce(&Machine, &Report) -> T) -> Option<T> {
    with(|m| m.report.map(|report| f(m, &report))).flatten()
}

/// The map's number for a place of the song.
fn site(m: &Machine, place: usize) -> i32 {
    let at = m.places.iter().position(|p| *p == place);
    at.map_or(-1, |at| at as i32)
}

/// What is heard from [`light_frame`] on: a place on the map, −1 for silence.
#[unsafe(no_mangle)]
pub extern "C" fn light_step() -> i32 {
    report(|m, r| if r.playing { site(m, r.place) } else { -1 }).unwrap_or(-1)
}

/// The output frame of the report. With none it is infinite: a report is made when its sound is, so none is ever taken
/// back.
#[unsafe(no_mangle)]
pub extern "C" fn light_frame() -> f64 {
    report(|_, r| r.frame as f64).unwrap_or(f64::INFINITY)
}

/// Whether it is the bridge that leads to the place.
#[unsafe(no_mangle)]
pub extern "C" fn on_bridge() -> bool {
    report(|_, r| r.bridge).unwrap_or(false)
}

/// The output frame on which this round of the place, or the bridge, began.
#[unsafe(no_mangle)]
pub extern "C" fn since() -> f64 {
    report(|_, r| r.since as f64).unwrap_or(0.0)
}

/// The place that comes next, −1 for none.
#[unsafe(no_mangle)]
pub extern "C" fn next_place() -> i32 {
    report(|m, r| r.leaving.map(|(to, _)| site(m, to)))
        .flatten()
        .unwrap_or(-1)
}

/// The output frame on which this place is left for the next.
#[unsafe(no_mangle)]
pub extern "C" fn leaves() -> f64 {
    report(|_, r| r.leaving.map(|(_, at)| at as f64))
        .flatten()
        .unwrap_or(0.0)
}

/// Cues that came too late or were refused. It should stay 0.
#[unsafe(no_mangle)]
pub extern "C" fn trouble() -> f64 {
    with(|m| m.control.trouble() as f64).unwrap_or(0.0)
}

// ───────────── On the page's own thread ─────────────

/// The game, and the sound that was composed last.
#[derive(Default)]
struct Map {
    world: World,
    song: Option<Song>,
    made: Vec<Vec<f32>>,
}

fn on_the_map<T>(f: impl FnOnce(&mut Map) -> T) -> T {
    MAP.with_borrow_mut(f)
}

/// Compose one of the song's sounds and return its frames, 0 if there is none with this number.
#[unsafe(no_mangle)]
pub extern "C" fn compose(number: usize) -> usize {
    on_the_map(|map| {
        if map.song.is_none() {
            map.song = Song::parse(music::MANIFEST).ok();
        }
        let file = map.song.as_ref().and_then(|song| song.files.get(number));
        let name = file.and_then(|file| file.strip_suffix(".wav"));
        map.made = name.and_then(music::part).unwrap_or_default();
        map.made.first().map_or(0, Vec::len)
    })
}

/// How many sounds the song has. Call [`compose`] first.
#[unsafe(no_mangle)]
pub extern "C" fn sounds() -> usize {
    on_the_map(|map| map.song.as_ref().map_or(0, |song| song.files.len()))
}

/// The channels of the sound that was composed last.
#[unsafe(no_mangle)]
pub extern "C" fn made_channels() -> usize {
    on_the_map(|map| map.made.len())
}

/// Where its samples are.
#[unsafe(no_mangle)]
pub extern "C" fn made(channel: usize) -> *const f32 {
    on_the_map(|map| {
        map.made
            .get(channel)
            .map_or(std::ptr::null(), |c| c.as_ptr())
    })
}

/// Walk to a point of the map, which is 100 wide and 75 high.
#[unsafe(no_mangle)]
pub extern "C" fn walk_to(x: f64, y: f64) {
    on_the_map(|map| map.world.walk_to(Point { x, y }));
}

/// Wake the wolf, or call it off.
#[unsafe(no_mangle)]
pub extern "C" fn wake(awake: bool) {
    on_the_map(|map| map.world.awake = awake);
}

/// Let some time pass on the map, in seconds. Returns the place whose music should play.
#[unsafe(no_mangle)]
pub extern "C" fn pass(seconds: f64) -> usize {
    on_the_map(|map| {
        map.world.pass(seconds);
        map.world.place
    })
}

/// How near the wolf is, from 0 to 1.
#[unsafe(no_mangle)]
pub extern "C" fn nearness() -> f32 {
    on_the_map(|map| map.world.danger())
}

/// Where something is: 0 and 1 for the walker, 2 and 3 for the goal, 4 and 5 for the wolf, then three numbers for each
/// place, its middle and its size. NaN after the last.
#[unsafe(no_mangle)]
pub extern "C" fn spot(number: usize) -> f64 {
    on_the_map(|map| {
        let World {
            walker, goal, wolf, ..
        } = map.world;
        let moving = [walker.x, walker.y, goal.x, goal.y, wolf.x, wolf.y];
        let still = SITES.iter().flat_map(|s| [s.at.x, s.at.y, s.radius]);
        moving
            .into_iter()
            .chain(still)
            .nth(number)
            .unwrap_or(f64::NAN)
    })
}

/// The tempo of a place on the map in beats a minute, and its beats in a bar: `which` is 0 or 1. The page's light beats
/// with it. A beat is the note that the meter counts.
#[unsafe(no_mangle)]
pub extern "C" fn pulse(site: usize, which: usize) -> f64 {
    on_the_map(|map| {
        let song = map.song.as_ref()?;
        let place = &song.places[*places(song)?.get(site)?];
        let (beats, note) = place.meter;
        Some(match which {
            0 => place.bpm * f64::from(note) / 4.0,
            _ => f64::from(beats),
        })
    })
    .unwrap_or(f64::NAN)
}
