//! The editor's command line: do a list of edits to a file, hear the result through the default device or save it, or run
//! the self-test.

#![forbid(unsafe_code)]

use std::io::Write;
use std::ops::Range;
use std::sync::Arc;
use std::time::Duration;

use aethergate::{Direction, Host, OpenRequest, Want};
use aethergate_cpal::CpalHost;
use scriptorium_codec::SampleFormat;
use wave_editor::document::{Command, Document};
use wave_editor::edit::Edit;
use wave_editor::engine::{self, Now, Span};
use wave_editor::sound::Sound;
use wave_editor::{demo, save, selftest};

/// Every allocation goes through `runecraft-rt`'s guarded allocator. If the audio callback ever allocates or frees, the
/// program stops at once and says so.
#[global_allocator]
static GUARD: runecraft_rt::alloc_guard::GuardedAlloc = runecraft_rt::alloc_guard::GuardedAlloc;

const HELP: &str = "\
wave-editor: blueprint 01, the wave editor

USAGE
  wave-editor [file.wav] [edits, in order] [--play] [--save out.wav]
  wave-editor --self-test       run the headless checks; exit 0 if all pass

  With no file it opens a recording of its own. With neither --play nor --save it plays.

EDITS, done one after another
  --at 1.5:2.25                 select from second 1.5 to second 2.25; --at 3 is a place, --at all is no selection
  --copy --cut --paste --delete --trim
  --fade-in --fade-out --reverse --normalize
  --gain -3                     louder or softer, in dB
  --undo --redo

  --snap                        move each place given after this to a zero crossing near it
  --raw-joins                   leave the joins exactly as cut

RESULT
  --play                        through the default output device
  --loop                        the same, again and again; stop with Ctrl+C
  --save out.wav                write a WAV file
  --bits 24                     16, 24 or 32 (floats, exactly what is heard); 24 if not said
  --replace                     write over a file that is there already
";

/// One thing to do, in the order given.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Task {
    /// Select a stretch, in seconds.
    At(f64, f64),
    /// Select nothing.
    All,
    Do(Command),
    Undo,
    Redo,
    Snap,
}

#[derive(Debug)]
struct Args {
    help: bool,
    self_test: bool,
    replace: bool,
    file: Option<String>,
    tasks: Vec<Task>,
    raw_joins: bool,
    play: bool,
    again: bool,
    save: Option<String>,
    format: SampleFormat,
}

fn place(text: &str) -> Result<Task, String> {
    if text == "all" {
        return Ok(Task::All);
    }
    let second = |text: &str| {
        text.parse::<f64>()
            .ok()
            .filter(|s| (0.0..1e6).contains(s))
            .ok_or(format!("--at {text}: give seconds, as in --at 1.5:2.25"))
    };
    let (from, to) = text.split_once(':').unwrap_or((text, text));
    let (from, to) = (second(from)?, second(to)?);
    if from > to {
        return Err(format!("--at {text}: it ends before it begins"));
    }
    Ok(Task::At(from, to))
}

fn parse_args(mut args: impl Iterator<Item = String>) -> Result<Args, String> {
    let mut out = Args {
        help: false,
        self_test: false,
        replace: false,
        file: None,
        tasks: Vec::new(),
        raw_joins: false,
        play: false,
        again: false,
        save: None,
        format: SampleFormat::I24,
    };
    while let Some(arg) = args.next() {
        let mut value = || args.next().ok_or(format!("{arg} needs a value"));
        let task = match arg.as_str() {
            "--help" | "-h" => {
                out.help = true;
                continue;
            }
            "--self-test" => {
                out.self_test = true;
                continue;
            }
            "--replace" => {
                out.replace = true;
                continue;
            }
            "--raw-joins" => {
                out.raw_joins = true;
                continue;
            }
            "--play" => {
                out.play = true;
                continue;
            }
            "--loop" => {
                (out.play, out.again) = (true, true);
                continue;
            }
            "--save" => {
                out.save = Some(value()?);
                continue;
            }
            "--bits" => {
                out.format = match value()?.as_str() {
                    "16" => SampleFormat::I16,
                    "24" => SampleFormat::I24,
                    "32" => SampleFormat::F32,
                    other => return Err(format!("--bits {other}: 16, 24 or 32")),
                };
                continue;
            }
            "--at" => place(&value()?)?,
            "--copy" => Task::Do(Command::Copy),
            "--cut" => Task::Do(Command::Cut),
            "--paste" => Task::Do(Command::Paste),
            "--delete" => Task::Do(Command::Delete),
            "--trim" => Task::Do(Command::Trim),
            "--fade-in" => Task::Do(Command::FadeIn),
            "--fade-out" => Task::Do(Command::FadeOut),
            "--reverse" => Task::Do(Command::Reverse),
            "--normalize" => Task::Do(Command::Normalize),
            "--gain" => {
                let text = value()?;
                let db = text.parse().ok().filter(|db| (-100.0..=24.0).contains(db));
                Task::Do(Command::Gain(
                    db.ok_or(format!("--gain {text}: -100 to 24 dB"))?,
                ))
            }
            "--undo" => Task::Undo,
            "--redo" => Task::Redo,
            "--snap" => Task::Snap,
            other if other.starts_with("--") => {
                return Err(format!("unknown option {other}; try --help"));
            }
            _ if out.file.is_some() => return Err(format!("{arg}: one file at a time")),
            _ => {
                out.file = Some(arg);
                continue;
            }
        };
        out.tasks.push(task);
    }
    Ok(out)
}

fn main() {
    let done = blueprint_testkit::args()
        .and_then(parse_args)
        .and_then(|args| {
            if args.help {
                print!("{HELP}");
                return Ok(0);
            }
            if args.self_test {
                let report = selftest::run();
                print!("{}", report.render());
                return Ok(report.exit_code());
            }
            let edit = edit(&args)?;
            if let Some(path) = &args.save {
                let bytes = save::wav(&edit, args.format)?;
                blueprint_testkit::save(path, args.replace, |file| file.write_all(&bytes))?;
                println!("saved {path}");
            }
            if args.play || args.save.is_none() {
                play(&edit, args.again)?;
            }
            Ok(0)
        });
    std::process::exit(done.unwrap_or_else(|error| {
        eprintln!("{error}");
        1
    }));
}

/// The largest file that is opened, in bytes: the longest sound that can be edited fits, in stereo.
const LARGEST: u64 = 1 << 30;

/// A file's bytes. Its size is asked first, so that no memory is taken for a file that is refused anyway.
fn bytes_of(name: &str) -> Result<Vec<u8>, String> {
    let problem = |e: std::io::Error| format!("{name}: {e}");
    let size = std::fs::metadata(name).map_err(problem)?.len();
    if size > LARGEST {
        return Err(format!(
            "{name}: it has {size} bytes, and the most is {LARGEST}"
        ));
    }
    std::fs::read(name).map_err(problem)
}

/// Open the file and do every task, saying what each one did.
fn edit(args: &Args) -> Result<Arc<Edit>, String> {
    let (name, bytes) = match &args.file {
        Some(file) => (file.as_str(), bytes_of(file)?),
        None => (demo::NAME, demo::file()),
    };
    let mut doc = Document::new(Sound::read(0, bytes).map_err(|e| format!("{name}: {e}"))?);
    doc.set_smooth(!args.raw_joins);
    let rate = doc.edit().rate();
    let seconds = |frames: usize| frames as f64 / f64::from(rate);
    println!("{name}: {:.3} s, {rate} Hz", seconds(doc.edit().frames()));
    let (mut selected, mut snap): (Range<usize>, bool) = (0..0, false);
    for task in &args.tasks {
        let done = match *task {
            Task::Snap => {
                snap = true;
                continue;
            }
            Task::All => {
                selected = 0..0;
                continue;
            }
            Task::At(from, to) => {
                let frame = |second: f64| {
                    let at = ((second * f64::from(rate)).round() as usize).min(doc.edit().frames());
                    if snap { doc.edit().snap(at) } else { at }
                };
                selected = frame(from)..frame(to);
                continue;
            }
            Task::Do(command) => {
                let done = doc.run(command, selected.clone())?;
                print!("{command:?}");
                Some(done)
            }
            Task::Undo => {
                print!("Undo {}", doc.undo_name().unwrap_or("nothing"));
                doc.undo()
            }
            Task::Redo => {
                print!("Redo {}", doc.redo_name().unwrap_or("nothing"));
                doc.redo()
            }
        };
        if let Some((_, after)) = done {
            selected = after;
        }
        println!(": {:.3} s", seconds(doc.edit().frames()));
    }
    Ok(Arc::clone(doc.edit()))
}

/// Play the edit through the default output device until it is over.
fn play(edit: &Arc<Edit>, again: bool) -> Result<(), String> {
    let (process, ready) = engine::deferred();
    let mut request = OpenRequest::new(Direction::Output);
    request.rate = Want::Prefer(edit.rate());
    let stream = CpalHost::new()
        .open(&request, process)
        .map_err(|e| format!("could not open the default output device: {e:?}"))?;
    let mut wait = Duration::from_secs(5);
    let mut control = None;
    while !stream.is_stopped() {
        // The device can be granted again at another rate. Then there is a new engine, and it begins again.
        if let Ok(mut fresh) = ready.recv_timeout(wait) {
            // The engine converts nothing. If the device has another rate, the edit is made into a sound at that rate.
            let shown = if fresh.rate() == edit.rate() {
                Arc::clone(edit)
            } else {
                println!("converted to the device's {} Hz to play", fresh.rate());
                Arc::new(Edit::of(Arc::new(edit.bake(0, fresh.rate(), 2)?)))
            };
            let whole = Span {
                from: 0,
                to: shown.frames(),
                again,
            };
            fresh.show(shown, Default::default())?;
            fresh.set_span(Some(whole))?;
            fresh.play(0)?;
            control = Some(fresh);
        }
        let control = control
            .as_mut()
            .ok_or("the device opened but the engine was never prepared")?;
        wait = Duration::from_millis(20);
        while let Some(report) = control.report() {
            if report.now != Now::Playing {
                // What was rendered last is still on its way to the loudspeaker.
                std::thread::sleep(Duration::from_millis(300));
                stream.close();
                return Ok(());
            }
        }
    }
    stream.close();
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn args(line: &str) -> Result<Args, String> {
        parse_args(line.split_whitespace().map(String::from))
    }

    #[test]
    fn a_file_that_is_too_large_is_refused_before_it_is_read() {
        let path =
            std::env::temp_dir().join(format!("wave-editor-too-large-{}", std::process::id()));
        std::fs::File::create(&path)
            .and_then(|file| file.set_len(LARGEST + 1))
            .unwrap();
        let answer = bytes_of(path.to_str().unwrap());
        std::fs::remove_file(&path).unwrap();
        assert!(answer.unwrap_err().contains("and the most is"));
    }

    #[test]
    fn edits_keep_their_order() {
        let args =
            args("take.wav --at 1:2.5 --cut --at 0.5 --paste --gain -3 --save out.wav --bits 32")
                .unwrap();
        assert_eq!(args.file.as_deref(), Some("take.wav"));
        assert_eq!(
            args.tasks,
            [
                Task::At(1.0, 2.5),
                Task::Do(Command::Cut),
                Task::At(0.5, 0.5),
                Task::Do(Command::Paste),
                Task::Do(Command::Gain(-3.0)),
            ]
        );
        assert!(args.format == SampleFormat::F32 && !args.play);
    }

    #[test]
    fn what_makes_no_sense_is_refused() {
        for line in [
            "--at 3:1",
            "--at -1",
            "--at x",
            "--at",
            "--gain 40",
            "--bits 8",
            "--loud",
            "a.wav b.wav",
        ] {
            assert!(args(line).is_err(), "{line}");
        }
    }
}
