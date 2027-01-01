//! The arranger's command line: play or save the demo song, or put your own files on tracks. The timeline to work on by
//! hand is on the page in `web/`.

#![forbid(unsafe_code)]

use std::io::Write;
use std::sync::Arc;
use std::time::Duration;

use aethergate::{Direction, Host, OpenRequest, Want};
use aethergate_cpal::CpalHost;
use arranger::arrangement::{Arrangement, TRACKS};
use arranger::document::{Document, Hold};
use arranger::engine::{self, Now};
use arranger::sound::Sound;
use arranger::{demo, save, selftest};
use scriptorium_codec::SampleFormat;

/// Every allocation goes through `runecraft-rt`'s guarded allocator. If the audio callback ever allocates or frees, the
/// program stops at once and says so.
#[global_allocator]
static GUARD: runecraft_rt::alloc_guard::GuardedAlloc = runecraft_rt::alloc_guard::GuardedAlloc;

const HELP: &str = "\
arranger: blueprint 29, the arranger

USAGE
  arranger [clips] [--again]          play the clips; without any, the demo song
  arranger [clips] --save song.wav    write them to a 24-bit WAV file, with no audio device
  arranger --self-test                run the headless checks; exit 0 if all pass

CLIPS, in order
  --place <track> <second> <file.wav>   put a whole file on track 1 to 5
  --cut <second>                        cut every clip that is there
  --trim <from> <to>                    of the last clip placed, keep only these seconds of the file
  --fade <in> <out>                     fade the last clip placed in and out, in seconds
  --level <dB>                          set the level of the last clip placed, -60 to 12
  --replace                             write over the file of --save if it is there already

Two clips that overlap on one track fade into each other. WAV and AIFF files. The timeline to work on by hand is on the
page: cargo run --release -p arranger-web
";

#[derive(Debug, PartialEq)]
enum Task {
    Place(usize, f64, String),
    Cut(f64),
    Trim(f64, f64),
    Fade(f64, f64),
    Level(f32),
}

#[derive(Debug, Default)]
struct Args {
    help: bool,
    self_test: bool,
    replace: bool,
    again: bool,
    save: Option<String>,
    tasks: Vec<Task>,
}

fn parse_args(mut args: impl Iterator<Item = String>) -> Result<Args, String> {
    let mut out = Args::default();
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
            "--again" => out.again = true,
            "--place" => {
                let track = number(1.0, TRACKS as f64)? as usize - 1;
                let second = number(0.0, 3_600.0)?;
                out.tasks.push(Task::Place(track, second, value()?));
            }
            "--cut" => out.tasks.push(Task::Cut(number(0.0, 3_600.0)?)),
            "--trim" => {
                let (from, to) = (number(0.0, 3_600.0)?, number(0.0, 3_600.0)?);
                if to <= from {
                    return Err("--trim needs a beginning and a later end".into());
                }
                out.tasks.push(Task::Trim(from, to));
            }
            "--fade" => {
                let fade = Task::Fade(number(0.0, 3_600.0)?, number(0.0, 3_600.0)?);
                out.tasks.push(fade);
            }
            "--level" => out.tasks.push(Task::Level(number(-60.0, 12.0)? as f32)),
            "--save" => out.save = Some(value()?),
            other => return Err(format!("unknown option {other}; try --help")),
        }
    }
    let needs_a_clip = |task: &Task| !matches!(task, Task::Place(..));
    if out.tasks.first().is_some_and(needs_a_clip) {
        return Err("place a clip first, with --place".into());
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
            let (song, rate) = arrange(&args.tasks)?;
            list(&song, rate);
            match &args.save {
                Some(path) => {
                    let bytes = save::wav(&song, rate, SampleFormat::I24)?;
                    blueprint_testkit::save(path, args.replace, |file| file.write_all(&bytes))?;
                    println!("saved {path}");
                }
                None => play(&song, rate, args.again)?,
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
    let problem = |e: std::io::Error| format!("{name}: {e}");
    let size = std::fs::metadata(name).map_err(problem)?.len();
    if size > LARGEST {
        return Err(format!(
            "{name}: it has {size} bytes, and the most is {LARGEST}"
        ));
    }
    std::fs::read(name).map_err(problem)
}

/// Do every task. The first file gives the sample rate, and the others are converted to it.
fn arrange(tasks: &[Task]) -> Result<(Arc<Arrangement>, u32), String> {
    if tasks.is_empty() {
        return Ok((Arc::new(demo::song(&demo::sounds())), demo::RATE));
    }
    let mut document = Document::default();
    let (mut rate, mut last, mut files) = (0, 0, 0);
    for task in tasks {
        let frames = |second: f64| (second * f64::from(rate)).round() as isize;
        let mut drag = |hold: Hold, by: isize| {
            document.grab(last, hold);
            document.drag(by, 0);
            document.release();
        };
        match task {
            Task::Place(track, second, file) => {
                let mut sound = Sound::read(bytes_of(file)?).map_err(|e| format!("{file}: {e}"))?;
                if rate == 0 {
                    rate = sound.hertz();
                } else if rate != sound.hertz() {
                    sound = sound.converted(rate)?;
                }
                files += 1;
                (sound.id, sound.name) = (files, file.clone());
                let start = (second * f64::from(rate)).round() as usize;
                last = document
                    .place(Arc::new(sound), *track, start)
                    .ok_or_else(|| format!("{file} does not fit there"))?;
            }
            Task::Trim(from, to) => {
                let clip = document.arrangement().clip(last);
                let (start, long) = clip.map_or((0, 0), |c| (c.start, c.clip.frames as isize));
                document.grab(last, Hold::End);
                document.drag(frames(*to) - long, 0);
                document.release();
                document.grab(last, Hold::Beginning);
                document.drag(frames(*from), 0);
                document.release();
                // It stays where it was placed.
                let now = document.arrangement().clip(last).map_or(0, |c| c.start);
                document.grab(last, Hold::Clip);
                document.drag(start as isize - now as isize, 0);
                document.release();
            }
            Task::Fade(rise, fall) => {
                drag(Hold::FadeIn, frames(*rise));
                drag(Hold::FadeOut, -frames(*fall));
            }
            Task::Level(level) => {
                document.set_level(last, *level);
            }
            Task::Cut(second) => {
                let at = frames(*second).unsigned_abs();
                if document.cut(None, at).is_none() {
                    println!("nothing to cut at {second} s");
                }
            }
        }
    }
    Ok((Arc::clone(document.arrangement()), rate))
}

fn list(song: &Arrangement, rate: u32) {
    let seconds = |frames: usize| frames as f64 / f64::from(rate);
    println!("track   from      to  sound");
    for placed in song.clips() {
        println!(
            "{:>5} {:>6.2} {:>7.2}  {}",
            placed.track + 1,
            seconds(placed.start),
            seconds(placed.end()),
            placed.clip.source.name
        );
    }
}

/// Play it through the default output device until it is over.
fn play(song: &Arc<Arrangement>, rate: u32, again: bool) -> Result<(), String> {
    let (process, ready) = engine::deferred();
    let mut request = OpenRequest::new(Direction::Output);
    request.rate = Want::Prefer(rate);
    let stream = CpalHost::new()
        .open(&request, process)
        .map_err(|e| format!("could not open the default output device: {e:?}"))?;
    let mut wait = Duration::from_secs(5);
    let mut control = None;
    let mut warned = false;
    while !stream.is_stopped() {
        // The device can be granted again at another rate. Then there is a new engine, and it begins again.
        if let Ok(mut fresh) = ready.recv_timeout(wait) {
            let shown = if fresh.rate() == rate {
                Arc::clone(song)
            } else {
                println!("converted to the device's {} Hz to play", fresh.rate());
                whole(song, rate, fresh.rate())?
            };
            fresh.show(shown)?;
            fresh.set_again(again)?;
            fresh.play(0)?;
            control = Some(fresh);
        }
        let control = control
            .as_mut()
            .ok_or("the device opened but the engine was never prepared")?;
        wait = Duration::from_millis(20);
        while let Some(report) = control.report() {
            match report.now {
                Now::Playing => {}
                Now::TooLoud if warned => {}
                Now::TooLoud => {
                    warned = true;
                    println!(
                        "too loud: lower some clips with --level, or save it, which turns all of it down"
                    );
                }
                Now::Stopped | Now::Ended => {
                    // What was rendered last is still on its way to the loudspeaker.
                    std::thread::sleep(Duration::from_millis(300));
                    stream.close();
                    return Ok(());
                }
            }
        }
    }
    Err("the device stopped".into())
}

/// The whole song as one clip at another sample rate.
fn whole(song: &Arrangement, rate: u32, wanted: u32) -> Result<Arc<Arrangement>, String> {
    let mut samples = [vec![0.0; song.frames()], vec![0.0; song.frames()]];
    let [left, right] = &mut samples;
    song.read(0, left, right);
    let mut sound = Sound::with_room(rate, 2, song.frames());
    sound.push([left, right]);
    let mut document = Document::default();
    document
        .place(Arc::new(sound.converted(wanted)?), 0, 0)
        .ok_or("the song is too long")?;
    Ok(Arc::clone(document.arrangement()))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn args(line: &str) -> Result<Args, String> {
        parse_args(line.split_whitespace().map(String::from))
    }

    #[test]
    fn a_file_that_is_too_large_is_refused_before_it_is_read() {
        let path = std::env::temp_dir().join(format!("arranger-too-large-{}", std::process::id()));
        std::fs::File::create(&path)
            .and_then(|file| file.set_len(LARGEST + 1))
            .unwrap();
        let answer = bytes_of(path.to_str().unwrap());
        std::fs::remove_file(&path).unwrap();
        assert!(answer.unwrap_err().contains("and the most is"));
    }

    #[test]
    fn clips_are_read_in_order_and_nonsense_is_refused() {
        let good = args("--place 2 1.5 a.wav --fade 0.5 1 --cut 3 --level -6 --again").unwrap();
        assert_eq!(
            good.tasks,
            [
                Task::Place(1, 1.5, "a.wav".into()),
                Task::Fade(0.5, 1.0),
                Task::Cut(3.0),
                Task::Level(-6.0),
            ]
        );
        for line in [
            "--place 0 0 a.wav",
            "--place 6 0 a.wav",
            "--place 1 0",
            "--cut 3",
            "--place 1 0 a.wav --trim 3 2",
            "--place 1 0 a.wav --level loud",
            "a.wav",
        ] {
            assert!(args(line).is_err(), "{line}");
        }
    }
}
