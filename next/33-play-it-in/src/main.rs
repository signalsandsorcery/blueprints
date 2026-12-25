//! The terminal app of blueprint 33: key strokes with their times in, notes out. See `--help`.
//!
//! It opens no device. A made-up clock stands for the device's: the block that begins with a frame is asked for that
//! many frames after the start, and it is heard a fixed wait later. So the same strokes give the same notes at every
//! run, whatever the wait and the size of the calls.

use std::io::Write;
use std::process::ExitCode;

use aethergate::align::StreamFacts;
use aethergate::runner::Runner;
use aethergate::{DeviceId, Direction, Granted, IoTime, SampleFormat};
use blueprint_testkit::as_callback;
use orrery_time::{MeterChange, TempoChange, TempoMap};
use play_it_in::engine::{self, Control, TEMPOS};
use play_it_in::midi;
use play_it_in::phrase::{Document, Ends, Grid, MOST_NOTES, Note, ROUND, Ticks};
use play_it_in::selftest;
use scriptorium_codec::encode_wav;

/// Every allocation goes through `runecraft-rt`'s guarded allocator. If an audio callback ever allocates or frees,
/// the program stops at once and says so.
#[global_allocator]
static GUARD: runecraft_rt::alloc_guard::GuardedAlloc = runecraft_rt::alloc_guard::GuardedAlloc;

const HELP: &str = "\
play-it-in: blueprint 33, play notes in and tighten their timing

USAGE
  play-it-in --keys strokes.txt             say where each stroke lies in the four bars
  play-it-in --keys strokes.txt --tighten 100 --save phrase.mid --wav phrase.wav
  play-it-in --self-test                    prove it with no audio device and no hand

THE STROKES
  A text file with one stroke a line: the second the key went down, the second it came up, the key (60 is
  middle C), and how hard it was struck (1 to 127; 100 if left out). The seconds count from the moment the
  first click of the four bars is heard. The four bars go round: a stroke after their end lies in the next
  round. A line that begins with # is a remark.

OPTIONS
  --tempo <bpm>     quarter notes a minute, 40 to 240 (default 100)
  --tighten <%>     how far every note is moved to its line: 0 is the hand (default), 100 is on the line
  --lines <which>   the lines: 4, 8, 16 or 32 for quarters to 32nds, and 8t or 16t for triplets (default 16)
  --swing <%>       where the second of every two lines lies between its neighbours, 50 to 75 (default 50)
  --ends <which>    length: a moved note keeps its length (default). end: it keeps its end
  --wait <ms>       how long the made-up device takes from a call to the loudspeaker, 0 to 500 (default 20)
  --offset <ms>     take every stroke this much earlier, for what a device does not say, up to 1000 either way
  --save <file>     write the notes that sound as a MIDI file
  --wav <file>      write two rounds as sound, 24 bits: the beat and the notes
  --replace         write over a file that is there already
  --self-test       run the self-test and leave with 0 if every check passed
  --help            this text";

const RATE: u32 = 48_000;
/// Frames in a call of the made-up device.
const PERIOD: usize = 128;
/// The made-up clock's time at the first call, in nanoseconds.
const T0: u64 = 1_000_000_000;

/// A key that went down and up, in seconds after the first click was heard.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Stroke {
    down: f64,
    up: f64,
    key: u8,
    velocity: u8,
}

#[derive(Clone, Debug, PartialEq)]
struct Args {
    keys: Option<String>,
    tempo: u32,
    tighten: f64,
    grid: Grid,
    ends: Ends,
    wait_ms: f64,
    offset_ms: f64,
    save: Option<String>,
    wav: Option<String>,
    self_test: bool,
    replace: bool,
    help: bool,
}

/// The text for a sentence: only its beginning if it is long, and with nothing in it that moves a terminal's cursor.
fn shown(text: &str) -> String {
    const LETTERS: usize = 60;
    let start: String = text.chars().take(LETTERS).collect();
    let more = if start.len() < text.len() { "…" } else { "" };
    format!("{}{more}", start.escape_debug())
}

fn number(text: &str) -> Result<f64, String> {
    let value: f64 = text
        .parse()
        .map_err(|_| format!("{} is not a number", shown(text)))?;
    if value.is_finite() {
        Ok(value)
    } else {
        Err(format!("{} is not a number", shown(text)))
    }
}

fn parse_args(mut args: impl Iterator<Item = String>) -> Result<Args, String> {
    let mut out = Args {
        keys: None,
        tempo: 100,
        tighten: 0.0,
        grid: Grid::SIXTEENTHS,
        ends: Ends::Length,
        wait_ms: 20.0,
        offset_ms: 0.0,
        save: None,
        wav: None,
        self_test: false,
        replace: false,
        help: false,
    };
    while let Some(arg) = args.next() {
        let mut value = || args.next().ok_or(format!("{arg} needs a value"));
        match arg.as_str() {
            "--keys" => out.keys = Some(value()?),
            "--tempo" => {
                let tempo = number(&value()?)?;
                if tempo.fract() != 0.0
                    || !(f64::from(TEMPOS.0)..=f64::from(TEMPOS.1)).contains(&tempo)
                {
                    return Err(format!(
                        "--tempo is a whole number from {} to {}",
                        TEMPOS.0, TEMPOS.1
                    ));
                }
                out.tempo = tempo as u32;
            }
            "--tighten" => out.tighten = number(&value()?)?,
            "--lines" => {
                let which = value()?;
                let (note, triplets) = match which.strip_suffix('t') {
                    Some(note) => (note, true),
                    None => (which.as_str(), false),
                };
                out.grid = Grid {
                    note: note.parse().unwrap_or(0),
                    triplets,
                    ..out.grid
                };
                if out.grid.lines().is_none() {
                    return Err(format!(
                        "no lines {which}; there are 4, 8, 16 and 32, and each with a t for triplets"
                    ));
                }
            }
            "--swing" => {
                out.grid.swing = (number(&value()?)? * 10.0).round().clamp(0.0, 1_000.0) as u16
            }
            "--ends" => {
                out.ends = match value()?.as_str() {
                    "length" => Ends::Length,
                    "end" => Ends::End,
                    other => return Err(format!("no --ends {other}; there are length and end")),
                }
            }
            "--wait" => out.wait_ms = number(&value()?)?,
            "--offset" => out.offset_ms = number(&value()?)?,
            "--save" => out.save = Some(value()?),
            "--wav" => out.wav = Some(value()?),
            "--self-test" => out.self_test = true,
            "--replace" => out.replace = true,
            "--help" | "-h" => out.help = true,
            other => return Err(format!("unknown option {other}; see --help")),
        }
    }
    if !(0.0..=100.0).contains(&out.tighten) {
        return Err("--tighten is from 0 to 100".into());
    }
    if !(500..=750).contains(&out.grid.swing) {
        return Err("--swing is from 50 to 75".into());
    }
    if !(0.0..=500.0).contains(&out.wait_ms) {
        return Err("--wait is in milliseconds, from 0 to 500".into());
    }
    if out.offset_ms.abs() > 1_000.0 {
        return Err("--offset is in milliseconds, up to 1000 either way".into());
    }
    Ok(out)
}

/// The largest file of strokes that is opened, in bytes. As many strokes as there may be need far less.
const LARGEST: u64 = 1 << 20;

fn read_strokes(path: &str) -> Result<Vec<Stroke>, String> {
    let problem = |e: std::io::Error| format!("could not read {path}: {e}");
    // Before it is read: no memory is taken for a file that is refused anyway.
    let size = std::fs::metadata(path).map_err(problem)?.len();
    if size > LARGEST {
        return Err(format!(
            "{path} has {size} bytes, and the most is {LARGEST}"
        ));
    }
    strokes(&std::fs::read_to_string(path).map_err(problem)?)
}

/// The strokes of a text: one a line.
fn strokes(text: &str) -> Result<Vec<Stroke>, String> {
    let mut all = Vec::new();
    for (number_of, line) in (1..).zip(text.lines()) {
        let words: Vec<&str> = line.split_whitespace().collect();
        if words.is_empty() || words[0].starts_with('#') {
            continue;
        }
        let wrong = |why: &str| format!("line {number_of}: {why}: {}", shown(line));
        if !(3..=4).contains(&words.len()) {
            return Err(wrong(
                "a stroke is the second down, the second up, the key, and how hard if you like",
            ));
        }
        let (down, up) = (
            number(words[0]).map_err(|e| wrong(&e))?,
            number(words[1]).map_err(|e| wrong(&e))?,
        );
        let whole = |word: &str, most: u8| word.parse::<u8>().ok().filter(|value| *value <= most);
        let key = whole(words[2], 127).ok_or(wrong("a key is from 0 to 127"))?;
        let velocity = match words.get(3) {
            Some(word) => whole(word, 127)
                .filter(|v| *v > 0)
                .ok_or(wrong("how hard is from 1 to 127"))?,
            None => 100,
        };
        if down < 0.0 || up <= down || up > 3_600.0 {
            return Err(wrong(
                "a key comes up after it went down, and both within an hour from 0",
            ));
        }
        // A key goes down once at a time, as on a keyboard.
        if all
            .iter()
            .any(|before: &Stroke| before.key == key && down < before.up && before.down < up)
        {
            return Err(wrong("this key is still down from a stroke before"));
        }
        if all.len() == MOST_NOTES {
            return Err(format!(
                "line {number_of}: there are more than {MOST_NOTES} strokes"
            ));
        }
        all.push(Stroke {
            down,
            up,
            key,
            velocity,
        });
    }
    Ok(all)
}

/// The engine and its made-up device.
struct Session {
    runner: Runner,
    control: Control,
    wait: u64,
    now: u64,
    buf: Vec<f32>,
    /// Both sides of what was played, while it is kept.
    kept: Option<(Vec<f32>, Vec<f32>)>,
}

impl Session {
    fn new(tempo: u32, wait_ms: f64, offset_ms: f64) -> Result<Session, String> {
        let wait = (wait_ms * f64::from(RATE) / 1_000.0).round() as u64;
        let mut granted = Granted::new(
            DeviceId("no device".into()),
            Direction::Output,
            RATE,
            PERIOD as u32,
            2,
            SampleFormat::F32,
        );
        granted.latency.output_queue_frames = Some(wait as u32);
        let (process, arrives) = engine::deferred(false);
        let runner = Runner::new(process, &granted, None);
        let mut control = arrives
            .try_recv()
            .map_err(|_| "the engine was not prepared".to_string())??;
        control.set_tempo(tempo)?;
        // What the device says about its wait. On a real device, read it from the running stream.
        control.facts(StreamFacts::output(&granted));
        control.offset(offset_ms);
        Ok(Session {
            runner,
            control,
            wait,
            now: 0,
            buf: vec![0.0; 2 * PERIOD],
            kept: None,
        })
    }

    /// When the block that begins with a frame is asked for, in nanoseconds.
    fn called(&self, frame: u64) -> u64 {
        T0 + frame * 62_500 / 3
    }

    /// When a frame is heard.
    fn heard(&self, frame: u64) -> u64 {
        self.called(frame + self.wait)
    }

    /// Calls until the clock shows a moment.
    fn until(&mut self, ns: u64) -> Result<(), String> {
        while self.called(self.now) < ns {
            self.control.pump()?;
            let time = IoTime::new(self.now, self.called(self.now), 0);
            let (runner, buf) = (&mut self.runner, &mut self.buf);
            as_callback(|| runner.run(PERIOD, buf, &[], time));
            if let Some((left, right)) = &mut self.kept {
                left.extend(self.buf.iter().step_by(2));
                right.extend(self.buf.iter().skip(1).step_by(2));
            }
            self.now += PERIOD as u64;
        }
        Ok(())
    }
}

/// Play the strokes in. Returns the session and the phrase that came of it.
fn play_in(args: &Args, strokes: &[Stroke]) -> Result<(Session, Document), String> {
    let mut session = Session::new(args.tempo, args.wait_ms, args.offset_ms)?;
    let mut document = Document::new();
    let began = session.control.play()?;
    // The moment the first click is heard: the strokes count from there.
    let zero = session.heard(began);
    let at = |seconds: f64| zero + (seconds * 1e9).round() as u64;
    let mut moments: Vec<(u64, bool, &Stroke)> = Vec::with_capacity(2 * strokes.len());
    for stroke in strokes {
        moments.push((at(stroke.down), true, stroke));
        moments.push((at(stroke.up), false, stroke));
    }
    // By time, and a key that comes up at a moment comes up before another goes down.
    moments.sort_by_key(|(ns, down, _)| (*ns, *down));
    for (ns, down, stroke) in moments {
        session.until(ns)?;
        if down {
            if !session.control.press(stroke.key, stroke.velocity, ns) {
                return Err(format!("too many keys at once at {} s", stroke.down));
            }
        } else if let Some(played) = session.control.let_go(stroke.key, ns) {
            document
                .played(played.start, played.length, played.key, played.velocity)
                .ok_or("there are too many notes")?;
        }
    }
    document.grid(args.grid);
    document.ends(args.ends);
    document.tighten((args.tighten * 10.0).round() as u16);
    Ok((session, document))
}

/// A tick as a person reads it: bar, beat and hundredths of a beat, each from 1.
fn place(bars: &TempoMap, tick: Ticks) -> String {
    let position = bars.position_at(tick);
    let hundredths = u64::from(position.tick) * 100 / orrery_time::PPQ as u64;
    format!("{}.{}.{hundredths:02}", position.bar + 1, position.beat + 1)
}

fn describe(args: &Args, document: &Document, strokes: usize) -> Result<Vec<Note>, String> {
    let bars = TempoMap::new(
        RATE,
        &[TempoChange::new(0, args.tempo * 1_000)],
        &[MeterChange::new(0, 4, 4)],
    )
    .map_err(|e| format!("{e:?}"))?;
    let (played, view) = (&document.phrase().played, document.view());
    println!(
        "four bars at {} beats a minute; {strokes} strokes, {} notes played, {} sound",
        args.tempo,
        played.len(),
        view.len()
    );
    println!(
        "a place is bar.beat.hundredths of a beat; tighten {} %",
        args.tighten
    );
    println!("key  played   sounds   beats long");
    for note in played {
        let sounds = view.iter().find(|n| n.id == note.id);
        println!(
            "{:>3}  {}  {}  {}",
            note.key,
            place(&bars, note.start),
            sounds.map_or("with the note before".into(), |n| place(&bars, n.start)),
            sounds.map_or(String::new(), |n| format!(
                "{:.2}",
                n.length as f64 / orrery_time::PPQ as f64
            )),
        );
    }
    Ok(view)
}

/// Two rounds as sound: the beat and the notes that sound.
fn sound(session: &mut Session, view: &[Note]) -> Result<(Vec<f32>, Vec<f32>), String> {
    session.control.stop()?;
    session.control.apply(view)?;
    session.until(session.called(session.now + u64::from(RATE)))?;
    let from = session.now;
    session.kept = Some((Vec::new(), Vec::new()));
    let began = session.control.play()?;
    let frames = 2 * session.control.frame_of(ROUND) + u64::from(RATE) / 2;
    session.until(session.called(began + frames))?;
    let (left, right) = session.kept.take().unwrap_or_default();
    let wanted = (began - from) as usize..(began - from + frames) as usize;
    Ok((left[wanted.clone()].to_vec(), right[wanted].to_vec()))
}

fn run(args: &Args) -> Result<(), String> {
    if args.help {
        println!("{HELP}");
        return Ok(());
    }
    if args.self_test {
        let report = selftest::run();
        print!("{}", report.render());
        return if report.passed() {
            Ok(())
        } else {
            Err("the self-test failed".into())
        };
    }
    let Some(path) = &args.keys else {
        return Err("give the strokes with --keys, or see --help".into());
    };
    let strokes = read_strokes(path)?;
    let (mut session, document) = play_in(args, &strokes)?;
    let view = describe(args, &document, strokes.len())?;
    if let Some(path) = &args.save {
        let bytes = midi::save(&view, args.tempo).ok_or("these notes cannot be written")?;
        blueprint_testkit::save(path, args.replace, |file| file.write_all(&bytes))?;
        println!("{path}: the notes that sound, as a MIDI file");
    }
    if let Some(path) = &args.wav {
        let (left, right) = sound(&mut session, &view)?;
        let bytes = encode_wav(&[&left, &right], RATE, scriptorium_codec::SampleFormat::I24)
            .map_err(|e| format!("could not encode the WAV: {e:?}"))?;
        blueprint_testkit::save(path, args.replace, |file| file.write_all(&bytes))?;
        println!(
            "{path}: two rounds, the beat and the notes, {:.1} s",
            left.len() as f64 / f64::from(RATE)
        );
    }
    let trouble = session.control.stats().trouble;
    if trouble > 0 {
        return Err(format!(
            "{trouble} notes were late or refused: this should not happen"
        ));
    }
    Ok(())
}

fn main() -> ExitCode {
    let done = blueprint_testkit::args()
        .and_then(parse_args)
        .and_then(|args| run(&args));
    match done {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("{error}");
            ExitCode::FAILURE
        }
    }
}

#[cfg(test)]
mod tests {
    use orrery_time::PPQ;

    use super::*;

    fn args(line: &str) -> Result<Args, String> {
        parse_args(line.split_whitespace().map(str::to_string))
    }

    #[test]
    fn options_are_read() {
        let a = args("--keys in.txt --tempo 120 --tighten 50 --lines 8t --swing 66.7 --ends end --wait 5 --offset -3 --save out.mid --wav out.wav").unwrap();
        assert_eq!(
            (a.keys.as_deref(), a.tempo, a.tighten),
            (Some("in.txt"), 120, 50.0)
        );
        assert_eq!(
            a.grid,
            Grid {
                note: 8,
                triplets: true,
                swing: 667
            }
        );
        assert_eq!((a.ends, a.wait_ms, a.offset_ms), (Ends::End, 5.0, -3.0));
        assert_eq!(
            (a.save.as_deref(), a.wav.as_deref()),
            (Some("out.mid"), Some("out.wav"))
        );
        assert!(args("--self-test").unwrap().self_test && args("-h").unwrap().help);
        assert_eq!(args("").unwrap().grid, Grid::SIXTEENTHS);
    }

    #[test]
    fn what_cannot_be_is_refused_in_words() {
        for (line, words) in [
            ("--keys", "--keys needs a value"),
            ("--tempo 39", "--tempo is a whole number from 40 to 240"),
            ("--tempo 99.5", "--tempo is a whole number from 40 to 240"),
            ("--tighten 101", "--tighten is from 0 to 100"),
            ("--tighten much", "much is not a number"),
            ("--tighten nan", "nan is not a number"),
            (
                "--lines 5",
                "no lines 5; there are 4, 8, 16 and 32, and each with a t for triplets",
            ),
            ("--swing 80", "--swing is from 50 to 75"),
            ("--ends both", "no --ends both; there are length and end"),
            ("--wait 501", "--wait is in milliseconds, from 0 to 500"),
            (
                "--offset 1000.5",
                "--offset is in milliseconds, up to 1000 either way",
            ),
            ("--loud", "unknown option --loud; see --help"),
        ] {
            assert_eq!(args(line).unwrap_err(), words, "{line}");
        }
        assert_eq!(
            run(&args("").unwrap()).unwrap_err(),
            "give the strokes with --keys, or see --help"
        );
        assert!(
            run(&args("--keys no-such-file.txt").unwrap())
                .unwrap_err()
                .starts_with("could not read no-such-file.txt")
        );
    }

    #[test]
    fn strokes_are_read_a_line_each() {
        let text = "# a remark\n\n0.5 0.75 60\n 1 1.5 64 90 \n";
        let read = strokes(text).unwrap();
        assert_eq!(
            read,
            [
                Stroke {
                    down: 0.5,
                    up: 0.75,
                    key: 60,
                    velocity: 100
                },
                Stroke {
                    down: 1.0,
                    up: 1.5,
                    key: 64,
                    velocity: 90
                }
            ]
        );
        for (line, words) in [
            (
                "0.5 0.75",
                "line 1: a stroke is the second down, the second up, the key, and how hard if you like: 0.5 0.75",
            ),
            ("0.5 soon 60", "line 1: soon is not a number: 0.5 soon 60"),
            (
                "0.5 0.75 128",
                "line 1: a key is from 0 to 127: 0.5 0.75 128",
            ),
            (
                "0.5 0.75 60 0",
                "line 1: how hard is from 1 to 127: 0.5 0.75 60 0",
            ),
            (
                "0.5 0.5 60",
                "line 1: a key comes up after it went down, and both within an hour from 0: 0.5 0.5 60",
            ),
            (
                "-1 0.5 60",
                "line 1: a key comes up after it went down, and both within an hour from 0: -1 0.5 60",
            ),
            (
                "1 2 60\n1.5 3 60",
                "line 2: this key is still down from a stroke before: 1.5 3 60",
            ),
        ] {
            assert_eq!(strokes(line).unwrap_err(), words);
        }
    }

    #[test]
    fn a_file_that_is_no_list_of_strokes_gets_a_short_sentence() {
        let long = "9".repeat(100_000);
        for text in [
            long.as_str(),
            &format!("{long} 1 60"),
            &format!("0 1 {long}"),
        ] {
            let error = strokes(text).unwrap_err();
            assert!(error.chars().count() < 250, "{}", error.len());
        }
        assert!(!strokes("\u{1b}[2J 1 60").unwrap_err().contains('\u{1b}'));

        let many: String = (0..=MOST_NOTES)
            .map(|i| format!("{i} {i}.5 60\n"))
            .collect();
        assert_eq!(
            strokes(&many).unwrap_err(),
            "line 1025: there are more than 1024 strokes"
        );

        let file = std::env::temp_dir().join(format!("strokes-{}.txt", std::process::id()));
        std::fs::write(&file, vec![b'#'; LARGEST as usize + 1]).unwrap();
        let error = read_strokes(&file.to_string_lossy()).unwrap_err();
        std::fs::remove_file(&file).unwrap();
        assert!(
            error.ends_with("has 1048577 bytes, and the most is 1048576"),
            "{error}"
        );
    }

    /// At 120 beats a minute a beat is half a second. Three strokes: 30 ms late on the second beat, 20 ms early on
    /// the third, and one 20 ms before the round's end that is held over it.
    const PLAYED: &str = "0.53 0.9 60\n0.98 1.2 62\n7.98 8.3 64\n";

    #[test]
    fn strokes_become_notes_where_they_were_heard_whatever_the_devices_wait() {
        let mut found = Vec::new();
        for wait in ["0", "20", "333"] {
            let args = args(&format!("--tempo 120 --wait {wait}")).unwrap();
            let (_, document) = play_in(&args, &strokes(PLAYED).unwrap()).unwrap();
            found.push(document.phrase().played.clone());
        }
        let ticks = |seconds: f64| (seconds * 2.0 * PPQ as f64).round() as Ticks;
        for played in &found {
            assert_eq!(played.len(), 3);
            for (note, (down, up)) in played.iter().zip([(0.53, 0.9), (0.98, 1.2), (7.98, 8.3)]) {
                assert!((note.start - ticks(down)).abs() <= 2, "{note:?}");
                assert!((note.length - ticks(up - down)).abs() <= 2, "{note:?}");
            }
            assert!(played[2].start + played[2].length > ROUND);
        }
    }

    #[test]
    fn tightened_notes_are_saved_and_sound() {
        let folder = std::env::temp_dir().join(format!("play-it-in-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let file = |name: &str| folder.join(name).to_string_lossy().into_owned();
        std::fs::write(file("strokes.txt"), PLAYED).unwrap();
        let line = format!(
            "--keys {} --tempo 120 --tighten 100 --save {} --wav {}",
            file("strokes.txt"),
            file("out.mid"),
            file("out.wav")
        );
        run(&args(&line).unwrap()).unwrap();
        let song = scriptorium_midi::read(&std::fs::read(file("out.mid")).unwrap())
            .unwrap()
            .song;
        let mut notes: Vec<(u64, u8)> = song.tracks[0]
            .notes()
            .notes
            .iter()
            .map(|n| (n.tick, n.key))
            .collect();
        notes.sort_unstable();
        // On the second and the third beat, and on the one: the last was played before the round's end and is
        // meant for the one.
        let quarter = PPQ as u64;
        assert_eq!(notes, [(0, 64), (quarter, 60), (2 * quarter, 62)]);
        let sound = scriptorium_codec::decode(&std::fs::read(file("out.wav")).unwrap(), 2).unwrap();
        assert_eq!(
            (sound.header.format.sample_rate, sound.channels),
            (48_000.0, 2)
        );
        // Two rounds of 8 s and half a second more.
        assert_eq!(sound.frames, 2 * 384_000 + 24_000);
        assert!(sound.channel(0).iter().any(|x| x.abs() > 0.05));
        std::fs::remove_dir_all(&folder).unwrap();
    }
}
