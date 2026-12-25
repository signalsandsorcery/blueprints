//! The patch bay's command line: play a patch and rewire it by typing, write it to a WAV file, or run the self-test.

#![forbid(unsafe_code)]

use std::io::{BufRead, Write};
use std::sync::mpsc;
use std::time::Duration;

use aethergate::{Direction, Host, OpenRequest};
use aethergate_cpal::CpalHost;
use patch_bay::bay::{self, Bay};
use patch_bay::patch::{DEMO, Kind, Patch};
use patch_bay::selftest;

/// Every allocation goes through `runecraft-rt`'s guarded allocator. If the audio callback ever allocates or frees, the
/// program stops at once and says so.
#[global_allocator]
static GUARD: runecraft_rt::alloc_guard::GuardedAlloc = runecraft_rt::alloc_guard::GuardedAlloc;

const HELP: &str = "\
patch-bay: blueprint 19, a patch bay you rewire while it sounds

USAGE
  patch-bay                     show the patch and the modules there are
  patch-bay --play              play it; type a line to change it, an empty line stops
  patch-bay --render out.wav    write 8 seconds to a 24-bit WAV file with no audio device
  patch-bay --self-test         run the headless checks; exit 0 if all pass

OPTIONS
  --patch <file>                begin with a saved patch instead of the one that is built in
  --at <seconds> \"<line>\"       with --render: change the patch at that time, as often as you like
  --seconds <n>                 with --render: how long, up to 600
  --replace                     write over a file that is there already

LINES
  add osc                       a new module: osc, filter or echo
  remove osc3                   take a module away, with its cables
  osc3 > filter1                put a cable in
  osc3 x filter1                take a cable away
  osc3 pitch=220 shape=sine     turn knobs
  list                          the patch as it is now
  save <file>, load <file>      keep the patch, or go over to another
  save --replace <file>         keep it in a file that is there already
";

/// The frames between two turns of a render with no device.
const BLOCK: usize = 256;

#[derive(Default)]
struct Args {
    help: bool,
    self_test: bool,
    replace: bool,
    play: bool,
    render: Option<String>,
    patch: Option<String>,
    seconds: Option<f64>,
    /// Changes on the way: the second and the line.
    at: Vec<(f64, String)>,
}

fn parse_args(mut args: impl Iterator<Item = String>) -> Result<Args, String> {
    let mut out = Args::default();
    let time = |text: String| match text.parse::<f64>() {
        Ok(seconds) if (0.0..=600.0).contains(&seconds) => Ok(seconds),
        _ => Err(format!("{text} is not a time from 0 to 600 seconds")),
    };
    while let Some(arg) = args.next() {
        let mut value = || args.next().ok_or_else(|| format!("{arg} needs a value"));
        match arg.as_str() {
            "--help" | "-h" => out.help = true,
            "--self-test" => out.self_test = true,
            "--replace" => out.replace = true,
            "--play" => out.play = true,
            "--render" => out.render = Some(value()?),
            "--patch" => out.patch = Some(value()?),
            "--seconds" => out.seconds = Some(time(value()?)?),
            "--at" => out.at.push((time(value()?)?, value()?)),
            other => return Err(format!("unknown option {other}; try --help")),
        }
    }
    if out.render.is_none() && (!out.at.is_empty() || out.seconds.is_some()) {
        return Err("--at and --seconds go with --render".into());
    }
    Ok(out)
}

/// The largest patch that is opened, in bytes. A full bay is far smaller.
const LARGEST: u64 = 1 << 20;

fn read_patch(path: &str) -> Result<Patch, String> {
    let problem = |e: std::io::Error| format!("could not read {path}: {e}");
    // Before it is read: no memory is taken for a file that is refused anyway.
    let size = std::fs::metadata(path).map_err(problem)?.len();
    if size > LARGEST {
        return Err(format!(
            "{path} has {size} bytes, and the most is {LARGEST}"
        ));
    }
    let text = std::fs::read_to_string(path).map_err(problem)?;
    Patch::from_text(&text).map_err(|e| format!("{path}, {e}"))
}

/// Does what a line says. What it gives is to be printed.
fn obey(patch: &mut Patch, line: &str) -> Result<String, String> {
    match line.trim().split_once(' ').unwrap_or((line.trim(), "")) {
        ("list", "") => return Ok(patch.to_text()),
        ("help", "") => return Ok(modules()),
        ("save", path) => {
            let (path, replace) = match path.trim().strip_prefix("--replace ") {
                Some(path) => (path.trim(), true),
                None => (path.trim(), false),
            };
            blueprint_testkit::save(path, replace, |file| {
                file.write_all(patch.to_text().as_bytes())
            })?;
            return Ok(format!("saved {path}\n"));
        }
        ("load", path) => *patch = read_patch(path.trim())?.in_place_of(patch),
        _ => patch.tell(line).map_err(|e| e.to_string())?,
    }
    Ok(match line.trim().strip_prefix("add ") {
        // The new one is last.
        Some(_) => patch
            .modules()
            .last()
            .map(|m| m.name() + "\n")
            .unwrap_or_default(),
        None => String::new(),
    })
}

/// The modules there are, with their knobs.
fn modules() -> String {
    let mut text = String::new();
    for kind in Kind::ADDED.into_iter().chain([Kind::Out]) {
        text += &format!("{}\n", kind.id());
        for knob in kind.knobs() {
            let range = match knob.choices {
                [] => format!("{} to {} {}", knob.min, knob.max, knob.unit),
                names => names.join(", "),
            };
            text += &format!("  {:<10} {}\n", knob.id, range.trim_end());
        }
    }
    text + "\nadd osc    osc1 > filter1    osc1 x filter1    osc1 pitch=220    remove osc1    list    save    load\n"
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
            let patch = match &args.patch {
                Some(path) => read_patch(path)?,
                None => Patch::from_text(DEMO)?,
            };
            if let Some(path) = &args.render {
                render(patch, &args, path)?;
            } else if args.play {
                play(patch)?;
            } else {
                print!("{}\n{}", patch.to_text(), modules());
                println!("\npatch-bay --play to hear it, --help for the rest");
            }
            Ok(0)
        });
    std::process::exit(done.unwrap_or_else(|error| {
        eprintln!("{error}");
        1
    }));
}

/// Write a patch to a WAV file with no audio device: the same engine, run by `aethergate`'s offline renderer.
fn render(patch: Patch, args: &Args, path: &str) -> Result<(), String> {
    const RATE: u32 = 48_000;
    let frames = (args.seconds.unwrap_or(8.0) * f64::from(RATE)) as usize;
    let (mut renderer, engine) = bay::offline(RATE, BLOCK as u32)?;
    let mut bay = Bay::new(engine, patch);
    let mut changes = args.at.clone();
    changes.sort_by(|a, b| a.0.total_cmp(&b.0));
    let mut changes = changes.into_iter().peekable();
    let (mut left, mut right) = (Vec::new(), Vec::new());
    let mut block = [0.0f32; 2 * BLOCK];
    while left.len() < frames {
        let now = left.len() as f64 / f64::from(RATE);
        while let Some((at, line)) = changes.next_if(|(at, _)| *at <= now) {
            print!("{at} s: {line}\n{}", obey(&mut bay.patch, &line)?);
        }
        bay.turn()?;
        renderer.render(&mut block);
        for frame in block.as_chunks::<2>().0 {
            left.push(frame[0]);
            right.push(frame[1]);
        }
    }
    let bytes =
        scriptorium_codec::encode_wav(&[&left, &right], RATE, scriptorium_codec::SampleFormat::I24)
            .map_err(|e| format!("could not encode the WAV: {e:?}"))?;
    blueprint_testkit::save(path, args.replace, |file| file.write_all(&bytes))?;
    let peak = left
        .iter()
        .chain(&right)
        .fold(0.0f32, |peak, x| peak.max(x.abs()));
    println!(
        "{path}: {:.1} s, peak {peak:.2}",
        left.len() as f64 / f64::from(RATE)
    );
    Ok(())
}

/// Play a patch through the default output device, and change it by what is typed.
fn play(patch: Patch) -> Result<(), String> {
    let (process, ready) = bay::deferred();
    let stream = CpalHost::new()
        .open(&OpenRequest::new(Direction::Output), process)
        .map_err(|e| format!("could not open the default output device: {e:?}"))?;
    let engine = ready
        .recv_timeout(Duration::from_secs(5))
        .map_err(|_| "the device opened but the engine was never prepared".to_string())??;
    let mut bay = Bay::new(engine, patch);
    print!("{}", bay.patch.to_text());
    println!("playing; type a line (osc1 x filter1, then osc1 > out), help, or Enter to stop");

    let (typed, lines) = mpsc::channel();
    std::thread::spawn(move || {
        for line in std::io::stdin().lock().lines() {
            let line = line.unwrap_or_default();
            let stop = line.trim().is_empty();
            let _ = typed.send(line);
            if stop {
                break;
            }
        }
    });
    while !stream.is_stopped() {
        bay.turn()?;
        match lines.recv_timeout(Duration::from_millis(20)) {
            Ok(line) if line.trim().is_empty() => break,
            Ok(line) => match obey(&mut bay.patch, &line) {
                Ok(text) => print!("{text}"),
                Err(why) => println!("{why}"),
            },
            Err(mpsc::RecvTimeoutError::Timeout) => {}
            Err(mpsc::RecvTimeoutError::Disconnected) => break,
        }
        // The device can be granted again at another rate. Then there is a new engine, and it gets the patch.
        if let Ok(engine) = ready.try_recv() {
            bay = Bay::new(engine?, bay.patch);
        }
    }
    stream.close();
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn args(line: &[&str]) -> Result<Args, String> {
        parse_args(line.iter().map(ToString::to_string))
    }

    #[test]
    fn options_are_read_and_nonsense_is_refused() {
        let read = args(&["--render", "a.wav", "--at", "2.5", "osc1 x filter1"]).unwrap();
        assert_eq!(read.render.as_deref(), Some("a.wav"));
        assert_eq!(read.at, [(2.5, "osc1 x filter1".to_string())]);
        for line in [
            &["--render"][..],
            &["--render", "a.wav", "--at", "2"],
            &["--render", "a.wav", "--at", "-1", "list"],
            &["--render", "a.wav", "--seconds", "nan"],
            &["--at", "2", "list"],
            &["--loud"],
        ] {
            assert!(args(line).is_err(), "{line:?}");
        }
    }

    #[test]
    fn a_line_answers_with_what_is_new() {
        let mut patch = Patch::from_text(DEMO).unwrap();
        assert_eq!(obey(&mut patch, "add osc").unwrap(), "osc3\n");
        assert_eq!(obey(&mut patch, " osc3 > out ").unwrap(), "");
        assert!(obey(&mut patch, "list").unwrap().ends_with("osc3 > out\n"));
        assert!(obey(&mut patch, "load no-such-file").is_err());
    }
}
