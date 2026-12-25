//! The self-test: the box with no sound card, days of it in a minute, and the power cut again and again.
//!
//! `Bench` stands in for the sound card. It is an `aethergate` host like the real one, so the box is tested whole, but it
//! renders only when it is asked to, and it can be pulled out like a cable. The time is counted in the frames it rendered.
//!
//! What the box plays is read from the engine's log of hits: which drum, on which frame. It must equal the beat, repeated,
//! worked out here from the bar and the tempo map alone.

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
    AllocWatch, Outcome, Report, check_identical, check_noticed, check_same, peak,
};
use drum_machine::engine::{Hit, Settings, Stats};

use crate::beats::{BEATS, Key, State};
use crate::machine::Machine;
use crate::store::Store;

/// How long the long run is if nobody says, in hours of the box's time. Without optimization it is shorter.
pub const HOURS: f64 = if cfg!(debug_assertions) { 0.25 } else { 6.0 };

/// The sample rate and the block of the pretended sound card.
const RATE: u32 = 48_000;
const BLOCK: usize = 480;
/// The word that makes this program the one whose power is cut.
const CHILD: &str = "--self-test-child";
/// How often the power is cut.
const CUTS: u64 = 12;

type Scenario = fn(&Path, &mut Report) -> Result<(), String>;

/// Run every scenario and return the report. `hours` is the length of the long run.
pub fn run(hours: f64) -> Report {
    let scenarios: [(&str, Scenario); 6] = [
        ("switched on", switched_on),
        ("keys", keys),
        ("half-written files", half_written),
        ("power cuts", power_cuts),
        ("the sound card goes and comes", unplugged),
        ("no sound card at all", never_there),
    ];
    let mut report = Report::new();
    let folder = std::env::temp_dir().join(format!("the-box-self-test-{}", std::process::id()));
    for (i, (name, scenario)) in scenarios.into_iter().enumerate() {
        if let Err(error) = scenario(&folder.join(i.to_string()), &mut report) {
            report.check(name, Err(format!("could not run: {error}")));
        }
    }
    let _ = fs::remove_dir_all(&folder);
    if let Err(error) = long_run(hours, &mut report) {
        report.check("long run", Err(format!("could not run: {error}")));
    }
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
    /// The box's audio callback, while a stream is open.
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

/// The box on the bench.
struct Rig {
    bench: Bench,
    machine: Machine<Bench>,
    /// Blocks gone by, which is the time.
    blocks: u64,
    block: Vec<f32>,
    hits: Vec<Hit>,
    log: Vec<String>,
}

impl Rig {
    fn new(state: State) -> Rig {
        Rig::on(Bench::default(), state)
    }

    fn on(bench: Bench, state: State) -> Rig {
        let settings = Settings {
            log_hits: true,
            ..Settings::default()
        };
        Rig {
            machine: Machine::new(bench.clone(), settings, state),
            bench,
            blocks: 0,
            block: vec![0.0; 2 * BLOCK],
            hits: Vec::with_capacity(8192),
            log: Vec::new(),
        }
    }

    fn now(&self) -> Duration {
        Duration::from_secs(self.blocks) * BLOCK as u32 / RATE
    }

    /// One turn of the program, then one block of sound, if there is any.
    fn turn(&mut self) {
        if let Some(line) = self.machine.turn(self.now()) {
            self.log.push(line);
        }
        self.block.fill(0.0);
        if let Some(offline) = self.bench.card().playing.as_mut() {
            offline.render(&mut self.block);
        }
        self.blocks += 1;
        if let Some(control) = self.machine.control() {
            control.take_hits(&mut self.hits);
        }
    }

    fn turns(&mut self, seconds: f64) {
        for _ in 0..(seconds * f64::from(RATE) / BLOCK as f64) as u64 {
            self.turn();
        }
    }

    fn stats(&mut self) -> Stats {
        self.machine
            .control()
            .map(|c| c.stats())
            .unwrap_or_default()
    }

    /// Listen for some seconds, after a moment for the last change to pass, and compare with what `state` should play.
    fn listen(&mut self, state: State) -> Outcome {
        self.turns(0.5);
        self.hits.clear();
        self.turns(8.0);
        self.hits.sort_unstable();
        if !state.playing {
            let level = peak(&self.block);
            return if self.hits.is_empty() && level == 0.0 {
                Ok(format!("{state}: silence"))
            } else {
                Err(format!("{state}: {} hits, level {level}", self.hits.len()))
            };
        }
        let control = self.machine.control().ok_or("there is no sound")?;
        let beat = Beat::of(state, |tick| control.map().frame_at(tick));
        let first = *self.hits.first().ok_or(format!("{state}: silence"))?;
        // The listening began somewhere in the bar. One place in it must fit all that was heard.
        let fits = (0..beat.hits.len() as u64).any(|from| {
            let at = beat.hit(from).frame;
            first.frame >= at
                && (from..).zip(&self.hits).all(|(n, heard)| {
                    let mut hit = beat.hit(n);
                    hit.frame += first.frame - at;
                    hit == *heard
                })
        });
        if fits && self.hits.len() >= beat.hits.len() {
            Ok(format!("{state}: {} hits, exact", self.hits.len()))
        } else {
            Err(format!(
                "this is not {state}: {:?}…",
                &self.hits[..self.hits.len().min(6)]
            ))
        }
    }
}

/// A beat as a list of hits, repeated for ever.
struct Beat {
    /// One bar, by frame and drum.
    hits: Vec<Hit>,
    bar: u64,
}

impl Beat {
    fn of(state: State, frame_at: impl Fn(i64) -> u64) -> Beat {
        let (pattern, sounds) = (state.pattern(), state.sounds());
        let hits = pattern.hits().into_iter().map(|h| Hit {
            frame: frame_at(h.tick),
            pad: h.pad as u8,
            sound: sounds[h.pad],
            velocity: h.velocity,
        });
        let mut hits: Vec<Hit> = hits.collect();
        hits.sort_unstable();
        Beat {
            hits,
            bar: frame_at(pattern.meter.bar_ticks()),
        }
    }

    /// Hit number `n` from the beginning of a bar.
    fn hit(&self, n: u64) -> Hit {
        let (bars, i) = (n / self.hits.len() as u64, n % self.hits.len() as u64);
        let mut hit = self.hits[i as usize];
        hit.frame += bars * self.bar;
        hit
    }
}

// The scenarios.

fn switched_on(folder: &Path, report: &mut Report) -> Result<(), String> {
    let (_, before) = Store::open(folder)?;
    let state = before.unwrap_or_default();
    let mut rig = Rig::new(state);
    rig.turns(1.0);
    let first = rig.hits.first().map(|hit| hit.frame);
    report.check(
        "switched on for the first time: it plays",
        match first {
            Some(frame) if frame < u64::from(RATE) / 10 => {
                Ok(format!("the first drum on frame {frame}"))
            }
            other => Err(format!("the first drum on frame {other:?}")),
        },
    );
    report.check("switched on: the beat", rig.listen(state));
    // The deliberate break: the same listening, told to expect the next beat.
    report.check(
        "switched on: another beat than expected is noticed",
        check_noticed(rig.listen(state.after(Key::Next))),
    );
    Ok(())
}

fn keys(folder: &Path, report: &mut Report) -> Result<(), String> {
    let (mut store, _) = Store::open(folder)?;
    let mut rig = Rig::new(State::default());
    rig.turns(1.0);
    let mut state = State::default();
    // Every beat, both ways round, on other drums, and stopped and started between.
    for line in [
        "n", "n", "d", "n", "n", "", "n", "", "n", "b", "d", "3", "p",
    ] {
        let key = Key::read(line).ok_or("a key was not read")?;
        state = state.after(key);
        let made = rig.machine.press(key);
        store.save(&made)?;
        if made != state {
            return Err(format!("the key {line:?} made {made}, not {state}"));
        }
        let heard = rig.listen(state);
        let (_, kept) = Store::open(folder)?;
        let outcome = match kept {
            Some(kept) if kept == state => heard,
            other => Err(format!("saved as {other:?}, not {state:?}")),
        };
        report.check(format!("key {line:?}"), outcome);
    }
    report.check("keys: counters", check_clean(&rig.stats()));
    Ok(())
}

/// Stop the writing after every single byte. The box must know what it knew before, or already the new.
fn half_written(folder: &Path, report: &mut Report) -> Result<(), String> {
    let mut cuts = 0;
    let (mut store, _) = Store::open(folder)?;
    for number in 1..=4 {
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
                let whole = bytes == text.len();
                let right = match number {
                    _ if whole => Some(new),
                    1 => None,
                    _ => Some(old),
                };
                if found != right {
                    report.check(
                        "half-written files",
                        Err(format!(
                            "save {number}, {bytes} bytes and {rest} zeros: {found:?}"
                        )),
                    );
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
    State {
        beat: (number % BEATS as u64) as u8,
        kit: (number % 4) as u8,
        playing: !number.is_multiple_of(3),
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
    report.check(
        "after the last cut: it plays that beat",
        Rig::new(state).listen(state),
    );
    Ok(())
}

fn unplugged(_: &Path, report: &mut Report) -> Result<(), String> {
    let name = "the cable out for a day, and in again";
    let state = sample(4);
    let mut rig = Rig::new(state);
    rig.turns(90.0);
    rig.bench.plug(false);
    // Nothing is rendered without a card, so a day takes no time.
    rig.turns(86_400.0);
    let state = rig.machine.press(Key::Next);
    let tries = rig.bench.card().tries;
    rig.bench.plug(true);
    rig.turns(1.5);
    report.check(name, rig.listen(state));
    report.check(
        "a day without a card: the log",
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
        .map(|text| format!("{text}, after {tries} tries")),
    );

    // A card that says nothing and only stops asking.
    rig.bench.card().playing = None;
    rig.turns(5.0);
    report.check(
        "a card that falls silent is opened again",
        rig.listen(state),
    );
    Ok(())
}

fn never_there(_: &Path, report: &mut Report) -> Result<(), String> {
    let bench = Bench::default();
    bench.plug(false);
    let mut rig = Rig::on(bench, State::default());
    rig.turns(30.0);
    let quiet = rig.log.len() == 1;
    rig.bench.plug(true);
    rig.turns(1.5);
    let heard = rig.listen(State::default());
    report.check(
        "switched on before the sound card is ready",
        if quiet {
            heard
        } else {
            Err(format!("the log: {:?}", rig.log))
        },
    );
    Ok(())
}

/// Play for hours. Every hit is compared as it comes, so that nothing is kept.
fn long_run(hours: f64, report: &mut Report) -> Result<(), String> {
    let name = format!("{hours} hours");
    // Six eighths at 133.7 beats a minute: no bar and no step is a round number of frames.
    let state = State {
        beat: BEATS as u8 - 1,
        kit: 1,
        playing: true,
    };
    let mut rig = Rig::new(state);
    // Some bars first, so that every queue and table has been used.
    rig.turns(20.0);
    let control = rig.machine.control().ok_or("there is no sound")?;
    let beat = Beat::of(state, |tick| control.map().frame_at(tick));
    let origin = rig.hits.first().ok_or("silence")?.frame;

    let bar = beat.bar as usize;
    let (mut early, mut late) = (vec![0.0f32; 2 * bar], vec![0.0f32; 2 * bar]);
    let blocks = (hours * 3600.0 * f64::from(RATE)) as u64 / BLOCK as u64;
    let bars = blocks * BLOCK as u64 / beat.bar;
    let last = origin + bars.saturating_sub(2) * beat.bar;
    let twentieth = origin + 20 * beat.bar;
    if twentieth < rig.blocks * BLOCK as u64 || last <= twentieth {
        return Err("too short to compare two bars".into());
    }

    let started = Instant::now();
    let watch = AllocWatch::start();
    let (mut count, mut wrong) = (0u64, None);
    while rig.blocks < blocks && wrong.is_none() {
        rig.hits.sort_unstable();
        for heard in rig.hits.drain(..) {
            let mut hit = beat.hit(count);
            hit.frame += origin;
            if heard != hit && wrong.is_none() {
                wrong = Some((count, heard, hit));
            }
            count += 1;
        }
        let from = rig.blocks * BLOCK as u64;
        rig.turn();
        copy(&rig.block, from, &mut early, twentieth);
        copy(&rig.block, from, &mut late, last);
    }
    let allocations = watch.check_none();
    let took = started.elapsed().as_secs_f64();

    let frames = rig.blocks * BLOCK as u64;
    let expected = (frames - origin) / beat.bar * beat.hits.len() as u64;
    report.check(
        format!("{name}: every hit on its frame"),
        match wrong {
            Some((n, heard, hit)) => Err(format!("hit {n} is {heard:?}, not {hit:?}")),
            None if count < expected => Err(format!("{count} hits, not {expected}")),
            None => Ok(format!("{count} hits in {frames} frames")),
        },
    );
    report.check(
        format!("{name}: the last bar sounds like the twentieth"),
        if peak(&early) > 0.1 {
            check_identical(&late, &early)
        } else {
            Err("the twentieth bar is silent".into())
        },
    );
    report.check(format!("{name}: memory"), allocations);
    report.check(format!("{name}: counters"), check_clean(&rig.stats()));
    report.note(
        format!("{name}: speed"),
        format!(
            "{took:.1} s, {:.0} times as fast as playing",
            hours * 3600.0 / took
        ),
    );
    Ok(())
}

/// Copy the part of a block that lies in the bar that begins on frame `start`. The block begins on frame `from`.
fn copy(block: &[f32], from: u64, bar: &mut [f32], start: u64) {
    let (begin, end) = (
        from.max(start),
        (from + BLOCK as u64).min(start + bar.len() as u64 / 2),
    );
    if begin < end {
        let part = |origin: u64| 2 * (begin - origin) as usize..2 * (end - origin) as usize;
        bar[part(start)].copy_from_slice(&block[part(from)]);
    }
}

fn check_clean(stats: &Stats) -> Outcome {
    let bad = stats.steals
        + stats.refused
        + stats.late_events
        + stats.late_changes
        + stats.overflowed
        + stats.waits
        + stats.log_dropped;
    if bad == 0 && stats.hits > 0 {
        Ok(format!("{} hits, none late, stolen or dropped", stats.hits))
    } else {
        Err(format!("{stats:?}"))
    }
}
