//! The player's command line: play files through the default device, write what would be played to a WAV file, or run the
//! self-test.

#![forbid(unsafe_code)]

use std::io::{BufRead, Write};
use std::sync::mpsc;
use std::time::Duration;

use aethergate::{Direction, Host, OpenRequest};
use aethergate_cpal::CpalHost;
use cantrips::sampler::Source;
use media_player::engine::{self, Control, Now, Report};
use media_player::track::Track;
use media_player::{demo, selftest};

/// Every allocation goes through `runecraft-rt`'s guarded allocator. If the audio callback ever allocates or frees, the
/// program stops at once and says so.
#[global_allocator]
static GUARD: runecraft_rt::alloc_guard::GuardedAlloc = runecraft_rt::alloc_guard::GuardedAlloc;

const HELP: &str = "\
media-player: blueprint 03, the media player

USAGE
  media-player                        play the three demo pieces
  media-player one.wav two.aiff       play these files, one after another with no gap
  media-player --render all.wav ...   write what would be played to a WAV file; no audio device
  media-player --self-test            run the headless checks; exit 0 if all pass

OPTIONS
  --even             make all files equally loud (-16 LUFS)
  --replace          write over a file that is there already

WHILE IT PLAYS, type a letter and Enter
  p                  pause, or play on
  n, b               the next file, the one before
  s 83.5             go to second 83.5
  l 10 14.2          repeat from second 10 to second 14.2; l alone ends it
  q                  quit
";

#[derive(Default)]
struct Args {
    help: bool,
    self_test: bool,
    replace: bool,
    even: bool,
    render: Option<String>,
    files: Vec<String>,
}

fn parse_args(mut args: impl Iterator<Item = String>) -> Result<Args, String> {
    let mut out = Args::default();
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--help" | "-h" => out.help = true,
            "--self-test" => out.self_test = true,
            "--replace" => out.replace = true,
            "--even" => out.even = true,
            "--render" => out.render = Some(args.next().ok_or("--render needs a file name")?),
            other if other.starts_with("--") => {
                return Err(format!("unknown option {other}; try --help"));
            }
            _ => out.files.push(arg),
        }
    }
    Ok(out)
}

/// What a person can type while it plays.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Typed {
    Toggle,
    Next,
    Back,
    Seek(f64),
    Loop(Option<(f64, f64)>),
    Quit,
}

fn typed(line: &str) -> Option<Typed> {
    let words: Vec<&str> = line.split_whitespace().collect();
    let seconds = |text: &str| text.parse().ok().filter(|s| (0.0..1e6).contains(s));
    match words[..] {
        ["p"] => Some(Typed::Toggle),
        ["n"] => Some(Typed::Next),
        ["b"] => Some(Typed::Back),
        ["s", to] => Some(Typed::Seek(seconds(to)?)),
        ["l"] => Some(Typed::Loop(None)),
        ["l", from, to] => Some(Typed::Loop(Some((seconds(from)?, seconds(to)?)))),
        ["q"] => Some(Typed::Quit),
        _ => None,
    }
}

/// A file ready to play.
struct Item {
    name: String,
    track: Track,
    gain: f32,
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
            let items = read(&args)?;
            match &args.render {
                Some(path) => render(&items, path, args.replace)?,
                None => play(&items)?,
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

/// Read every file. One that cannot be played is named and left out.
fn read(args: &Args) -> Result<Vec<Item>, String> {
    let mut items = Vec::new();
    let mut take = |name: String, bytes: Result<Vec<u8>, String>| {
        match bytes.and_then(Track::read) {
            Ok((track, scan)) => {
                println!(
                    "{:>2}  {name}: {}, {} Hz, {:.1} LUFS",
                    items.len() + 1,
                    clock(track.frames(), track.hertz()),
                    track.hertz(),
                    scan.loudness()
                );
                let gain = if args.even { scan.even_gain() } else { 1.0 };
                items.push(Item { name, track, gain });
            }
            Err(error) => eprintln!("    {name}: {error}"),
        };
    };
    for file in &args.files {
        take(file.clone(), bytes_of(file));
    }
    if args.files.is_empty() {
        for (name, file) in demo::NAMES.iter().zip(demo::files()) {
            take(name.to_string(), Ok(file));
        }
    }
    if items.is_empty() {
        return Err("there is nothing to play".into());
    }
    Ok(items)
}

fn clock(frames: usize, rate: u32) -> String {
    let seconds = frames / rate as usize;
    format!("{}:{:02}", seconds / 60, seconds % 60)
}

/// Make item `at` the track, with the one after it to follow.
fn cue(control: &mut Control, items: &[Item], at: usize) -> Result<(), String> {
    control.switch(at as u32, items[at].gain, 0)?;
    follow(control, items, at)
}

fn follow(control: &mut Control, items: &[Item], at: usize) -> Result<(), String> {
    match items.get(at + 1) {
        Some(next) => control.set_next(at as u32 + 1, next.gain),
        None => Ok(()),
    }
}

/// Write all files, one after another, to a WAV file with no audio device: the same engine, run by `aethergate`'s offline
/// renderer.
fn render(items: &[Item], path: &str, replace: bool) -> Result<(), String> {
    const RATE: u32 = 48_000;
    const BLOCK: usize = 256;
    let (mut renderer, mut control) = engine::offline(RATE, BLOCK as u32)?;
    for (n, item) in items.iter().enumerate() {
        control.add(n as u32, item.track.clone());
    }
    cue(&mut control, items, 0)?;
    control.play()?;
    let mut channels = [Vec::new(), Vec::new()];
    let mut block = [0.0f32; 2 * BLOCK];
    let end = loop {
        renderer.render(&mut block);
        for frame in block.as_chunks::<2>().0 {
            channels[0].push(frame[0]);
            channels[1].push(frame[1]);
        }
        let mut end = None;
        while let Some(Report { now, id, frame, .. }) = control.report() {
            match now {
                Now::Ended => end = Some(frame as usize),
                Now::Playing if id > 0 => follow(&mut control, items, id as usize)?,
                _ => {}
            }
        }
        if let Some(end) = end {
            break end;
        }
    };
    let [left, right] = &channels;
    let bytes = scriptorium_codec::encode_wav(
        &[&left[..end], &right[..end]],
        RATE,
        scriptorium_codec::SampleFormat::I24,
    )
    .map_err(|e| format!("could not encode the WAV: {e:?}"))?;
    blueprint_testkit::save(path, replace, |file| file.write_all(&bytes))?;
    println!("{path}: {}", clock(end, RATE));
    Ok(())
}

/// Play the files through the default output device until the last one is over or `q` is typed.
fn play(items: &[Item]) -> Result<(), String> {
    let (process, ready) = engine::deferred();
    let stream = CpalHost::new()
        .open(&OpenRequest::new(Direction::Output), process)
        .map_err(|e| format!("could not open the default output device: {e:?}"))?;
    let mut control = ready
        .recv_timeout(Duration::from_secs(5))
        .map_err(|_| "the device opened but the engine was never prepared".to_string())?;
    let begin = |control: &mut Control, at: usize| {
        for (n, item) in items.iter().enumerate() {
            control.add(n as u32, item.track.clone());
        }
        cue(control, items, at)?;
        control.play()
    };
    begin(&mut control, 0)?;
    println!("\np pause, n next, b back, s 30 go to 0:30, l 10 14 repeat, q quit");

    let (lines, line) = mpsc::channel();
    std::thread::spawn(move || {
        for text in std::io::stdin().lock().lines().map_while(Result::ok) {
            let _ = lines.send(text);
        }
    });
    let (mut at, mut playing) = (0, true);
    let mut shown = None;
    while !stream.is_stopped() {
        // The device can be granted again at another rate. Then there is a new engine, and it needs the files.
        if let Ok(fresh) = ready.try_recv() {
            control = fresh;
            begin(&mut control, at)?;
        }
        while let Some(report) = control.report() {
            playing = report.now == Now::Playing;
            if report.now == Now::Ended && at + 1 == items.len() {
                // What was rendered last is still on its way to the loudspeaker.
                std::thread::sleep(Duration::from_millis(300));
                stream.close();
                return Ok(());
            }
            if report.id as usize != at {
                at = report.id as usize;
                follow(&mut control, items, at)?;
            }
        }
        if shown != Some(at) {
            println!("playing {}", items[at].name);
            shown = Some(at);
        }
        let Ok(text) = line.recv_timeout(Duration::from_millis(20)) else {
            continue;
        };
        let frame = |seconds: f64| (seconds * f64::from(items[at].track.hertz())) as usize;
        match typed(&text) {
            Some(Typed::Toggle) if playing => control.pause()?,
            Some(Typed::Toggle) => control.play()?,
            Some(Typed::Next) if at + 1 < items.len() => cue(&mut control, items, at + 1)?,
            Some(Typed::Next) => println!("this is the last file"),
            Some(Typed::Back) => cue(&mut control, items, at.saturating_sub(1))?,
            Some(Typed::Seek(to)) => control.seek(frame(to))?,
            Some(Typed::Loop(stretch)) => {
                control.set_loop(stretch.map(|(from, to)| (frame(from), frame(to))))?;
            }
            Some(Typed::Quit) => break,
            None => println!("p, n, b, s <second>, l <from> <to>, l, q"),
        }
    }
    stream.close();
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_file_that_is_too_large_is_refused_before_it_is_read() {
        let path =
            std::env::temp_dir().join(format!("media-player-too-large-{}", std::process::id()));
        std::fs::File::create(&path)
            .and_then(|file| file.set_len(LARGEST + 1))
            .unwrap();
        let answer = bytes_of(path.to_str().unwrap());
        std::fs::remove_file(&path).unwrap();
        assert!(answer.unwrap_err().contains("and the most is"));
    }

    #[test]
    fn options_and_files_are_told_apart() {
        let args = |line: &str| parse_args(line.split_whitespace().map(String::from));
        let some = args("a.wav --even b.aif --render out.wav").unwrap();
        assert_eq!(some.files, ["a.wav", "b.aif"]);
        assert!(some.even && some.render.as_deref() == Some("out.wav"));
        assert!(args("--render").is_err() && args("--loud").is_err());
    }

    #[test]
    fn what_is_typed_is_understood_or_refused() {
        assert_eq!(typed(" p "), Some(Typed::Toggle));
        assert_eq!(typed("s 83.5"), Some(Typed::Seek(83.5)));
        assert_eq!(typed("l 1 2.5"), Some(Typed::Loop(Some((1.0, 2.5)))));
        assert_eq!(typed("l"), Some(Typed::Loop(None)));
        for line in ["", "s", "s -1", "s NaN", "l 3", "x"] {
            assert_eq!(typed(line), None, "{line}");
        }
    }
}
