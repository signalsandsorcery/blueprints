//! The recorder's command line: record an input or a made-up one, finish what was cut off, or run the self-test.

#![forbid(unsafe_code)]

use std::io::{BufRead, IsTerminal, Write};
use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError};
use std::time::{Duration, Instant};

use aethergate::{Direction, Host, OpenRequest, Stream};
use aethergate_cpal::CpalHost;
use blueprint_testkit::made_up_input;
use scriptorium_record::{Disk, Origin, room_for};
use unbreakable_recorder::capture::{Deck, capture};
use unbreakable_recorder::selftest;
use unbreakable_recorder::take::{Take, clock, finish, level, look_back, options, origin, say};

/// Every allocation goes through `runecraft-rt`'s guarded allocator. If the audio callback ever allocates or frees, the
/// program stops at once and says so.
#[global_allocator]
static GUARD: runecraft_rt::alloc_guard::GuardedAlloc = runecraft_rt::alloc_guard::GuardedAlloc;

const HELP: &str = "\
unbreakable-recorder: blueprint 38, a recorder that survives a pulled plug

USAGE
  unbreakable-recorder --folder <folder>                 record an input that sings into this folder;
                                                         Enter stops, and ! pulls the plug
  unbreakable-recorder --folder <folder> --microphone    the same with your default input; nothing else opens a microphone
  unbreakable-recorder --folder <folder> --look          only finish what was cut off, and say what it was
  unbreakable-recorder --finish <file>                   finish a take that another computer has begun
  unbreakable-recorder --self-test                       run the headless checks; exit 0 if all pass

OPTIONS
  --name <name>     what a take is called (take)
  --seconds <n>     stop by itself
  --pull <n>        pull the plug after so many seconds
";

struct Args {
    help: bool,
    self_test: bool,
    microphone: bool,
    look: bool,
    finish: Option<PathBuf>,
    folder: Option<PathBuf>,
    name: String,
    seconds: Option<f64>,
    pull: Option<f64>,
}

fn parse_args(mut args: impl Iterator<Item = String>) -> Result<Args, String> {
    let mut out = Args {
        help: false,
        self_test: false,
        microphone: false,
        look: false,
        finish: None,
        folder: None,
        name: "take".into(),
        seconds: None,
        pull: None,
    };
    while let Some(arg) = args.next() {
        let mut value = || args.next().ok_or_else(|| format!("{arg} needs a value"));
        match arg.as_str() {
            "--help" | "-h" => out.help = true,
            "--self-test" => out.self_test = true,
            "--microphone" => out.microphone = true,
            "--look" => out.look = true,
            "--finish" => out.finish = Some(value()?.into()),
            "--folder" => out.folder = Some(value()?.into()),
            "--name" => out.name = value()?,
            "--seconds" => out.seconds = Some(seconds(&value()?)?),
            "--pull" => out.pull = Some(seconds(&value()?)?),
            other => return Err(format!("unknown option {other}; try --help")),
        }
    }
    Ok(out)
}

fn seconds(text: &str) -> Result<f64, String> {
    match text.parse() {
        Ok(n) if (0.0..=1e6).contains(&n) => Ok(n),
        _ => Err(format!("{text} is not a number of seconds")),
    }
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
            run(&args).map(|()| 0)
        });
    std::process::exit(done.unwrap_or_else(|error| {
        eprintln!("{error}");
        1
    }));
}

fn run(args: &Args) -> Result<(), String> {
    if let Some(part) = &args.finish {
        println!("{}", finish(&Disk, part));
        return Ok(());
    }
    // It writes only where it was told to.
    let folder = args.folder.as_ref();
    let folder =
        folder.ok_or("Where do the takes go? Say --folder my-takes, for example, or --help")?;
    let failed = |e| format!("{}: {e}", folder.display());
    std::fs::create_dir_all(folder).map_err(failed)?;
    let home = std::env::home_dir().ok_or("there is no home folder")?;
    let kept = home.join(".unbreakable-recorder");
    if !kept.exists() {
        println!(
            "{}: the number by which this app knows its own takes",
            kept.display()
        );
    }
    let origin = origin(&kept).map_err(|e| e.to_string())?;
    let found = look_back(&Disk, folder, origin).map_err(failed)?;
    for line in &found {
        println!("{line}");
    }
    if args.look {
        if found.is_empty() {
            println!("{}: nothing was cut off", folder.display());
        }
        return Ok(());
    }

    let (process, deck) = capture();
    // A microphone is opened only for who asks for it by name.
    let stream = if args.microphone {
        CpalHost::new()
            .open(&OpenRequest::new(Direction::Input), process)
            .map_err(|e| format!("could not open the default input: {e}"))?
    } else {
        println!("{}", made_up_input::NO_MICROPHONE);
        made_up_input::open(process, 48_000).map_err(|e| e.to_string())?
    };
    record(args, folder, origin, &stream, deck)
}

/// What was typed, line by line. The end of the input is the end of the typing, and stops nothing.
fn typed() -> Receiver<String> {
    let (typed, lines) = mpsc::channel();
    std::thread::spawn(move || {
        for line in std::io::stdin().lock().lines().map_while(Result::ok) {
            // It really ends the program, whatever the disk is doing now: nothing is written out, nothing is closed.
            if line.trim() == "!" {
                std::process::abort();
            }
            let _ = typed.send(line);
        }
    });
    lines
}

fn record(
    args: &Args,
    folder: &Path,
    origin: Origin,
    stream: &Stream,
    mut deck: Deck,
) -> Result<(), String> {
    let granted = stream.granted();
    let options = options(folder, &args.name, origin, granted);
    let mut take = Take::begin(Disk, &options, &mut deck)?;
    let room = room_for(&Disk, &options).ok().flatten();
    let room = room.map_or(String::new(), |room| {
        format!("; the disk has room for {} hours", room.as_secs() / 3600)
    });
    println!(
        "recording {} at {} Hz{room}",
        granted.device.0, granted.rate
    );
    println!("Enter stops. ! and Enter pulls the plug. Then start it again.");

    let (lines, began) = (typed(), Instant::now());
    let past = |seconds: Option<f64>| seconds.is_some_and(|s| began.elapsed().as_secs_f64() >= s);
    let screen = std::io::stdout().is_terminal();
    let mut shown = Instant::now();
    let report = loop {
        if let Some(report) = take.work() {
            break report;
        }
        if past(args.pull) {
            std::process::abort();
        }
        if stream.is_stopped() {
            take.device_gone();
        } else if past(args.seconds) {
            deck.stop();
        }
        match lines.recv_timeout(Duration::from_millis(50)) {
            Ok(_) => deck.stop(),
            Err(RecvTimeoutError::Timeout) => {}
            Err(RecvTimeoutError::Disconnected) => std::thread::sleep(Duration::from_millis(50)),
        }
        // On a screen one line that changes; into a file a line for each second.
        let every = Duration::from_millis(if screen { 200 } else { 1000 });
        if shown.elapsed() >= every {
            shown = Instant::now();
            let status = take.status();
            let time = |frames| clock(frames, granted.rate);
            print!(
                "{}recorded {}   safe {}   level {:<10}{}",
                if screen { "\r" } else { "" },
                time(status.written_frames),
                time(status.safe_frames),
                level(deck.peak()),
                if screen { "" } else { "\n" }
            );
            let _ = std::io::stdout().flush();
        }
    };
    if screen {
        println!();
    }
    let report = report.map_err(|e| format!("{e}\nnothing is lost: start it again"))?;
    println!("{}", say(&report));
    report.acknowledge(&Disk).map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn options_are_read_and_nonsense_is_refused() {
        let args = |line: &[&str]| parse_args(line.iter().map(ToString::to_string));
        let read = args(&["--folder", "x", "--seconds", "2.5"]).unwrap();
        assert!(
            !read.microphone
                && read.seconds == Some(2.5)
                && read.folder.as_deref() == Some(Path::new("x"))
        );
        // Nothing is written before a folder is named.
        let nowhere = run(&args(&[]).unwrap()).unwrap_err();
        assert!(nowhere.contains("--folder"), "{nowhere}");
        for wrong in [
            &["--seconds", "x"][..],
            &["--pull"],
            &["--seconds", "-1"],
            &["--loud"],
        ] {
            assert!(args(wrong).is_err(), "{wrong:?}");
        }
    }
}
