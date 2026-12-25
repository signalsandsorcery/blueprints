//! The self-test: takes with no audio device, on a simulated disk whose plug is pulled at every operation, and on the real
//! one with recorders that are really ended.
//!
//! What this blueprint proves and no other does is **sound that was called safe and is still there after the plug**. Every
//! frame that comes in is a sample that no other frame has, so a take that is right to the bit has each on its own place.
//! The deliberate break is a disk that says it has written and has not.

use std::ffi::OsString;
use std::fs;
use std::io::{self, BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::Duration;

use aethergate::{Direction, Event, Granted, IoTime, SampleFormat, runner::Runner};
use blueprint_testkit::{AllocWatch, Outcome, Report, check_noticed, check_same, made_up_input};
use scriptorium_record::sim::{Sim, SimFile};
use scriptorium_record::{
    ClaimError, Disk, Ended, FlushKind, Flushed, Found, Gap, GapCause, Origin, Storage,
    StorageFile, TakeOptions, recover,
};

use crate::capture::{Deck, capture};
use crate::take::{Take, look_back, options, origin, say};

const RATE: u32 = 48_000;
/// Frames in one call of the device.
const CALL: usize = 480;
/// The app writes after so many calls: every 50 ms.
const CALLS: u64 = 5;
const ORIGIN: Origin = Origin(*b"the self-test's!");
const TAKES: &str = "takes";
/// Set for the recorders that the self-test starts to end them: the folder of their take.
const VICTIM: &str = "UNBREAKABLE_RECORDER_VICTIM";

type Scenario = fn(&mut Report) -> Result<(), String>;

/// Run every scenario and return the report.
pub fn run() -> Report {
    if let Some(folder) = std::env::var_os(VICTIM) {
        // This is one of the recorders that the self-test starts itself.
        let error = victim(Path::new(&folder));
        eprintln!("{error:?}");
        std::process::exit(1);
    }
    let scenarios: [(&str, Scenario); 9] = [
        ("what came in", what_came_in),
        ("the plug", the_plug),
        ("a disk that lies", a_lying_disk),
        ("ended for real", ended_for_real),
        ("a full disk", a_full_disk),
        ("a slow disk", a_slow_disk),
        ("lost input", lost_input),
        ("the device goes away", device_gone),
        ("the made-up input", made_up_tone),
    ];
    let mut report = Report::new();
    for (name, scenario) in scenarios {
        if let Err(error) = scenario(&mut report) {
            report.check(name, Err(format!("could not run: {error}")));
        }
    }
    report
}

/// The sample of a frame on the left (0) or the right (1), in steps of 24 bits. It looks like chance.
fn sample(channel: usize, frame: u64) -> f32 {
    let mut x = (frame << 1 | channel as u64).wrapping_mul(0x9e37_79b9_7f4a_7c15);
    x = (x ^ (x >> 31)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
    ((x >> 41) as i32 - (1 << 22)) as f32 / (1 << 23) as f32
}

/// An input that is driven by hand, and the app behind it.
struct Rig {
    runner: Runner,
    deck: Deck,
    granted: Granted,
    /// The device's frame.
    at: u64,
}

impl Rig {
    fn new() -> Rig {
        let granted = Granted::new(
            made_up_input::granted(RATE).device,
            Direction::Input,
            RATE,
            CALL as u32,
            2,
            SampleFormat::F32,
        );
        let (process, deck) = capture();
        let runner = Runner::new(process, &granted, None);
        Rig {
            runner,
            deck,
            granted,
            at: 0,
        }
    }

    fn begin<S: Storage>(&mut self, disk: S, options: &TakeOptions) -> Result<Take<S>, String> {
        Take::begin(disk, options, &mut self.deck)
    }

    /// The device calls, after it has lost so many frames.
    fn call_after_losing(&mut self, lost: u64) {
        self.at += lost;
        let mut input = [0.0; 2 * CALL];
        for (n, frame) in input.as_chunks_mut::<2>().0.iter_mut().enumerate() {
            *frame = [0, 1].map(|channel| sample(channel, self.at + n as u64));
        }
        let time = IoTime::new(self.at, self.at * 1_000_000_000 / u64::from(RATE), 0);
        self.runner
            .run(CALL, &mut [], &input, time.after_losing(lost));
        self.at += CALL as u64;
    }

    fn call(&mut self) {
        self.call_after_losing(0);
    }

    /// Records so many calls, and writes as often as the app does. The highest number of frames that were called safe.
    fn go<S: Storage>(&mut self, take: &mut Take<S>, calls: u64) -> u64 {
        for n in 0..calls {
            self.call();
            if n % CALLS == 0 && take.work().is_some() {
                break;
            }
        }
        take.status().safe_frames
    }

    /// Stops, and waits for the report.
    fn stop<S: Storage>(
        &mut self,
        take: &mut Take<S>,
    ) -> Result<scriptorium_record::Report, String> {
        self.deck.stop();
        self.call();
        for _ in 0..1000 {
            if let Some(done) = take.work() {
                return done.map_err(|e| e.to_string());
            }
        }
        Err("the take does not come to an end".into())
    }
}

/// Whether a file holds what came in from the frame `from` on, with silence where `gaps` are.
fn check_sound(bytes: &[u8], frames: u64, from: u64, gaps: &[Gap]) -> Outcome {
    let file = scriptorium_codec::decode(bytes, 2).map_err(|e| format!("not a WAV: {e:?}"))?;
    if (file.frames as u64, file.channels) != (frames, 2) {
        let (has, wide) = (file.frames, file.channels);
        return Err(format!(
            "{has} frames of {wide} channels, and not {frames} of 2"
        ));
    }
    let silent = |at: u64| {
        gaps.iter()
            .any(|gap| (gap.at..gap.at + gap.frames).contains(&at))
    };
    for channel in 0..2 {
        for (at, is) in file.channel(channel).iter().enumerate() {
            let at = at as u64;
            let expected = if silent(at) {
                0.0
            } else {
                sample(channel, from + at)
            };
            if *is != expected {
                return Err(format!("frame {at} is {is} and not {expected}"));
            }
        }
    }
    Ok(format!("{frames} frames, bit for bit"))
}

/// A folder of its own on the real disk, gone at the end.
struct Folder(PathBuf);

impl Folder {
    fn new(name: &str) -> Result<Folder, String> {
        let name = format!("unbreakable-recorder-{}-{name}", std::process::id());
        let folder = Folder(std::env::temp_dir().join(name));
        fs::create_dir_all(&folder.0).map_err(|e| e.to_string())?;
        Ok(folder)
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

/// A take on the real disk is what came in, and a second one of the same name replaces nothing.
fn what_came_in(report: &mut Report) -> Result<(), String> {
    let folder = Folder::new("whole")?;
    let mut rig = Rig::new();
    let mut names = Vec::new();
    let mut whole = Ok(String::new());
    let mut allocations = Ok(String::new());
    for round in 0..2 {
        let options = options(&folder.0, "take", ORIGIN, &rig.granted);
        let mut take = rig.begin(Disk, &options)?;
        let from = rig.at;
        rig.go(&mut take, 300);
        if round == 1 {
            // The callback alone: ten calls, the last of which ends the take and lets go of it.
            let watch = AllocWatch::start();
            (0..9).for_each(|_| rig.call());
            rig.deck.stop();
            rig.call();
            allocations = watch.check_none();
        }
        let done = rig.stop(&mut take)?;
        let bytes = fs::read(&done.path).map_err(|e| e.to_string())?;
        whole = whole.and_then(|_| check_sound(&bytes, done.frames, from, &[]));
        names.push(
            done.path
                .file_name()
                .map(OsString::from)
                .unwrap_or_default(),
        );
        done.acknowledge(&Disk).map_err(|e| e.to_string())?;
    }
    report.check("what came in: a take on the real disk", whole);
    report.check(
        "what came in: a second take of the same name replaces nothing",
        check_same("names", &names, &["take.wav".into(), "take (2).wav".into()]),
    );
    report.check(
        "what came in: the audio callback asks for no memory",
        allocations,
    );
    Ok(())
}

/// What is left of a take after the plug, compared with what the recorder had said.
///
/// `safe`: the frames it had called safe. `came`: the frames that had come in.
fn check_left(disk: &Sim, safe: u64, came: u64) -> Result<u64, String> {
    let found = recover(disk, Path::new(TAKES), ORIGIN).map_err(|e| e.to_string())?;
    let kept = match &found[..] {
        [Found::Recovered(take) | Found::AlreadyFinished(take)] => {
            let bytes = disk.bytes(&take.path).ok_or("the file is not there")?;
            check_sound(&bytes, take.frames, 0, &take.gaps)?;
            take.frames
        }
        // The plug came while the files were being made, before there was any sound.
        [] | [Found::Empty(_)] => 0,
        [Found::NotUnderstood { path, .. }] if came == 0 && is_log(path) => 0,
        other => return Err(format!("found {other:?}")),
    };
    if kept < safe {
        return Err(format!(
            "{safe} frames were called safe, and {kept} are left"
        ));
    }
    if kept > came {
        return Err(format!("{came} frames came in, and {kept} are there"));
    }
    Ok(kept)
}

/// The small file beside the sound.
fn is_log(path: &Path) -> bool {
    path.extension().is_some_and(|ending| ending == "wavlog")
}

/// A take of four seconds. The plug is pulled at every operation of the disk, and what was not flushed is lost, kept, or
/// torn by chance.
fn the_plug(report: &mut Report) -> Result<(), String> {
    /// Calls: four seconds.
    const LONG: u64 = 400;
    let record = |disk: &Sim| -> Result<(u64, u64), String> {
        let mut rig = Rig::new();
        let options = options(Path::new(TAKES), "take", ORIGIN, &rig.granted);
        let Ok(mut take) = rig.begin(disk.clone(), &options) else {
            return Ok((0, 0)); // The plug came while the files were being made.
        };
        rig.go(&mut take, LONG);
        let _ = rig.stop(&mut take);
        Ok((take.status().safe_frames, rig.at))
    };
    let whole = Sim::default();
    record(&whole)?;
    let operations = whole.ops();

    let (mut cuts, mut outcome) = (0, Ok(()));
    let mut chance = 1_u64;
    'all: for operation in 1..=operations {
        let disk = Sim::default();
        disk.stop_at(operation);
        let (safe, came) = record(&disk)?;
        let pending = disk.pending();
        let mut left = vec![
            disk.killed(),
            disk.cut(|_| None),
            disk.cut(|_| Some(usize::MAX)),
        ];
        for _ in 0..5 {
            left.push(disk.cut(|n| {
                chance ^= chance << 13;
                chance ^= chance >> 7;
                chance ^= chance << 17;
                match chance % 3 {
                    0 => None,
                    1 => Some(usize::MAX),
                    _ => Some(chance as usize % pending[n].max(1)),
                }
            }));
        }
        for disk in left {
            cuts += 1;
            if let Err(why) = check_left(&disk, safe, came) {
                outcome = Err(format!("at operation {operation} of {operations}: {why}"));
                break 'all;
            }
        }
    }
    report.check(
        "the plug: at every operation of the disk, all that was called safe is there, bit for bit",
        outcome.map(|()| format!("{operations} operations, {cuts} pulled plugs")),
    );

    // How far the safe part is behind, looked at with every call.
    let disk = Sim::default();
    let mut rig = Rig::new();
    let options = options(Path::new(TAKES), "take", ORIGIN, &rig.granted);
    let mut take = rig.begin(disk, &options)?;
    let mut behind = 0;
    for _ in 0..LONG / CALLS {
        rig.go(&mut take, CALLS);
        behind = behind.max(rig.at - take.status().safe_frames);
    }
    let seconds = behind as f64 / f64::from(RATE);
    report.check(
        "the plug: at no moment is more than a second at risk",
        if seconds <= 1.0 {
            Ok(format!("{seconds:.2} s at most"))
        } else {
            Err(format!("{seconds:.2} s"))
        },
    );
    Ok(())
}

/// A disk that says it has written, and has not.
#[derive(Clone, Default)]
struct Liar(Sim);

struct LiarFile(SimFile);

impl Storage for Liar {
    type File = LiarFile;

    fn create(&self, path: &Path) -> io::Result<LiarFile> {
        self.0.create(path).map(LiarFile)
    }
    fn claim(&self, path: &Path, without_lock: bool) -> Result<LiarFile, ClaimError> {
        self.0.claim(path, without_lock).map(LiarFile)
    }
    fn list(&self, folder: &Path) -> io::Result<Vec<OsString>> {
        self.0.list(folder)
    }
    fn open_read(&self, path: &Path) -> io::Result<LiarFile> {
        self.0.open_read(path).map(LiarFile)
    }
    fn publish(&self, file: &mut LiarFile, from: &Path, to: &Path) -> io::Result<()> {
        self.0.publish(&mut file.0, from, to)
    }
    fn flush_folder(&self, folder: &Path) -> io::Result<()> {
        self.0.flush_folder(folder)
    }
    fn remove(&self, file: LiarFile, path: &Path) -> io::Result<()> {
        self.0.remove(file.0, path)
    }
    fn free_space(&self, folder: &Path) -> io::Result<Option<u64>> {
        self.0.free_space(folder)
    }
    fn is_local(&self, folder: &Path) -> io::Result<bool> {
        self.0.is_local(folder)
    }
}

impl StorageFile for LiarFile {
    fn write_at(&mut self, offset: u64, bytes: &[u8]) -> io::Result<usize> {
        self.0.write_at(offset, bytes)
    }
    fn read_at(&mut self, offset: u64, out: &mut [u8]) -> io::Result<usize> {
        self.0.read_at(offset, out)
    }
    fn len(&mut self) -> io::Result<u64> {
        self.0.len()
    }
    fn flush(&mut self, _: FlushKind) -> io::Result<Flushed> {
        Ok(Flushed::AsAsked)
    }
    fn reserve(&mut self, end: u64) -> io::Result<bool> {
        self.0.reserve(end)
    }
    fn set_len(&mut self, len: u64) -> io::Result<()> {
        self.0.set_len(len)
    }
}

/// The deliberate break: the check has to see that what was called safe is gone.
fn a_lying_disk(report: &mut Report) -> Result<(), String> {
    let disk = Liar::default();
    let mut rig = Rig::new();
    let options = options(Path::new(TAKES), "take", ORIGIN, &rig.granted);
    let mut take = rig.begin(disk.clone(), &options)?;
    let safe = rig.go(&mut take, 400);
    let left = check_left(&disk.0.cut(|_| None), safe, rig.at);
    report.check(
        "a disk that lies: the check sees that safe sound is gone",
        check_noticed(left.map(|frames| format!("{frames} frames"))),
    );
    Ok(())
}

/// One of the recorders that get ended: it records for ever, and says what is safe.
fn victim(folder: &Path) -> Result<(), String> {
    let mut rig = Rig::new();
    let options = options(folder, "take", ORIGIN, &rig.granted);
    let mut take = rig.begin(Disk, &options)?;
    loop {
        let safe = rig.go(&mut take, CALLS);
        println!("{safe}");
        let _ = io::stdout().flush();
        // A second of sound takes a tenth of one.
        std::thread::sleep(Duration::from_millis(5));
    }
}

/// Every copy that the self-test starts comes from here. The word `--self-test` keeps it from the app's own way, and
/// [`VICTIM`] makes it one of the recorders that get ended.
fn copy_of_this_program(program: &Path, folder: &Path) -> Command {
    let mut copy = Command::new(program);
    copy.arg("--self-test").env(VICTIM, folder);
    copy.stdin(Stdio::null()).stdout(Stdio::piped());
    copy
}

/// Recorders of their own on the real disk, ended while they write. The next start finishes their takes.
fn ended_for_real(report: &mut Report) -> Result<(), String> {
    const TIMES: usize = 8;
    let program = std::env::current_exe().map_err(|e| e.to_string())?;
    let mut shortest = u64::MAX;
    let mut outcome = Ok(());
    let mut words = Vec::new();
    for time in 0..TIMES {
        let folder = Folder::new(&format!("ended-{time}"))?;
        let mut recorder = copy_of_this_program(&program, &folder.0)
            .spawn()
            .map_err(|e| format!("could not start a recorder: {e}"))?;
        let output = recorder.stdout.take().ok_or("a recorder without a mouth")?;
        let mut said = BufReader::new(output)
            .lines()
            .map_while(Result::ok)
            .filter_map(|line| line.parse::<u64>().ok());
        let early = said.find(|safe| *safe > 0).ok_or("nothing was ever safe")?;
        let then = said.nth(7 * time).unwrap_or(early);
        recorder.kill().map_err(|e| e.to_string())?;
        recorder.wait().map_err(|e| e.to_string())?;
        // What it said after that and before its end counts too.
        let safe = said.last().unwrap_or(then);

        let found = recover(&Disk, &folder.0, ORIGIN).map_err(|e| e.to_string())?;
        let [Found::Recovered(take)] = &found[..] else {
            outcome = Err(format!("found {found:?}"));
            break;
        };
        let bytes = fs::read(&take.path).map_err(|e| e.to_string())?;
        if let Err(why) = check_sound(&bytes, take.frames, 0, &[]) {
            outcome = Err(why);
        }
        if take.frames < safe || take.ended != Ended::Interrupted {
            let (kept, ended) = (take.frames, take.ended);
            outcome = Err(format!(
                "{safe} were safe, {kept} are left, and it ended by {ended:?}"
            ));
        }
        shortest = shortest.min(take.frames);
        // Said once: the next look finds the report again, and the one after it nothing.
        for _ in 0..2 {
            words.push(look_back(&Disk, &folder.0, ORIGIN).map_err(|e| e.to_string())?);
        }
    }
    report.check(
        "ended for real: what was called safe is there, bit for bit",
        outcome.map(|()| {
            let seconds = shortest as f64 / f64::from(RATE);
            format!("{TIMES} recorders on the real disk, the shortest take has {seconds:.1} s")
        }),
    );
    let told = |lines: &[Vec<String>]| {
        lines.as_chunks::<2>().0.iter().all(|[first, then]| {
            first.len() == 1 && first[0].contains("it was cut off") && then.is_empty()
        })
    };
    report.check(
        "ended for real: the next start says it once",
        if told(&words) {
            Ok(words.first().map_or(String::new(), |lines| {
                let line = lines.first().map_or("", String::as_str);
                line.rsplit(['/', '\\']).next().unwrap_or(line).into()
            }))
        } else {
            Err(format!("{words:?}"))
        },
    );
    Ok(())
}

/// The disk is full after about two seconds. The take ends by itself, and it is a whole file.
fn a_full_disk(report: &mut Report) -> Result<(), String> {
    let disk = Sim::default();
    disk.set_capacity(2 * 6 * RATE as usize);
    let mut rig = Rig::new();
    let options = options(Path::new(TAKES), "take", ORIGIN, &rig.granted);
    let mut take = rig.begin(disk.clone(), &options)?;
    rig.go(&mut take, 600);
    let done = rig.stop(&mut take)?;
    let bytes = disk.bytes(&done.path).ok_or("the file is not there")?;
    let sound = check_sound(&bytes, done.frames, 0, &[]);
    let words = say(&done);
    report.check(
        "a full disk: the take ends, is whole, and says so",
        sound.and_then(|sound| {
            let seconds = done.frames as f64 / f64::from(RATE);
            let long = (1.0..2.0).contains(&seconds);
            if long && done.ended == Ended::DiskFull && words.contains("THE DISK IS FULL") {
                Ok(format!("{seconds:.2} s: {sound}"))
            } else {
                Err(format!("{seconds:.2} s: {words}"))
            }
        }),
    );
    Ok(())
}

/// The disk hangs. Nine seconds are waited out, and of fourteen what is lost is silence in its place.
fn a_slow_disk(report: &mut Report) -> Result<(), String> {
    for (seconds, lost) in [(9_u64, false), (14, true)] {
        let disk = Sim::default();
        let mut rig = Rig::new();
        let options = options(Path::new(TAKES), "take", ORIGIN, &rig.granted);
        let mut take = rig.begin(disk.clone(), &options)?;
        rig.go(&mut take, 100);
        for _ in 0..seconds * u64::from(RATE) / CALL as u64 {
            rig.call(); // and nobody writes
        }
        rig.go(&mut take, 100);
        let came = rig.at;
        let done = rig.stop(&mut take)?;
        let bytes = disk.bytes(&done.path).ok_or("the file is not there")?;
        let missing: u64 = done.gaps.iter().map(|gap| gap.frames).sum();
        let sound = check_sound(&bytes, came, 0, &done.gaps);
        let named = done.gaps.iter().all(|gap| gap.cause == GapCause::Overflow);
        let expected = if lost {
            named && done.gaps.len() == 1 && missing > 3 * u64::from(RATE)
        } else {
            missing == 0
        };
        report.check(
            if lost {
                "a slow disk: hanging for 14 s, what is lost is silence, and the rest on its frame"
            } else {
                "a slow disk: hanging for 9 s, nothing is lost"
            },
            sound.and_then(|sound| {
                if expected {
                    Ok(format!("{sound}; {missing} missing"))
                } else {
                    Err(format!("{:?}", done.gaps))
                }
            }),
        );
    }
    Ok(())
}

/// The device loses some frames, twice. The take has silence there, and what follows is on its frame.
fn lost_input(report: &mut Report) -> Result<(), String> {
    let disk = Sim::default();
    let mut rig = Rig::new();
    let options = options(Path::new(TAKES), "take", ORIGIN, &rig.granted);
    let mut take = rig.begin(disk.clone(), &options)?;
    let mut expected = Vec::new();
    for frames in [1_u64, 4_800] {
        rig.go(&mut take, 50);
        expected.push(Gap {
            at: rig.at,
            frames,
            cause: GapCause::Device,
        });
        rig.call_after_losing(frames);
    }
    rig.go(&mut take, 50);
    let came = rig.at;
    let done = rig.stop(&mut take)?;
    let bytes = disk.bytes(&done.path).ok_or("the file is not there")?;
    report.check(
        "lost input: each gap is named, with its place and length",
        check_same("gaps", &done.gaps, &expected),
    );
    report.check(
        "lost input: it is silence, and what follows is on its frame",
        check_sound(&bytes, came, 0, &expected),
    );
    Ok(())
}

/// The device goes away. The callback is not called any more, and the take is finished all the same.
fn device_gone(report: &mut Report) -> Result<(), String> {
    let disk = Sim::default();
    let mut rig = Rig::new();
    let options = options(Path::new(TAKES), "take", ORIGIN, &rig.granted);
    let mut take = rig.begin(disk.clone(), &options)?;
    rig.go(&mut take, 100);
    let came = rig.at;
    let device = rig.granted.device.clone();
    rig.runner.control().break_grant(Event::Lost(device));
    rig.call(); // The runner lets nothing through.
    take.device_gone();
    let done = (0..1000).find_map(|_| take.work());
    let done = done.ok_or("the take does not come to an end")?;
    let done = done.map_err(|e| e.to_string())?;
    let bytes = disk.bytes(&done.path).ok_or("the file is not there")?;
    report.check(
        "the device goes away: the take is whole",
        check_sound(&bytes, came, 0, &[]),
    );
    report.check(
        "the device goes away: and says so",
        if say(&done).ends_with("; the device went away") {
            Ok(say(&done))
        } else {
            Err(say(&done))
        },
    );
    Ok(())
}

/// The app as it is, with the made-up input and the real disk, for a second and a half.
fn made_up_tone(report: &mut Report) -> Result<(), String> {
    let folder = Folder::new("simulated")?;
    let origin = origin(&folder.0.join("number")).map_err(|e| e.to_string())?;
    let (process, mut deck) = capture();
    let stream = made_up_input::open(process, RATE).map_err(|e| e.to_string())?;
    let options = options(&folder.0, "take", origin, stream.granted());
    let mut take = Take::begin(Disk, &options, &mut deck)?;
    for _ in 0..30 {
        std::thread::sleep(Duration::from_millis(50));
        take.work();
    }
    let peak = deck.peak();
    deck.stop();
    let done = (0..100).find_map(|_| {
        std::thread::sleep(Duration::from_millis(20));
        take.work()
    });
    stream.close();
    let done = done.ok_or("the take does not come to an end")?;
    let done = done.map_err(|e| e.to_string())?;
    let bytes = fs::read(&done.path).map_err(|e| e.to_string())?;
    let file = scriptorium_codec::decode(&bytes, 2).map_err(|e| format!("{e:?}"))?;
    // Where the take began on the device depends on when it was handed over: look for it.
    let near = |from: u64| {
        (0..2).all(|channel| {
            let sound = file.channel(channel).iter().zip(from..);
            sound
                .take(4_800)
                .all(|(is, at)| (is - made_up_input::sample(channel, at, RATE)).abs() < 1e-6)
        })
    };
    let from = (0..u64::from(RATE)).step_by(480).find(|from| near(*from));
    let whole = from.is_some_and(|from| {
        let sound = file.channel(1).iter().zip(from..);
        sound
            .into_iter()
            .all(|(is, at)| (is - made_up_input::sample(1, at, RATE)).abs() < 1e-6)
    });
    let seconds = file.frames as f64 / f64::from(RATE);
    report.check(
        "the made-up input: the tone is on the disk, from the first frame to the last",
        if whole && done.gaps.is_empty() && seconds > 0.5 && peak > 0.01 {
            Ok(format!("{seconds:.1} s, highest level {peak:.2}"))
        } else {
            Err(format!("{seconds:.1} s from {from:?}, {:?}", done.gaps))
        },
    );
    Ok(())
}
