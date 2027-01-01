//! The self-test: the player with no sound card, hours of it in a minute, and the power cut again and again.
//!
//! `Bench` stands in for the sound card. It is an `aethergate` host like the real one, so the player is tested whole, but
//! it renders only when it is asked to, and it can be pulled out like a cable. The time is counted in blocks of sound.
//!
//! The songs are written by blueprint 34. What should be heard is put together here from the audio in the file: the
//! transition into each scene, the scene, the next transition. Every sample must be that one.

use std::collections::BTreeMap;
use std::fs;
use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use aethergate::{
    Counters, DeviceInfo, EventSink, Host, HostError, Offline, OpenError, OpenRequest, Process,
    Stream, Watch,
};
use blueprint_testkit::{
    Outcome, Report, check_identical, check_noticed, check_same, first_sound, peak,
};
use minstrel_engine::MinstrelControls;
use minstrel_engine::song::{Ending, PlayableSong, RATE, open_song};

use crate::deck::{self, Playing};
use crate::machine::{Key, Machine};
use crate::store::{State, Store};

/// How long the long run is if nobody says, in hours of the player's time. Without optimization it is shorter.
pub const HOURS: f64 = if cfg!(debug_assertions) { 0.05 } else { 2.0 };

/// The block of the pretended sound card, which is also how far apart the turns are: 10 ms.
const BLOCK: usize = 480;
/// The word that makes this program the one whose power is cut.
const CHILD: &str = "--self-test-child";
/// How often the power is cut.
const CUTS: u64 = 12;

/// The songs, as texts for blueprint 34: short ones, so that many are played.
const TUNES: [(&str, &str); 3] = [
    (
        "1 dawn.sasplay",
        "tempo 200\ntrack a bell -6\ntrack d kit -6\n\
         scene Low 1 bar\na c3 e3 g3 .\nd k . s .\n\
         scene High 2 bars\na c5 . g4 . | e4 - - .\nd k h s h\n\
         scene End 1 bar\na c4 . . .\n\
         order Low High Low End",
    ),
    (
        "2 noon.sasplay",
        "tempo 173\ntrack a square -12\n\
         scene One 1 bar\na f3 a3 c4 .\n\
         scene Two 1 bar\na d3 . f3 a3\n\
         order One Two",
    ),
    (
        "3 dusk.sasplay",
        "tempo 120\ntrack a soft -6\n\
         scene Only 1 bar\na a2 - c3 .\n\
         order Only",
    ),
];
/// It comes between the first two, and it is no song.
const BROKEN: &str = "1 dawn, cut short.sasplay";

type Scenario = fn(&Path, &mut Report) -> Result<(), String>;

/// Run every scenario and return the report. `hours` is the length of the long run.
pub fn run(hours: f64) -> Report {
    let scenarios: [(&str, Scenario); 9] = [
        ("the first start", first_start),
        ("keys", keys),
        ("half-written files", half_written),
        ("power cuts", power_cuts),
        ("a power cut in every scene", every_scene),
        ("the sound card goes and comes", unplugged),
        ("the songs go and come", no_songs),
        ("songs that were changed", changed),
        ("the program is held up", held_up),
    ];
    let mut report = Report::new();
    let folder = format!("headless-sasplay-player-self-test-{}", std::process::id());
    let folder = std::env::temp_dir().join(folder);
    for (i, (name, scenario)) in scenarios.into_iter().enumerate() {
        if let Err(error) = scenario(&folder.join(i.to_string()), &mut report) {
            report.check(name, Err(format!("could not run: {error}")));
        }
    }
    if let Err(error) = long_run(&folder.join("long"), hours, &mut report) {
        report.check("the long run", Err(format!("could not run: {error}")));
    }
    let _ = fs::remove_dir_all(&folder);
    report
}

// The pretended sound card.

/// A sound card with no sound, which the test holds by the other end.
#[derive(Clone, Default)]
struct Bench {
    card: Arc<Mutex<Card>>,
}

#[derive(Default)]
struct Card {
    /// The player's audio callback, while a stream is open.
    playing: Option<Offline>,
    stopped: Arc<AtomicBool>,
    unplugged: bool,
    tries: u32,
}

impl Bench {
    fn card(&self) -> MutexGuard<'_, Card> {
        self.card.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Pull the cable, or put it back.
    fn plug(&self, plugged: bool) {
        let mut card = self.card();
        card.unplugged = !plugged;
        if !plugged {
            card.stopped.store(true, Ordering::Release);
        }
    }
}

impl Host for Bench {
    fn name(&self) -> &str {
        "bench"
    }

    fn devices(&self) -> Result<Vec<DeviceInfo>, HostError> {
        Ok(Vec::new())
    }

    fn watch(&self, _: EventSink) -> Result<Watch, HostError> {
        Ok(Watch::new(|| {}))
    }

    fn open(&self, _: &OpenRequest, process: Box<dyn Process>) -> Result<Stream, OpenError> {
        let mut card = self.card();
        card.tries += 1;
        if card.unplugged {
            return Err(OpenError::NoDevice);
        }
        let offline = Offline::new(RATE, 2, BLOCK as u32, process);
        let granted = offline.granted().clone();
        card.playing = Some(offline);
        card.stopped = Arc::new(AtomicBool::new(false));
        let (stopped, poisoned) = (Arc::clone(&card.stopped), Arc::new(AtomicBool::new(false)));
        let shared = Arc::clone(&self.card);
        let close = move || {
            shared
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .playing = None;
        };
        let counters = Arc::new(Counters::default());
        Ok(Stream::new(granted, counters, stopped, poisoned, close))
    }
}

/// The player on the bench.
struct Rig {
    bench: Bench,
    machine: Machine<Bench>,
    /// Blocks gone by, which is the time.
    blocks: u64,
    /// What was heard since the last [`Rig::forget`].
    heard: Vec<f32>,
    log: Vec<String>,
    /// Whether reading a song takes no time, as the test counts it.
    waits: bool,
    /// How many songs were not ready when they were due.
    late: u32,
    /// What would be on the disk, and how often it was written.
    kept: State,
    saves: u32,
}

impl Rig {
    fn new(folder: &Path, state: State) -> Rig {
        Rig::on(Bench::default(), folder, state)
    }

    fn on(bench: Bench, folder: &Path, state: State) -> Rig {
        Rig {
            kept: state.clone(),
            saves: 0,
            late: 0,
            machine: Machine::new(bench.clone(), folder.to_path_buf(), state),
            bench,
            blocks: 0,
            heard: Vec::new(),
            log: Vec::new(),
            waits: true,
        }
    }

    /// One turn of the program, then one block of sound, if there is any.
    fn turn(&mut self) {
        let now = Duration::from_millis(10) * self.blocks as u32;
        self.log.extend(self.machine.turn(now));
        let [handed, _] = self.machine.played();
        while self.waits && self.machine.is_reading() {
            std::thread::sleep(Duration::from_micros(200));
            self.log.extend(self.machine.turn(now));
        }
        self.late += u32::from(self.machine.played()[0] != handed);
        if self.machine.is_news(&self.kept) {
            self.kept = self.machine.state().clone();
            self.saves += 1;
        }
        let from = self.heard.len();
        self.heard.resize(from + 2 * BLOCK, 0.0);
        if let Some(offline) = self.bench.card().playing.as_mut() {
            offline.render(&mut self.heard[from..]);
        }
        self.blocks += 1;
    }

    fn turns(&mut self, seconds: f64) {
        for _ in 0..(seconds * f64::from(RATE) / BLOCK as f64) as u64 {
            self.turn();
        }
    }

    /// Turn until the state is as wanted, for ten minutes at most.
    fn until(&mut self, what: &str, wanted: impl Fn(&State) -> bool) -> Result<(), String> {
        for _ in 0..60_000 {
            if wanted(self.machine.state()) {
                return Ok(());
            }
            self.turn();
        }
        Err(format!("{what} never came: {:?}", self.machine.state()))
    }

    /// Turn until this song begins, and give what was heard before it. Its own first block is kept.
    fn song(&mut self, n: usize) -> Result<Vec<f32>, String> {
        self.until(TUNES[n].0, |state| state.song == TUNES[n].0)?;
        let first = self.heard.len().saturating_sub(2 * BLOCK);
        let first = self.heard.split_off(first);
        Ok(std::mem::replace(&mut self.heard, first))
    }

    fn forget(&mut self) {
        self.heard.clear();
    }

    /// Whether `sound` is what is heard from now on. Silence at its beginning and at its end does not count, and it may
    /// take half a second to begin.
    fn listen(&mut self, sound: &[f32]) -> Outcome {
        let sound = trim(sound);
        let most = (sound.len() / 2).div_ceil(BLOCK) + 50;
        let mut first = None;
        for _ in 0..most {
            self.turn();
            first = first.or_else(|| first_sound(&self.heard));
            if first.is_some_and(|first| self.heard.len() >= first + sound.len()) {
                break;
            }
        }
        begins_with(trim(&self.heard), sound)
    }
}

/// From the first sound to the last.
fn trim(sound: &[f32]) -> &[f32] {
    let first = first_sound(sound).unwrap_or(sound.len()) & !1;
    let last = sound.iter().rposition(|s| *s != 0.0).map_or(0, |at| at + 1);
    &sound[first..last.next_multiple_of(2).max(first)]
}

fn begins_with(heard: &[f32], sound: &[f32]) -> Outcome {
    if sound.is_empty() || heard.len() < sound.len() {
        let (heard, all) = (heard.len() / 2, sound.len() / 2);
        return Err(format!("{heard} frames were heard, not {all}"));
    }
    check_identical(&heard[..sound.len()], sound)
        .map(|_| format!("{} frames, every sample as in the file", sound.len() / 2))
}

// The songs.

/// Songs in a folder, and the same ones opened here.
struct Album {
    folder: PathBuf,
    songs: Vec<PlayableSong>,
}

impl Album {
    fn new(folder: &Path) -> Result<Album, String> {
        let folder = folder.join("songs");
        fs::create_dir_all(&folder).map_err(|e| e.to_string())?;
        let mut songs = Vec::new();
        for (name, tune) in TUNES {
            let id = name.replace([' ', '.'], "-");
            let bytes = song_from_text::compose(tune, &id).map_err(|e| e.to_string())?;
            fs::write(folder.join(name), &bytes).map_err(|e| e.to_string())?;
            songs.push(open_song(&bytes).map_err(|e| e.to_string())?);
        }
        // What is no song, and what a Mac leaves beside one.
        for name in ["read me.txt", "._1 dawn.sasplay"] {
            fs::write(folder.join(name), "no song").map_err(|e| e.to_string())?;
        }
        Ok(Album { folder, songs })
    }

    /// The song from this step of its arrangement to its end.
    fn from(&self, song: usize, place: usize) -> Result<Vec<f32>, String> {
        let song = &self.songs[song];
        sound(song, &song.song().order[place..])
    }
}

/// These scenes of a song, one after the other, as its file has them: in, across and out with its own transitions.
fn sound(song: &PlayableSong, scenes: &[usize]) -> Result<Vec<f32>, String> {
    let song = song.song();
    let none = "the song has no such way";
    let (mut samples, mut before) = (Vec::new(), None);
    for (i, &scene) in scenes.iter().enumerate() {
        let step = song.step(before, scene, scenes.get(i + 1).copied());
        let step = step.ok_or(none)?;
        for span in [step.join, step.scene] {
            let frames = 2 * span.frames.start..2 * span.frames.end;
            samples.extend_from_slice(&span.clip.samples()[frames]);
        }
        before = Some(scene);
    }
    samples.extend_from_slice(song.join(before, None).ok_or(none)?.clip.samples());
    Ok(samples.iter().map(|s| f32::from(*s) / 32_768.0).collect())
}

fn at(song: usize, place: usize) -> State {
    State {
        song: TUNES[song].0.into(),
        place,
        playing: true,
    }
}

// The scenarios.

fn first_start(folder: &Path, report: &mut Report) -> Result<(), String> {
    let album = Album::new(folder)?;
    let whole = fs::read(album.folder.join(TUNES[0].0)).map_err(|e| e.to_string())?;
    let broken = album.folder.join(BROKEN);
    fs::write(broken, &whole[..whole.len() / 2]).map_err(|e| e.to_string())?;

    let mut rig = Rig::new(&album.folder, State::default());
    let dawn = album.from(0, 0)?;
    let first = rig.listen(&dawn);
    report.check("the first start: the first song, whole", first);
    // The deliberate break: the same sound, told to expect the song from its second scene.
    report.check(
        "the first start: a wrong scene is noticed",
        check_noticed(begins_with(trim(&rig.heard), trim(&album.from(0, 1)?))),
    );
    // Round the folder, and the first song again.
    for (n, name) in [(1, "the second song"), (2, "the third"), (0, "the first")] {
        rig.song(n)?;
        let heard = rig.listen(&album.from(n, 0)?);
        report.check(format!("the first start: then {name}"), heard);
    }
    // And once more round, past the broken file.
    rig.song(1)?;
    let wrong = rig.log.iter().filter(|line| line.contains(BROKEN)).count();
    report.check(
        "a file that is cut short is left out, and the log says so once",
        match wrong {
            1 if rig.log.len() == 2 => Ok(rig.log[1].clone()),
            _ => Err(format!("the log: {:?}", rig.log)),
        },
    );
    Ok(())
}

fn keys(folder: &Path, report: &mut Report) -> Result<(), String> {
    let album = Album::new(folder)?;
    let scenes = |song: usize, scenes: &[usize]| sound(&album.songs[song], scenes);

    // From the first scene to the last one, past the two between.
    let mut rig = Rig::new(&album.folder, State::default());
    rig.turns(0.2);
    rig.machine.press(Key::Scene(2));
    let heard = rig.listen(&scenes(0, &[0, 2])?);
    report.check("a scene's number: the song's own transition to it", heard);

    let mut rig = Rig::new(&album.folder, at(0, 1));
    rig.turns(0.2);
    rig.machine.press(Key::Scene(3));
    rig.turns(0.2);
    let said = rig.log.last().cloned();
    let heard = rig.listen(&album.from(0, 1)?);
    report.check(
        "a scene that the song does not have: one line, and it goes on",
        check_same("lines", &[said], &[Some("no scene 4".into())]).and(heard),
    );

    // Once more the marked passage: the song is longer by just that.
    let song = album.songs[0].song();
    let stay = song.stay.as_ref().ok_or("no passage to stay in")?;
    let mut rig = Rig::new(&album.folder, at(0, stay.place));
    rig.turns(0.1);
    rig.machine.press(Key::Stay);
    let heard = trim(&rig.song(1)?).len();
    let wanted = trim(&album.from(0, stay.place)?).len() + 2 * stay.frames.len();
    report.check(
        "stay: the marked passage once more",
        check_same("samples", &[heard], &[wanted]),
    );

    // Next and back, and round the end. The old song makes way without a click.
    let mut rig = Rig::new(&album.folder, at(1, 0));
    for (key, song) in [
        (Key::Next, 2),
        (Key::Next, 0),
        (Key::Back, 2),
        (Key::Back, 1),
    ] {
        rig.turns(0.5);
        rig.machine.press(key);
        // One block to fade the old song out.
        rig.turn();
        let end = rig.heard.split_off(rig.heard.len() - 2);
        rig.forget();
        // Its first second, so that the next key is pressed in the middle of it.
        let wanted = album.from(song, 0)?;
        let heard = rig.listen(&trim(&wanted)[..2 * RATE as usize]);
        let faded = check_same("the old song's last samples", &end, &[0.0, 0.0]);
        report.check(format!("{key:?}: {}", TUNES[song].0), faded.and(heard));
    }

    let mut rig = Rig::new(&album.folder, at(1, 1));
    rig.turns(0.2);
    rig.machine.press(Key::Back);
    rig.turn();
    rig.forget();
    let heard = rig.listen(&album.from(0, 0)?);
    report.check("Back, from a later scene: from the start", heard);

    // Stopped in the middle of a scene.
    let mut rig = Rig::new(&album.folder, at(0, 1));
    rig.turns(0.5);
    rig.machine.press(Key::StartStop);
    rig.turns(0.1);
    rig.forget();
    rig.turns(5.0);
    let (level, state) = (peak(&rig.heard), rig.machine.state().clone());
    let stopped = State {
        playing: false,
        ..at(0, 1)
    };
    report.check(
        "stop: silence, and the song stays where it is",
        check_same("states", &[(state, level)], &[(stopped.clone(), 0.0)]),
    );
    // What is left of it is heard, and then the next song.
    rig.machine.press(Key::StartStop);
    rig.forget();
    let left = trim(&rig.song(1)?).len() as f64 / trim(&album.from(0, 1)?).len() as f64;
    report.check(
        "go on: the rest of the song",
        if (0.5..0.95).contains(&left) {
            Ok(format!("{:.0} % of it", 100.0 * left))
        } else {
            Err(format!("{left} of it"))
        },
    );
    // Stopped, it is still stopped after a power cut, and then goes on.
    let mut rig = Rig::new(&album.folder, stopped);
    rig.turns(3.0);
    let level = peak(&rig.heard);
    rig.machine.press(Key::StartStop);
    // It fades in, for 5 ms. After that every sample is as in the file.
    let wanted = album.from(0, 1)?;
    let _ = rig.listen(&wanted);
    let heard = begins_with(
        trim(&rig.heard).get(2 * BLOCK..).unwrap_or_default(),
        &trim(&wanted)[2 * BLOCK..],
    );
    report.check(
        "stopped before a power cut, and after it",
        check_same("levels", &[level], &[0.0]).and(heard),
    );

    // Stopped while the next song is still being read: the old one must stop too.
    let mut rig = Rig::new(&album.folder, at(0, 1));
    rig.turns(0.5);
    rig.waits = false;
    rig.machine.press(Key::Back);
    rig.turn();
    rig.machine.press(Key::StartStop);
    rig.turns(0.03);
    rig.forget();
    rig.turns(0.5);
    report.check(
        "stop between two songs: silence",
        check_same("levels", &[peak(&rig.heard)], &[0.0]),
    );
    Ok(())
}

/// Stop the writing after every single byte. The player must know what it knew before, or already the new.
fn half_written(folder: &Path, report: &mut Report) -> Result<(), String> {
    let mut cuts = 0;
    for number in 1..=4 {
        // Started again each time: it must not write over the newer file.
        let (mut store, _) = Store::open(folder)?;
        let (old, new) = (sample(number - 1), sample(number));
        let (path, text) = store.next(&new);
        let path = path.to_path_buf();
        for bytes in 0..=text.len() {
            // Some file systems keep the length and lose what was in it.
            for rest in [0, text.len() - bytes] {
                let mut left = text.as_bytes()[..bytes].to_vec();
                left.resize(bytes + rest, 0);
                fs::write(&path, &left).map_err(|e| e.to_string())?;
                let (_, found) = Store::open(folder)?;
                let right = match number {
                    _ if bytes == text.len() => Some(&new),
                    1 => None,
                    _ => Some(&old),
                };
                if found.as_ref() != right {
                    let text = format!("save {number}, {bytes} bytes and {rest} zeros: {found:?}");
                    report.check("half-written files", Err(text));
                    return Ok(());
                }
                cuts += 1;
            }
        }
        store.save(&new)?;
    }
    report.check(
        "half-written files",
        Ok(format!(
            "cut at {cuts} places, and what was true before was still there"
        )),
    );
    Ok(())
}

/// The state after save number `number`, for the scenarios that save often.
fn sample(number: u64) -> State {
    let song = number as usize % TUNES.len();
    State {
        playing: !number.is_multiple_of(7),
        ..at(song, number as usize / 3 % [4, 2, 1][song])
    }
}

/// If this program was started to have its power cut, save without end and never return. Call it first in `main`.
pub fn become_child_if_asked() {
    let mut args = std::env::args_os().skip(1);
    if args.next().is_some_and(|word| word == CHILD) {
        let folder = args.next().map(PathBuf::from).unwrap_or_default();
        let error = save_without_end(&folder);
        eprintln!("{error:?}");
        std::process::exit(1);
    }
}

/// Save the next state, say its number, and so on. A number is said only when its save has returned.
fn save_without_end(folder: &Path) -> Result<(), String> {
    let (mut store, _) = Store::open(folder)?;
    let mut out = std::io::stdout();
    loop {
        store.save(&sample(store.number() + 1))?;
        writeln!(out, "{}", store.number()).map_err(|e| e.to_string())?;
    }
}

/// Kill the program while it saves, and start again from what is on the disk.
fn power_cuts(folder: &Path, report: &mut Report) -> Result<(), String> {
    let name = "killed while saving";
    let album = Album::new(folder)?;
    let program = std::env::current_exe().map_err(|e| e.to_string())?;
    let mut last = 0;
    for cut in 0..CUTS {
        let mut child = Command::new(&program)
            .arg(CHILD)
            .arg(folder)
            .stdout(Stdio::piped())
            .spawn()
            .map_err(|e| e.to_string())?;
        let mut said = BufReader::new(child.stdout.take().ok_or("no output")?).lines();
        let mut told = None;
        for _ in 0..3 + cut {
            let line = said.next().and_then(Result::ok);
            told = line.and_then(|line| line.parse().ok()).or(told);
        }
        // Not always at the same moment of a save.
        std::thread::sleep(Duration::from_micros(700 * cut));
        child.kill().map_err(|e| e.to_string())?;
        child.wait().map_err(|e| e.to_string())?;
        // What it said and nobody has read yet counts too. The last line may be cut, so it must be a number.
        let numbers = said.map_while(Result::ok).filter_map(|l| l.parse().ok());
        let Some(told) = numbers.last().or(told) else {
            return Err("the program that was to be killed said nothing".into());
        };
        let (store, found) = Store::open(folder)?;
        let number = store.number();
        // The save that was running may be there or not. All that was said to be saved must be.
        let good = found == Some(sample(number)) && (told..=told + 1).contains(&number);
        if !good || number <= last {
            let text = format!("cut {cut}: number {number} is {found:?}, {told} was saved");
            report.check(name, Err(text));
            return Ok(());
        }
        last = number;
    }
    report.check(name, Ok(format!("{CUTS} times, {last} saves, none lost")));

    let (_, found) = Store::open(folder)?;
    let mut state = found.ok_or("nothing was saved")?;
    state.playing = true;
    let song = TUNES.iter().position(|(name, _)| *name == state.song);
    let sound = album.from(song.ok_or("no such song")?, state.place)?;
    report.check(
        "after the last cut: it plays that song, from that scene",
        Rig::new(&album.folder, state).listen(&sound),
    );
    Ok(())
}

/// Cut the power in each scene of the longest song, and start again with what was written down when it began.
fn every_scene(folder: &Path, report: &mut Report) -> Result<(), String> {
    let album = Album::new(folder)?;
    let mut before = Rig::new(&album.folder, State::default());
    for place in 0..album.songs[0].song().order.len() {
        before.until("the scene", |state| *state == at(0, place))?;
        before.turns(0.1);
        let (mut store, _) = Store::open(folder)?;
        store.save(before.machine.state())?;
        let (_, kept) = Store::open(folder)?;
        let heard = Rig::new(&album.folder, kept.ok_or("nothing was saved")?)
            .listen(&album.from(0, place)?);
        report.check(format!("a power cut in step {}", place + 1), heard);
    }
    Ok(())
}

fn unplugged(folder: &Path, report: &mut Report) -> Result<(), String> {
    let album = Album::new(folder)?;
    let mut rig = Rig::new(&album.folder, State::default());
    // Long enough for the sound to count as well, and then into a known scene.
    rig.turns(90.0);
    rig.until("the scene", |state| *state == at(0, 1))?;
    rig.turns(0.2);
    rig.bench.plug(false);
    rig.turns(3600.0);
    let tries = rig.bench.card().tries;
    rig.bench.plug(true);
    rig.forget();
    let heard = rig.listen(&album.from(0, 1)?);
    report.check("an hour without a card: on in the same scene", heard);
    report.check(
        "an hour without a card: the log",
        check_same(
            "lines",
            &rig.log,
            &[
                "sound on offline at 48000 Hz",
                "no sound: the device stopped",
                "no sound: no device",
                "sound on offline at 48000 Hz",
            ]
            .map(String::from),
        )
        .and(if tries <= 3602 {
            Ok(format!("4 lines, after {tries} tries"))
        } else {
            Err(format!("{tries} tries in an hour"))
        }),
    );
    for _ in 0..5 {
        rig.bench.plug(false);
        rig.turns(2.0);
        rig.bench.plug(true);
        rig.turns(2.0);
    }
    report.check(
        "a loose cable: nothing new in the log",
        check_same("lines", &[rig.log.len()], &[4]),
    );

    // A card that says nothing and only stops asking.
    rig.until("the scene", |state| *state == at(0, 1))?;
    rig.bench.card().playing = None;
    rig.forget();
    rig.turns(4.0);
    let heard = rig.listen(&album.from(0, 1)?);
    report.check("a card that falls silent is opened again", heard);

    // Keys count without a card too, and the card may come late.
    let bench = Bench::default();
    bench.plug(false);
    let mut rig = Rig::on(bench, &album.folder, State::default());
    rig.turns(30.0);
    rig.machine.press(Key::Next);
    rig.turns(1.0);
    rig.bench.plug(true);
    let heard = rig.listen(&album.from(1, 0)?);
    report.check("switched on before the card is ready, and a key", heard);
    Ok(())
}

/// The songs are on a stick, and the stick is pulled out.
fn no_songs(folder: &Path, report: &mut Report) -> Result<(), String> {
    let album = Album::new(folder)?;
    let away = folder.join("away");
    let take = || fs::rename(&album.folder, &away).map_err(|e| e.to_string());
    let give = || fs::rename(&away, &album.folder).map_err(|e| e.to_string());

    take()?;
    let mut rig = Rig::new(&album.folder, at(0, 1));
    rig.turns(100.0);
    let lines = rig.log.len();
    give()?;
    let heard = rig.listen(&album.from(0, 1)?);
    report.check(
        "switched on before the songs are there",
        check_same("lines", &[lines], &[2]).and(heard),
    );

    // Pulled out in the middle of a song, which is played to its end.
    let mut rig = Rig::new(&album.folder, at(0, 0));
    rig.turns(0.5);
    take()?;
    let heard = rig.listen(&album.from(0, 0)?);
    report.check("the songs are gone: this one goes on to its end", heard);
    rig.turns(100.0);
    give()?;
    rig.forget();
    let heard = rig.listen(&album.from(1, 0)?);
    report.check("the songs are back: the next one", heard);

    // A loose stick says so once, and again when it was well for a while.
    let mut rig = Rig::new(&album.folder, at(0, 0));
    let mut lines = Vec::new();
    for _ in 0..3 {
        rig.turns(100.0);
        for _ in 0..3 {
            take()?;
            rig.machine.press(Key::Next);
            rig.turns(3.0);
            give()?;
            rig.turns(3.0);
        }
        lines.push(rig.log.len());
    }
    report.check(
        "a loose stick: one line each time it is new",
        check_same("counts of lines", &lines, &[2, 3, 4]),
    );

    // The next song could not be read beforehand, but it can be when it is due.
    let noon = album.folder.join(TUNES[1].0);
    let whole = fs::read(&noon).map_err(|e| e.to_string())?;
    fs::write(&noon, "half").map_err(|e| e.to_string())?;
    let mut rig = Rig::new(&album.folder, at(0, 3));
    rig.turns(0.5);
    fs::write(&noon, whole).map_err(|e| e.to_string())?;
    rig.song(1)?;
    let heard = rig.listen(&album.from(1, 0)?);
    let left_out = rig.log.iter().any(|line| line.contains("left out"));
    report.check(
        "a song that was not there yet: read again",
        check_same("songs left out", &[left_out], &[false]).and(heard),
    );
    Ok(())
}

/// The folder is another one than the player remembers.
fn changed(folder: &Path, report: &mut Report) -> Result<(), String> {
    let album = Album::new(folder)?;
    // The remembered song has fewer scenes now.
    let heard = Rig::new(&album.folder, at(1, 7)).listen(&album.from(1, 0)?);
    report.check("the song has no such step any more: from its start", heard);

    // The remembered song is gone. The one after it plays, from its start.
    fs::remove_file(album.folder.join(TUNES[1].0)).map_err(|e| e.to_string())?;
    let heard = Rig::new(&album.folder, at(1, 1)).listen(&album.from(2, 0)?);
    report.check("the song is gone: the one after it", heard);

    // A song that was added while another plays.
    let mut rig = Rig::new(&album.folder, at(2, 0));
    rig.turns(0.5);
    let name = "4 night.sasplay";
    fs::copy(album.folder.join(TUNES[0].0), album.folder.join(name)).map_err(|e| e.to_string())?;
    rig.machine.press(Key::Next);
    rig.turn();
    rig.forget();
    let song = rig.machine.state().song.clone();
    let heard = rig.listen(&album.from(0, 0)?);
    report.check(
        "a song that was just added is the next one",
        check_same("songs", &[song.as_str()], &[name]).and(heard),
    );

    // Nothing in the folder can be played: it does not work itself to death, and the log stays small.
    for (name, _) in TUNES {
        fs::write(album.folder.join(name), "no song").map_err(|e| e.to_string())?;
    }
    fs::remove_file(album.folder.join(name)).map_err(|e| e.to_string())?;
    let mut rig = Rig::new(&album.folder, State::default());
    let (mut looks, mut song) = (0, String::new());
    for _ in 0..60_000 {
        rig.turn();
        if rig.machine.state().song != song {
            song.clone_from(&rig.machine.state().song);
            looks += 1;
        }
    }
    report.check(
        "no file can be played: silence, four lines, and nothing written",
        check_same(
            "lines, saves and level",
            &[(rig.log.len(), rig.saves, peak(&rig.heard))],
            &[(4, 0, 0.0)],
        ),
    );
    report.check(
        "no file can be played: it takes its time",
        if (1000..=6001).contains(&looks) {
            Ok(format!("{looks} looks in ten minutes"))
        } else {
            Err(format!("{looks} looks in ten minutes"))
        },
    );
    rig.machine.press(Key::StartStop);
    rig.turns(1.0);
    report.check(
        "no file can be played: a key is written down all the same",
        check_same("saves", &[rig.saves], &[1]),
    );
    Ok(())
}

/// The program does not come to clear away what is over. The callback then keeps the song it has, and throws none away:
/// giving memory back in the callback would end this program.
fn held_up(folder: &Path, report: &mut Report) -> Result<(), String> {
    let album = Album::new(folder)?;
    let (callback, mut remote) = deck::deck();
    let mut offline = Offline::new(RATE, 2, BLOCK as u32, Box::new(callback));
    let granted = offline.granted().clone();
    let mut block = vec![0.0; 2 * BLOCK];
    let mut handed = 0;
    for _ in 0..20 {
        let controls = Arc::new(MinstrelControls::default());
        let mut process = album.songs[2].start(Ending::Stop, Arc::clone(&controls));
        process.prepare(&granted);
        handed += u64::from(remote.play(Playing { process, controls }));
        for _ in 0..3 {
            offline.render(&mut block);
        }
    }
    let mut back = 0;
    for _ in 0..20 {
        back += remote.clear();
        offline.render(&mut block);
    }
    report.check(
        "the program is held up: songs wait, and none is lost",
        check_same("songs that came back", &[back], &[handed - 1]),
    );

    // A card with a very small block. The old song has its time to fade out all the same.
    let (callback, mut remote) = deck::deck();
    let mut offline = Offline::new(RATE, 2, 32, Box::new(callback));
    let mut heard = Vec::new();
    for song in [0, 2] {
        let controls = Arc::new(MinstrelControls::default());
        let mut process = album.songs[song].start(Ending::Stop, Arc::clone(&controls));
        process.prepare(offline.granted());
        remote.play(Playing { process, controls });
        heard = vec![0.0; 2 * RATE as usize];
        for block in heard.chunks_mut(64) {
            offline.render(block);
        }
    }
    let (old, new) = heard.split_at(2 * BLOCK);
    let quiet = check_same("levels", &[peak(&old[BLOCK..])], &[0.0]);
    let new = trim(new);
    let wanted = album.from(2, 0)?;
    report.check(
        "a very small block: the old song fades out, then the new one",
        if peak(old) > 0.0 {
            quiet.and(check_identical(new, &trim(&wanted)[..new.len()]))
        } else {
            Err("the old song was silent".into())
        },
    );
    Ok(())
}

/// Play for hours. Every song is compared from its first sample to its last, and between two there is no long silence.
fn long_run(folder: &Path, hours: f64, report: &mut Report) -> Result<(), String> {
    let name = format!("{hours} hours");
    let album = Album::new(folder)?;
    let sounds = (0..TUNES.len()).map(|n| album.from(n, 0));
    let sounds = sounds.collect::<Result<Vec<_>, _>>()?;
    let mut rig = Rig::new(&album.folder, State::default());
    let started = Instant::now();
    let blocks = (hours * 3600.0 * f64::from(RATE)) as u64 / BLOCK as u64;
    let (mut count, mut longest, mut wrong) = (0usize, 0usize, None);
    let mut kept = BTreeMap::<u64, u32>::new();
    rig.song(0)?;
    while rig.blocks < blocks && wrong.is_none() {
        // The player says the next song's name just before that song's first block.
        let n = count % TUNES.len();
        let heard = rig.song((n + 1) % TUNES.len())?;
        let song = trim(&heard);
        if let Err(error) = begins_with(song, trim(&sounds[n])) {
            wrong = Some(format!("song {count}: {error}"));
        } else if song.len() != trim(&sounds[n]).len() {
            wrong = Some(format!("song {count} has more in it than it should"));
        }
        let silence = album.songs[n].song().final_silence_frames;
        let gap = heard.len().saturating_sub(2 * silence + sounds[n].len()) / 2;
        longest = longest.max(gap);
        let [handed, back] = rig.machine.played();
        *kept.entry(handed - back).or_default() += 1;
        count += 1;
    }
    let took = started.elapsed().as_secs_f64();
    report.check(
        format!("{name}: each song was ready when it was due"),
        // Only the first one has to be waited for.
        check_same("songs that were late", &[rig.late], &[1]),
    );
    report.check(
        format!("{name}: every song, sample for sample"),
        match wrong {
            Some(error) => Err(error),
            None => Ok(format!("{count} songs")),
        },
    );
    report.check(
        format!("{name}: the next song follows at once"),
        if longest <= 3 * BLOCK {
            Ok(format!("{longest} frames between two songs at most"))
        } else {
            Err(format!("{longest} frames between two songs"))
        },
    );
    report.check(
        format!("{name}: a song that is over is thrown away"),
        match kept.last_key_value() {
            Some((most @ 1..=2, _)) => Ok(format!("never more than {most} on the deck")),
            other => Err(format!("songs on the deck: {other:?}")),
        },
    );
    report.note(
        format!("{name}: speed"),
        format!(
            "{took:.1} s, {:.0} times as fast as playing",
            hours * 3600.0 / took
        ),
    );
    Ok(())
}
