//! The slow-downer's command line: play a song or a part of it slowly, write it to a WAV file, or run the self-test. The wave to
//! drag across is on the page in `web/`.

#![forbid(unsafe_code)]

use std::io::{BufRead, Write};
use std::sync::mpsc;
use std::time::Duration;

use aethergate::{Direction, Host, OpenRequest, Want};
use aethergate_cpal::CpalHost;
use cantrips::sampler::Source;
use slow_downer::engine::{self, Control, Join, Now, STEP, Training};
use slow_downer::song::Song;
use slow_downer::{demo, selftest};

/// Every allocation goes through `runecraft-rt`'s guarded allocator. If the audio callback ever allocates or frees, the
/// program stops at once and says so.
#[global_allocator]
static GUARD: runecraft_rt::alloc_guard::GuardedAlloc = runecraft_rt::alloc_guard::GuardedAlloc;

const HELP: &str = "\
slow-downer: blueprint 04, the slow-downer

USAGE
  slow-downer [song.wav]                     play it slowly; without a file, a demo solo
  slow-downer [song.wav] --render slow.wav   write it to a 24-bit WAV file, with no audio device
  slow-downer --self-test                    run the headless checks; exit 0 if all pass

OPTIONS
  --speed <percent>      50 to 100, default 70
  --pitch <semitones>    -12 to 12, default 0; the speed stays
  --part <from> <to>     repeat this part, in seconds
  --run                  repeat the hard bar of the demo solo
  --faster <percent>     faster by this much each time the part begins again
  --up-to <percent>      but not faster than this (default 100)
  --rounds <n>           how often --render plays the part (default 4)
  --replace              write over a file that is there already

WAV and AIFF files of at most 20 minutes and 1 GiB. The wave to drag across is on the page:
cargo run --release -p slow-downer-web
";

#[derive(Debug)]
struct Args {
    help: bool,
    self_test: bool,
    replace: bool,
    file: Option<String>,
    render: Option<String>,
    speed: f64,
    pitch: i32,
    part: Option<(f64, f64)>,
    run: bool,
    training: Training,
    rounds: u32,
}

fn parse_args(mut args: impl Iterator<Item = String>) -> Result<Args, String> {
    let mut out = Args {
        help: false,
        self_test: false,
        replace: false,
        file: None,
        render: None,
        speed: 0.7,
        pitch: 0,
        part: None,
        run: false,
        training: Training {
            step: 0.0,
            goal: 1.0,
        },
        rounds: 4,
    };
    while let Some(arg) = args.next() {
        let mut value = || args.next().ok_or_else(|| format!("{arg} needs a value"));
        let mut number = |least: f64, most: f64| {
            let text = value()?;
            let number = text.parse::<f64>().ok();
            number
                .filter(|x| (least..=most).contains(x))
                .ok_or_else(|| format!("{arg} takes a number from {least} to {most}, not {text}"))
        };
        match arg.as_str() {
            "--help" | "-h" => out.help = true,
            "--self-test" => out.self_test = true,
            "--replace" => out.replace = true,
            "--run" => out.run = true,
            "--speed" => out.speed = number(50.0, 100.0)? / 100.0,
            "--pitch" => {
                let semitones = number(-12.0, 12.0)?;
                if semitones.fract() != 0.0 {
                    return Err("--pitch takes whole semitones".into());
                }
                out.pitch = semitones as i32;
            }
            "--faster" => out.training.step = number(0.0, 100.0)? / 100.0,
            "--up-to" => out.training.goal = number(50.0, 100.0)? / 100.0,
            "--rounds" => out.rounds = number(1.0, 100.0)? as u32,
            "--part" => {
                let (from, to) = (number(0.0, 1e5)?, number(0.0, 1e5)?);
                if to - from < 0.02 {
                    return Err("a part lasts at least 0.02 seconds".into());
                }
                out.part = Some((from, to));
            }
            "--render" => out.render = Some(value()?),
            _ if arg.starts_with('-') => {
                return Err(format!("unknown option {arg}; try --help"));
            }
            _ if out.file.is_some() => return Err("one song at a time".into()),
            _ => out.file = Some(arg),
        }
    }
    if out.run && out.file.is_some() {
        return Err("--run is a part of the demo solo; use --part with your own song".into());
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
            let song = match &args.file {
                Some(path) => bytes_of(path)
                    .and_then(Song::read)
                    .map_err(|e| format!("{path}: {e}"))?,
                None => demo::song(),
            };
            match &args.render {
                Some(path) => render(&args, song, path)?,
                None => play(&args, song)?,
            }
            Ok(0)
        });
    std::process::exit(done.unwrap_or_else(|error| {
        eprintln!("{error}");
        1
    }));
}

/// The largest file that is opened, in bytes: 20 minutes of stereo at 96 kHz as floats fit.
const LARGEST: u64 = 1 << 30;

/// A file's bytes. Its size is asked first, so that no memory is taken for a file that is refused anyway.
fn bytes_of(name: &str) -> Result<Vec<u8>, String> {
    let problem = |e: std::io::Error| e.to_string();
    let size = std::fs::metadata(name).map_err(problem)?.len();
    if size > LARGEST {
        return Err(format!("it has {size} bytes, and the most is {LARGEST}"));
    }
    std::fs::read(name).map_err(problem)
}

/// The part to repeat, in frames.
fn part(args: &Args, song: &Song) -> Result<Option<(usize, usize)>, String> {
    if args.run {
        return Ok(Some(demo::run()));
    }
    let Some((from, to)) = args.part else {
        return Ok(None);
    };
    let frame = |seconds: f64| (seconds * f64::from(song.hertz())).round() as usize;
    if frame(to) > song.frames() {
        let long = song.frames() as f64 / f64::from(song.hertz());
        return Err(format!("the song is only {long:.1} seconds long"));
    }
    Ok(Some((frame(from), frame(to))))
}

fn begin(control: &mut Control, args: &Args, song: Song) -> Result<(), String> {
    let part = part(args, &song)?;
    control.set_song(song)?;
    control.set_speed(args.speed)?;
    control.set_pitch(args.pitch)?;
    control.set_training(args.training)?;
    control.set_part(part)?;
    control.seek(part.map_or(0, |(from, _)| from))?;
    control.play()
}

/// Write it to a WAV file with no audio device: the same engine, run by `aethergate`'s offline renderer.
fn render(args: &Args, song: Song, path: &str) -> Result<(), String> {
    let rate = song.hertz();
    let whole = part(args, &song)?.is_none();
    let (mut renderer, mut control) = engine::offline(rate, STEP as u32, Join::Smooth)?;
    begin(&mut control, args, song)?;
    let mut sides = [Vec::new(), Vec::new()];
    let mut block = [0.0f32; 2 * STEP];
    let mut stopping = false;
    loop {
        renderer.render(&mut block);
        for frame in block.as_chunks::<2>().0 {
            sides[0].push(frame[0]);
            sides[1].push(frame[1]);
        }
        let mut over = false;
        while let Some(report) = control.report() {
            over |= matches!(report.now, Now::Ended) || (stopping && report.now == Now::Paused);
            if !whole && report.round >= args.rounds && !stopping {
                // It fades out, and then it stands.
                control.pause()?;
                stopping = true;
            }
        }
        if over {
            break;
        }
    }
    let bytes = scriptorium_codec::encode_wav(&sides, rate, scriptorium_codec::SampleFormat::I24)
        .map_err(|e| format!("could not encode the WAV: {e:?}"))?;
    blueprint_testkit::save(path, args.replace, |file| file.write_all(&bytes))?;
    println!("{path}: {:.1} s", sides[0].len() as f64 / f64::from(rate));
    Ok(())
}

/// Play it through the default output device until it is over or a line is typed.
fn play(args: &Args, song: Song) -> Result<(), String> {
    let rate = song.hertz();
    let (process, ready) = engine::deferred(Join::Smooth);
    let mut request = OpenRequest::new(Direction::Output);
    request.rate = Want::Prefer(rate);
    let stream = CpalHost::new()
        .open(&request, process)
        .map_err(|e| format!("could not open the default output device: {e:?}"))?;
    let mut control = ready
        .recv_timeout(Duration::from_secs(5))
        .map_err(|_| "the device opened but the engine was never prepared".to_string())??;
    begin(&mut control, args, song.clone())
        .map_err(|e| format!("{e}. The page in web/ plays a song at any rate."))?;
    println!("playing; press Enter to stop");
    let (typed, line) = mpsc::channel();
    std::thread::spawn(move || {
        let _ = std::io::stdin().lock().read_line(&mut String::new());
        let _ = typed.send(());
    });
    'playing: while line.recv_timeout(Duration::from_millis(50)).is_err() && !stream.is_stopped() {
        // The device can be granted again at another rate. Then there is a new engine, and it needs the song.
        if let Ok(fresh) = ready.try_recv() {
            control = fresh?;
            begin(&mut control, args, song.clone())?;
        }
        while let Some(report) = control.report() {
            eprint!(
                "\r{:7.2} s  {:3.0} %  round {} ",
                report.at / f64::from(rate),
                report.speed * 100.0,
                report.round + 1
            );
            let _ = std::io::stderr().flush();
            if report.now == Now::Ended {
                break 'playing;
            }
        }
    }
    eprintln!();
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
            std::env::temp_dir().join(format!("slow-downer-too-large-{}", std::process::id()));
        std::fs::File::create(&path)
            .and_then(|file| file.set_len(LARGEST + 1))
            .unwrap();
        let answer = bytes_of(path.to_str().unwrap());
        std::fs::remove_file(&path).unwrap();
        assert!(answer.unwrap_err().contains("and the most is"));
    }

    #[test]
    fn numbers_are_read_and_nonsense_is_refused() {
        let good =
            args("song.wav --speed 55 --pitch -3 --part 1.5 3 --faster 5 --up-to 90").unwrap();
        assert_eq!(good.file.as_deref(), Some("song.wav"));
        assert_eq!((good.speed, good.part), (0.55, Some((1.5, 3.0))));
        assert_eq!((good.training.step, good.training.goal), (0.05, 0.9));
        assert_eq!(good.pitch, -3);
        for line in [
            "--speed 10",
            "--speed 101",
            "--speed fast",
            "--pitch 13",
            "--pitch 0.5",
            "--part 3 3",
            "--part 1",
            "--loud",
            "a.wav b.wav",
            "a.wav --run",
        ] {
            assert!(args(line).is_err(), "{line}");
        }
    }
}
