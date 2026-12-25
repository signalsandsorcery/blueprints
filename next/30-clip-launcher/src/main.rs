//! The launcher's command line: press clips and scenes on the keyboard while they play, play a written performance, or
//! save one. The grid to press with a finger is on the page in `web/`.

#![forbid(unsafe_code)]

use std::io::{BufRead, Write};
use std::sync::{Arc, mpsc};
use std::time::Duration;

use aethergate::{Direction, Host, OpenRequest, Stream, Want};
use aethergate_cpal::CpalHost;
use clip_launcher::engine::{self, Control, What};
use clip_launcher::loops::{self, RATE, SCENE_NAMES, TEMPO, TRACK_NAMES};
use clip_launcher::performance::{self, DEMO, Performance, SampleFormat, press};
use clip_launcher::selftest;
use clip_launcher::set::{BEATS, Set, TRACKS};

/// Every allocation goes through `runecraft-rt`'s guarded allocator. If the audio callback ever allocates or frees, the
/// program stops at once and says so.
#[global_allocator]
static GUARD: runecraft_rt::alloc_guard::GuardedAlloc = runecraft_rt::alloc_guard::GuardedAlloc;

const HELP: &str = "\
clip-launcher: blueprint 30, the clip launcher

USAGE
  clip-launcher                       play by hand: type what to press, and Enter
  clip-launcher --demo                play a performance that comes with it
  clip-launcher --play \"1:1 5:c2\"     play your own: scene 1 on bar 1, the clip of track C and scene 2 on bar 5
  clip-launcher --self-test           run the headless checks; exit 0 if all pass

OPTIONS
  --tempo <beats a minute>            40 to 240; 112 if you say nothing
  --save <file.wav>                   with --demo or --play: write it to a 24-bit WAV file, with no audio device
  --replace                           write over a file that is there already

PRESSES
  2    start scene 2                  c2   start one clip: track C, scene 2
  -    end everything on the bar      c-   end track C on the bar
  .    silence now                    c.   track C goes on as it is
";

const BY_HAND: &str = "\
Type a press and Enter. 2: a scene. c2: a clip. c-: end a track. -: end all. .: silence now.
save <file.wav> writes what you have played, q ends.";

#[derive(Debug, Default, PartialEq)]
struct Args {
    help: bool,
    self_test: bool,
    replace: bool,
    tempo: Option<f64>,
    play: Option<String>,
    save: Option<String>,
}

fn parse_args(mut args: impl Iterator<Item = String>) -> Result<Args, String> {
    let mut out = Args::default();
    while let Some(arg) = args.next() {
        let mut value = || args.next().ok_or_else(|| format!("{arg} needs a value"));
        match arg.as_str() {
            "--help" | "-h" => out.help = true,
            "--self-test" => out.self_test = true,
            "--replace" => out.replace = true,
            "--demo" => out.play = Some(DEMO.into()),
            "--play" => out.play = Some(value()?),
            "--save" => out.save = Some(value()?),
            "--tempo" => {
                let text = value()?;
                let tempo = text.parse();
                out.tempo = Some(tempo.map_err(|_| format!("--tempo takes a number, not {text}"))?);
            }
            other => return Err(format!("unknown option {other}; try --help")),
        }
    }
    if out.save.is_some() && out.play.is_none() {
        return Err("--save needs --demo or --play".into());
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
            let tempo = args.tempo.unwrap_or(TEMPO);
            match (&args.play, &args.save) {
                (Some(text), Some(path)) => {
                    let set = Arc::new(loops::set(RATE, tempo)?);
                    save(
                        &set,
                        &Performance::read(text, set.clock())?,
                        0,
                        path,
                        args.replace,
                    )?;
                }
                (text, _) => play(tempo, text.as_deref())?,
            }
            Ok(0)
        });
    std::process::exit(done.unwrap_or_else(|error| {
        eprintln!("{error}");
        1
    }));
}

fn save(
    set: &Arc<Set>,
    played: &Performance,
    now: u64,
    path: &str,
    replace: bool,
) -> Result<(), String> {
    let bytes = performance::wav(set, played, now, SampleFormat::I24)?;
    blueprint_testkit::save(path, replace, |file| file.write_all(&bytes))?;
    println!("saved {path}");
    Ok(())
}

fn show(set: &Set) {
    print!("{:>11}", "");
    for (track, name) in TRACK_NAMES.iter().enumerate() {
        print!("  {} {name:<9}", letter(track));
    }
    println!();
    for (scene, row) in SCENE_NAMES.iter().enumerate() {
        print!("{:>3} {row:<7}", scene + 1);
        for track in 0..TRACKS {
            let name = set.cell(track, scene).map_or("·", |cell| &cell.name);
            print!("  {name:<11}");
        }
        println!();
    }
}

fn letter(track: usize) -> char {
    (b'A' + track as u8) as char
}

/// The device with the engine in it, and everything that belongs to one grant of it.
struct Playing {
    control: Control,
    set: Arc<Set>,
    played: Performance,
    /// The number of the bar that plays, from 1.
    bar: u64,
}

impl Playing {
    fn new(mut control: Control, tempo: f64) -> Result<Playing, String> {
        let set = Arc::new(loops::set(control.rate(), tempo)?);
        control.use_set(Arc::clone(&set))?;
        Ok(Playing {
            control,
            set,
            played: Performance::default(),
            bar: 1,
        })
    }

    /// Read what has happened, and say it. True when nothing plays any more.
    fn listen(&mut self) -> bool {
        let mut rest = false;
        while let Some(report) = self.control.report() {
            self.played.hear(&report);
            let place = |track: usize, scene: usize| {
                let name = self.set.cell(track, scene).map_or("", |cell| &cell.name);
                format!("{}{} {name}", letter(track), scene + 1)
            };
            match report.what {
                What::Beat(beat) if beat.is_multiple_of(BEATS) => {
                    self.bar = beat / BEATS + 1;
                }
                What::Waits { track, scene, at } if at > report.frame => {
                    let seconds = (at - report.frame) as f64 / f64::from(self.set.clock().rate());
                    let what = match scene {
                        Some(scene) => format!("{} waits", place(track, scene)),
                        None => format!("track {} waits for its end", letter(track)),
                    };
                    println!("  {what}: {seconds:.2} s");
                }
                What::Left(track) => println!("  track {} goes on as it is", letter(track)),
                What::Began {
                    track,
                    scene,
                    first: true,
                    ..
                } => {
                    println!("bar {:>3}  {} plays", self.bar, place(track, scene));
                }
                What::Ended(track) => println!("         track {} is silent", letter(track)),
                What::Rest => rest = true,
                _ => {}
            }
        }
        rest
    }
}

/// Play through the default output device: what is written, or what is typed.
fn play(tempo: f64, text: Option<&str>) -> Result<(), String> {
    // Refused before a device is opened.
    let set = loops::set(RATE, tempo)?;
    if let Some(text) = text {
        Performance::read(text, set.clock())?;
    }
    show(&set);
    let (process, ready) = engine::deferred();
    let mut request = OpenRequest::new(Direction::Output);
    request.rate = Want::Prefer(RATE);
    let stream = CpalHost::new()
        .open(&request, process)
        .map_err(|e| format!("could not open the default output device: {e:?}"))?;
    let typed = text.is_none().then(typed);
    if typed.is_some() {
        println!("{BY_HAND}");
    }
    let mut playing: Option<Playing> = None;
    let mut steps = Vec::new().into_iter().peekable();
    let mut wait = Duration::from_secs(5);
    while !stream.is_stopped() {
        // The device can be granted again at another rate. Then there is a new engine, and it begins again.
        if let Ok(fresh) = ready.recv_timeout(wait) {
            let fresh = Playing::new(fresh, tempo)?;
            if let Some(text) = text {
                let written = Performance::read(text, fresh.set.clock())?;
                steps = written.steps().to_vec().into_iter().peekable();
            }
            playing = Some(fresh);
        }
        let playing = playing
            .as_mut()
            .ok_or("the device opened but the engine was never prepared")?;
        wait = Duration::from_millis(5);
        let rest = playing.listen();
        // What stands on bar 1 begins it. Everything else counts from there.
        let begun = !playing.played.steps().is_empty();
        let gone = playing.played.frames(playing.control.now());
        while let Some(step) = steps.next_if(|step| step.frame == 0 || begun && step.frame <= gone)
        {
            playing.control.press(step.act)?;
        }
        if let Some(typed) = &typed {
            loop {
                match typed.try_recv() {
                    Ok(line) if !by_hand(playing, line.trim()) => return finish(stream),
                    Ok(_) => {}
                    Err(mpsc::TryRecvError::Empty) => break,
                    Err(mpsc::TryRecvError::Disconnected) => return finish(stream),
                }
            }
        } else if rest && steps.peek().is_none() {
            return finish(stream);
        }
    }
    Err("the device stopped".into())
}

/// The lines that are typed. Reading them waits, so it has a thread of its own.
fn typed() -> mpsc::Receiver<String> {
    let (line, lines) = mpsc::channel();
    std::thread::spawn(move || {
        for text in std::io::stdin().lock().lines().map_while(Result::ok) {
            if line.send(text).is_err() {
                break;
            }
        }
    });
    lines
}

/// Do what a line says. False if it was the last one.
fn by_hand(playing: &mut Playing, line: &str) -> bool {
    if line == "q" {
        return false;
    }
    for word in line
        .strip_prefix("save ")
        .map_or(line, |_| "")
        .split_whitespace()
    {
        let done = match press(&word.to_lowercase()) {
            Some(act) => playing.control.press(act).map_err(Into::into),
            None => Err(format!("{word} is not a press")),
        };
        if let Err(error) = done {
            println!("{error}");
        }
    }
    if let Some(path) = line.strip_prefix("save ") {
        let now = playing.control.now();
        let (path, replace) = match path.trim().strip_prefix("--replace ") {
            Some(path) => (path.trim(), true),
            None => (path.trim(), false),
        };
        if let Err(error) = save(&playing.set, &playing.played, now, path, replace) {
            println!("{error}");
        }
    }
    true
}

fn finish(stream: Stream) -> Result<(), String> {
    // What was rendered last is still on its way to the loudspeaker.
    std::thread::sleep(Duration::from_millis(300));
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
    fn options_are_read_and_nonsense_is_refused() {
        let good = args("--tempo 97.3 --play 1:1 --save a.wav").unwrap();
        assert_eq!(good.tempo, Some(97.3));
        assert_eq!(good.play.as_deref(), Some("1:1"));
        assert_eq!(good.save.as_deref(), Some("a.wav"));
        for line in ["--tempo fast", "--tempo", "--save a.wav", "--play", "c2"] {
            assert!(args(line).is_err(), "{line}");
        }
    }

    #[test]
    fn the_grid_fits_its_letters() {
        assert_eq!((letter(0), letter(TRACKS - 1)), ('A', 'E'));
    }

    /// The keyboard's side of it, with no device.
    #[test]
    fn what_is_typed_is_played_and_written_down() {
        let (mut renderer, control) = engine::offline(48_000, 512).unwrap();
        let mut playing = Playing::new(control, 120.0).unwrap();
        let mut render = |playing: &mut Playing, bars: usize| {
            let mut block = vec![0.0; 2 * 96_000 * bars];
            renderer.render(&mut block);
            playing.listen()
        };
        assert!(by_hand(&mut playing, "2"));
        assert!(!render(&mut playing, 3));
        assert_eq!(playing.bar, 3);
        // Nonsense and an empty cell are said and change nothing.
        assert!(by_hand(&mut playing, "A1 x C-  b2"));
        assert!(!render(&mut playing, 1));
        assert_eq!(playing.played.steps().len(), 3);
        assert!(by_hand(&mut playing, "-"));
        assert!(render(&mut playing, 1));
        assert!(!by_hand(&mut playing, "q"));
    }
}
