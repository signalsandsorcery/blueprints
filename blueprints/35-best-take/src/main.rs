//! The command line of best take: say which stretch comes from which take, write the result to a WAV file or play it round and
//! round, or run the self-test. The waves to swipe across are on the page in `web/`.

#![forbid(unsafe_code)]

use std::io::{BufRead, Write};
use std::sync::mpsc;
use std::time::Duration;

use aethergate::{Direction, Host, OpenRequest, Want};
use aethergate_cpal::CpalHost;
use best_take::plan::{Plan, TAKES};
use best_take::takes::{self, Takes};
use best_take::{demo, engine, selftest};

/// Every allocation goes through `runecraft-rt`'s guarded allocator. If the audio callback ever allocates or frees, the
/// program stops at once and says so.
#[global_allocator]
static GUARD: runecraft_rt::alloc_guard::GuardedAlloc = runecraft_rt::alloc_guard::GuardedAlloc;

const HELP: &str = "\
best-take: blueprint 35, the best of three takes

USAGE
  best-take [a.wav b.wav c.wav]               play the result round and round until Enter
  best-take [a.wav b.wav c.wav] --save x.wav  write it to a 24-bit WAV file, with no audio device
  best-take --self-test                       run the headless checks; exit 0 if all pass

The takes are A, B and C, in the order of the files: up to three WAV or AIFF files at one sample rate, each with the
downbeat on its first frame. Of a file its first channel is taken. Without files there are three takes to try it with,
four bars of 2.5 seconds; A has a wrong note in bar 2, B in bar 3 and C in bar 4.

OPTIONS
  --use <take> <from> <to>   from this second up to that one, this take is heard. As often as you like: a later one goes
                             over an earlier one. Without any, take A is heard from the beginning to the end.
  --save <file.wav>          write the result
  --replace                  write over a file that is there already
";

/// The largest file that is opened, in bytes: five minutes of stereo at 192 kHz as floats fit.
const LARGEST: u64 = 1 << 29;

#[derive(Debug, Default)]
struct Args {
    help: bool,
    self_test: bool,
    replace: bool,
    files: Vec<String>,
    save: Option<String>,
    /// Take, from, to.
    stretches: Vec<(usize, f64, f64)>,
}

fn parse_args(mut args: impl Iterator<Item = String>) -> Result<Args, String> {
    let mut out = Args::default();
    while let Some(arg) = args.next() {
        let mut value = || args.next().ok_or_else(|| format!("{arg} needs a value"));
        match arg.as_str() {
            "--help" | "-h" => out.help = true,
            "--self-test" => out.self_test = true,
            "--replace" => out.replace = true,
            "--save" => out.save = Some(value()?),
            "--use" => {
                let take = match value()?.as_str() {
                    "A" | "a" => 0,
                    "B" | "b" => 1,
                    "C" | "c" => 2,
                    other => return Err(format!("no take {other}; there are A, B and C")),
                };
                let mut second = || {
                    let text = value()?;
                    let number = text.parse::<f64>().ok();
                    number
                        .filter(|x| (0.0..=1e5).contains(x))
                        .ok_or_else(|| format!("{text} is no place in seconds"))
                };
                let (from, to) = (second()?, second()?);
                if to <= from {
                    return Err(format!("--use from {from} to {to}: the end comes first"));
                }
                out.stretches.push((take, from, to));
            }
            _ if arg.starts_with('-') => {
                return Err(format!("unknown option {arg}; try --help"));
            }
            _ if out.files.len() == TAKES => return Err(format!("at most {TAKES} takes")),
            _ => out.files.push(arg),
        }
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
            let takes = open(&args.files)?;
            let plan = plan(&args, &takes)?;
            describe(&takes, &plan);
            match &args.save {
                Some(path) => save(&takes, &plan, path, args.replace)?,
                None => play(&takes, &plan)?,
            }
            Ok(0)
        });
    std::process::exit(done.unwrap_or_else(|error| {
        eprintln!("{error}");
        1
    }));
}

/// The takes in these files, or the three that come with the app.
fn open(names: &[String]) -> Result<Takes, String> {
    if names.is_empty() {
        return demo::takes();
    }
    let mut files = Vec::new();
    for name in names {
        let bytes = bytes_of(name).map_err(|e| format!("{name}: {e}"))?;
        files.push((name.clone(), bytes));
    }
    Takes::read(&files)
}

/// A file's bytes. Its size is asked first, so that no memory is taken for a file that is refused anyway.
fn bytes_of(name: &str) -> Result<Vec<u8>, String> {
    let problem = |e: std::io::Error| e.to_string();
    let size = std::fs::metadata(name).map_err(problem)?.len();
    if size > LARGEST {
        return Err(format!("it has {size} bytes, and the most is {LARGEST}"));
    }
    std::fs::read(name).map_err(problem)
}

fn plan(args: &Args, takes: &Takes) -> Result<Plan, String> {
    let frame = |seconds: f64| (seconds * f64::from(takes.rate())).round() as usize;
    let long = takes.frames() as f64 / f64::from(takes.rate());
    let mut plan = engine::plan(takes);
    for (take, from, to) in &args.stretches {
        if frame(*to) > takes.frames() {
            return Err(format!("the takes are only {long:.3} seconds long"));
        }
        plan = plan.use_take(*take, frame(*from), frame(*to))?;
    }
    Ok(plan)
}

fn describe(takes: &Takes, plan: &Plan) {
    let seconds = |frame: usize| frame as f64 / f64::from(takes.rate());
    for (n, piece) in plan.pieces().iter().enumerate() {
        println!(
            "{:7.3} s to {:7.3} s: take {}",
            seconds(piece.from as usize),
            seconds(plan.end(n)),
            char::from(b'A' + piece.take)
        );
    }
}

/// Write the result to a WAV file.
fn save(takes: &Takes, plan: &Plan, path: &str, replace: bool) -> Result<(), String> {
    let sound = engine::bounce(takes, plan);
    if sound.iter().any(|x| x.abs() > 1.0) {
        println!("the takes are louder than a file can hold, and are cut off there");
    }
    let bytes = takes::wav(&sound, takes.rate())?;
    blueprint_testkit::save(path, replace, |file| file.write_all(&bytes))?;
    println!(
        "{path}: {:.1} s",
        sound.len() as f64 / f64::from(takes.rate())
    );
    Ok(())
}

/// Play it round and round through the default output device until a line is typed.
fn play(takes: &Takes, plan: &Plan) -> Result<(), String> {
    let (process, ready) = engine::deferred();
    let mut request = OpenRequest::new(Direction::Output);
    request.rate = Want::Prefer(takes.rate());
    let stream = CpalHost::new()
        .open(&request, process)
        .map_err(|e| format!("could not open the default output device: {e:?}"))?;
    let begin = |mut control: engine::Control| {
        control.set_takes(takes.clone())?;
        control.set_plan(plan)?;
        control.play()?;
        Ok::<_, String>(control)
    };
    let control = ready
        .recv_timeout(Duration::from_secs(5))
        .map_err(|_| "the device opened but the engine was never prepared".to_string())?;
    // The takes in the player's hands are freed by the control side, so it is kept until the stream is closed.
    let mut control = begin(control)?;
    println!("playing; press Enter to stop");
    let (typed, line) = mpsc::channel();
    std::thread::spawn(move || {
        let _ = std::io::stdin().lock().read_line(&mut String::new());
        let _ = typed.send(());
    });
    while line.recv_timeout(Duration::from_millis(50)).is_err() && !stream.is_stopped() {
        // The device can be granted again. Then there is a new engine, and it needs the takes.
        if let Ok(fresh) = ready.try_recv() {
            control = begin(fresh)?;
        }
        while control.report().is_some() {}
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
    fn stretches_are_read_and_nonsense_is_refused() {
        let good = args("a.wav b.wav --use B 2.5 5 --use a 3 3.5 --save best.wav").unwrap();
        assert_eq!(good.files, ["a.wav", "b.wav"]);
        assert_eq!(good.stretches, [(1, 2.5, 5.0), (0, 3.0, 3.5)]);
        for line in [
            "--use D 1 2",
            "--use B 2",
            "--use B 2 1",
            "--use B -1 2",
            "--use B now 2",
            "--save",
            "--loud",
            "a.wav b.wav c.wav d.wav",
        ] {
            assert!(args(line).is_err(), "{line}");
        }
    }

    #[test]
    fn a_later_stretch_goes_over_an_earlier_one_and_one_past_the_end_is_refused() {
        let takes = demo::takes().unwrap();
        let pieces = |line: &str| {
            let plan = plan(&args(line)?, &takes)?;
            let list = plan.pieces().iter().map(|p| (p.from, p.take));
            Ok::<_, String>(list.collect::<Vec<_>>())
        };
        let nested = pieces("--use B 2.5 5 --use C 3 4").unwrap();
        let wanted = [
            (0, 0),
            (120_000, 1),
            (144_000, 2),
            (192_000, 1),
            (240_000, 0),
        ];
        assert_eq!(nested, wanted);
        assert!(pieces("--use B 9 10.1").unwrap_err().contains("10.000"));
        assert!(pieces("--use B 1 1.001").is_err());
    }

    #[test]
    fn a_file_that_is_too_large_is_refused_before_it_is_read() {
        let path = std::env::temp_dir().join(format!("best-take-too-large-{}", std::process::id()));
        std::fs::File::create(&path)
            .and_then(|file| file.set_len(LARGEST + 1))
            .unwrap();
        let answer = bytes_of(path.to_str().unwrap());
        std::fs::remove_file(&path).unwrap();
        assert!(answer.unwrap_err().contains("and the most is"));
    }
}
