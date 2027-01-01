//! The command line of tracks from disk: play a folder of long files together, write a stretch of them to a WAV file, or run
//! the self-test.

#![forbid(unsafe_code)]

use std::io::{BufRead, BufWriter, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::sync::mpsc;
use std::time::Duration;

use aethergate::{Direction, Host, OpenRequest, Want};
use aethergate_cpal::CpalHost;
use scriptorium_codec::{SampleFormat, Source, WavStream};
use scriptorium_stream::FsSource;
use tracks_from_disk::engine::{self, Control, STEP};
use tracks_from_disk::track::{MOST_TRACKS, Track, open};
use tracks_from_disk::{demo, selftest};

/// Every allocation goes through `runecraft-rt`'s guarded allocator. If the audio callback ever allocates or frees, the
/// program stops at once and says so.
#[global_allocator]
static GUARD: runecraft_rt::alloc_guard::GuardedAlloc = runecraft_rt::alloc_guard::GuardedAlloc;

const HELP: &str = "\
tracks-from-disk: blueprint 36, up to 24 long tracks played from the disk together

USAGE
  tracks-from-disk [folder or files]                    play them together
  tracks-from-disk [folder or files] --render mix.wav   write what would be played to a 24-bit WAV file; no audio device
  tracks-from-disk --self-test                          run the headless checks; exit 0 if all pass

The files are WAV or AIFF, up to 24 at one sample rate, and as long as you like. All begin together. Of a folder, all such
files are taken, by name. Without files there is a song of 24 tracks and an hour, made up while it plays.

OPTIONS
  --at <time>        begin here: seconds, or 59:30, or 1:02:30.5
  --for <seconds>    how much to render; 10 seconds if you do not say
  --replace          write over a file that is there already

WHILE IT PLAYS, type this and Enter
  59:30              go there
  m 3                do not hear track 3, or hear it again
  p                  stop, or play on
  q                  quit
";

#[derive(Debug, Default, PartialEq)]
struct Args {
    help: bool,
    self_test: bool,
    replace: bool,
    files: Vec<String>,
    render: Option<String>,
    at: f64,
    long: Option<f64>,
}

/// Seconds, or minutes and seconds, or hours, minutes and seconds.
fn time(text: &str) -> Result<f64, String> {
    let wrong = || format!("{text} is no time; try 90, 1:30 or 1:02:30.5");
    let mut seconds = 0.0;
    for (n, part) in text.split(':').enumerate() {
        let number = part.parse::<f64>().map_err(|_| wrong())?;
        if n > 2 || !(0.0..=1e6).contains(&number) || (n > 0 && number >= 60.0) {
            return Err(wrong());
        }
        seconds = seconds * 60.0 + number;
    }
    Ok(seconds)
}

fn parse_args(mut args: impl Iterator<Item = String>) -> Result<Args, String> {
    let mut out = Args::default();
    while let Some(arg) = args.next() {
        let mut value = || args.next().ok_or_else(|| format!("{arg} needs a value"));
        match arg.as_str() {
            "--help" | "-h" => out.help = true,
            "--self-test" => out.self_test = true,
            "--replace" => out.replace = true,
            "--render" => out.render = Some(value()?),
            "--at" => out.at = time(&value()?)?,
            "--for" => out.long = Some(time(&value()?)?),
            _ if arg.starts_with('-') => {
                return Err(format!("unknown option {arg}; try --help"));
            }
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
            if args.files.is_empty() {
                let tracks = demo::tracks(demo::MINUTES)?.into_iter();
                let tracks = tracks.map(|(name, paper)| open(&name, paper));
                run(&args, tracks.collect::<Result<_, _>>()?)?;
            } else {
                let paths = files(&args.files)?;
                let tracks = paths.iter().map(|path| {
                    let name = path.file_name().unwrap_or(path.as_os_str());
                    let name = name.to_string_lossy();
                    let file = FsSource::open(path).map_err(|e| format!("{name}: {e}"))?;
                    open(&name, file)
                });
                run(&args, tracks.collect::<Result<_, _>>()?)?;
            }
            Ok(0)
        });
    std::process::exit(done.unwrap_or_else(|error| {
        eprintln!("{error}");
        1
    }));
}

/// These files, and all sound files in these folders.
fn files(names: &[String]) -> Result<Vec<PathBuf>, String> {
    let is_sound = |path: &PathBuf| {
        let end = path.extension().and_then(|end| end.to_str());
        let end = end.map(str::to_ascii_lowercase);
        // Some systems put a file of their own beside each one, with a dot in front of its name.
        let hidden = path
            .file_name()
            .is_some_and(|name| name.to_string_lossy().starts_with('.'));
        !hidden && matches!(end.as_deref(), Some("wav" | "wave" | "aif" | "aiff"))
    };
    let mut found = Vec::new();
    for name in names {
        let path = Path::new(name);
        if !path.is_dir() {
            found.push(path.to_path_buf());
            continue;
        }
        let problem = |e: std::io::Error| format!("{name}: {e}");
        let entries = path.read_dir().map_err(problem)?;
        let paths = entries.map(|entry| entry.map(|entry| entry.path()));
        let mut paths: Vec<PathBuf> = paths.collect::<Result<_, _>>().map_err(problem)?;
        paths.retain(is_sound);
        paths.sort();
        if paths.is_empty() {
            return Err(format!(
                "{name}: there is no WAV or AIFF file in this folder"
            ));
        }
        found.extend(paths);
    }
    if found.len() > MOST_TRACKS {
        let count = found.len();
        return Err(format!(
            "{count} files, and at most {MOST_TRACKS} can be played together"
        ));
    }
    Ok(found)
}

fn run<B: Source + Send + 'static>(args: &Args, tracks: Vec<Track<B>>) -> Result<(), String> {
    for (n, track) in tracks.iter().enumerate() {
        let long = track.frames as f64 / f64::from(track.rate);
        println!("{:2}  {}  {}", n + 1, clock(long), track.name);
    }
    match &args.render {
        Some(path) => render(args, tracks, path),
        None => play(args, tracks),
    }
}

/// Hours, minutes and seconds.
fn clock(seconds: f64) -> String {
    let whole = seconds as u64;
    let (hours, minutes) = (whole / 3_600, whole / 60 % 60);
    format!(
        "{hours}:{minutes:02}:{:04.1}",
        (seconds % 60.0 * 10.0).floor() / 10.0
    )
}

/// Where in the song this time is.
fn frame(control: &Control, seconds: f64) -> u64 {
    (seconds * f64::from(control.rate())).round() as u64
}

/// Write a stretch to a file, a step at a time: it can be longer than the memory.
fn render<B: Source>(args: &Args, tracks: Vec<Track<B>>, path: &str) -> Result<(), String> {
    let (mut renderer, mut control, mut feeding) = engine::offline(tracks, STEP as u32)?;
    let begin = frame(&control, args.at);
    control.jump(begin)?;
    control.play()?;
    let seconds = args.long.unwrap_or(10.0);
    let mut left = frame(&control, seconds).min(control.frames() - begin) as usize;
    // What comes before the place is its rise, and it belongs to it.
    left += control.edge();
    let mut wav =
        WavStream::new(2, control.rate(), SampleFormat::I24).map_err(|e| e.to_string())?;
    let mut block = [0.0; 2 * STEP];
    let mut sides = [[0.0; STEP]; 2];
    let mut bytes = vec![0; STEP * wav.bytes_per_frame()];
    let (mut begun, mut peak) = (false, 0.0_f32);
    blueprint_testkit::save(path, args.replace, |file| {
        let problem = |e: std::io::Error| e.to_string();
        let mut file = BufWriter::new(file);
        file.write_all(wav.header().as_bytes()).map_err(problem)?;
        while left > 0 {
            // Here nobody waits for the sound, so the sound waits for the disk.
            feeding.catch_up()?;
            renderer.render(&mut block);
            while let Some(report) = control.report() {
                begun |= report.plays;
            }
            if !begun {
                continue;
            }
            for (n, pair) in block.as_chunks::<2>().0.iter().enumerate() {
                (sides[0][n], sides[1][n]) = (pair[0], pair[1]);
                peak = peak.max(pair[0].abs()).max(pair[1].abs());
            }
            let frames = left.min(STEP);
            let part = [&sides[0][..frames], &sides[1][..frames]];
            let size = wav.encode(&part, &mut bytes).map_err(|e| e.to_string())?;
            file.write_all(&bytes[..size]).map_err(problem)?;
            left -= frames;
        }
        let (header, closing) = wav.finish();
        file.write_all(closing).map_err(problem)?;
        file.seek(SeekFrom::Start(0)).map_err(problem)?;
        file.write_all(header.as_bytes()).map_err(problem)?;
        file.flush().map_err(problem)
    })?;
    if peak > 1.0 {
        println!("together the tracks are louder than a file can hold, and are cut off there");
    }
    println!("{path}: from {} on", clock(args.at));
    Ok(())
}

/// Play through the default output device until `q` is typed.
fn play<B: Source + Send + 'static>(args: &Args, tracks: Vec<Track<B>>) -> Result<(), String> {
    let (process, mut control, feeding) = engine::player(tracks)?;
    control.jump(frame(&control, args.at))?;
    control.play()?;
    let disk = std::thread::spawn(move || feeding.run(|error| eprintln!("{error}")));
    let mut request = OpenRequest::new(Direction::Output);
    request.rate = Want::Prefer(control.rate());
    let stream = CpalHost::new()
        .open(&request, process)
        .map_err(|e| format!("could not open the default output device: {e:?}"))?;
    println!("a time and Enter goes there; m 3 mutes track 3; p stops and plays; q quits");
    let (typed, lines) = mpsc::channel();
    std::thread::spawn(move || {
        for line in std::io::stdin().lock().lines().map_while(Result::ok) {
            if typed.send(line).is_err() {
                return;
            }
        }
        let _ = typed.send("q".into());
    });
    let (mut muted, mut plays, mut missing) = ([false; MOST_TRACKS], true, 0);
    while !stream.is_stopped() {
        if let Some(rate) = control.granted().filter(|rate| *rate != control.rate()) {
            let own = control.rate();
            return Err(format!(
                "the device runs at {rate} Hz and the tracks are at {own} Hz"
            ));
        }
        let mut last = None;
        while let Some(report) = control.report() {
            last = Some(report);
        }
        if let Some(report) = last {
            plays = report.plays;
            let seconds = report.at.max(0) as f64 / f64::from(control.rate());
            print!("\r{}  ", clock(seconds));
            let _ = std::io::stdout().flush();
        }
        let late: u64 = (0..control.tracks()).map(|track| control.late(track)).sum();
        if late > missing {
            println!(
                "\rthe disk is late: {} frames were not heard",
                late - missing
            );
            missing = late;
        }
        match lines.recv_timeout(Duration::from_millis(50)) {
            Ok(line) if line.trim() == "q" => break,
            Ok(line) => {
                if let Err(error) = obey(&mut control, &line, plays, &mut muted) {
                    println!("{error}");
                }
            }
            Err(_) => {}
        }
    }
    // The readers go with the stream, and the disk's thread ends when they have gone.
    stream.close();
    let _ = disk.join();
    Ok(())
}

/// Do what was typed.
fn obey(control: &mut Control, line: &str, plays: bool, muted: &mut [bool]) -> Result<(), String> {
    let line = line.trim();
    match line.strip_prefix('m').map(str::trim) {
        Some(number) => {
            let track = number.parse::<usize>().ok().and_then(|n| n.checked_sub(1));
            let track = track.ok_or("m and the number of a track")?;
            let now = !muted.get(track).copied().unwrap_or(false);
            control.mute(track, now)?;
            muted[track] = now;
            Ok(())
        }
        None if line == "p" && plays => control.stop(),
        None if line == "p" => control.play(),
        None => {
            let to = frame(control, time(line)?);
            control.jump(to)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn args(line: &str) -> Result<Args, String> {
        parse_args(line.split_whitespace().map(String::from))
    }

    #[test]
    fn times_are_read_and_nonsense_is_refused() {
        for (text, seconds) in [
            ("90", 90.0),
            ("1:30", 90.0),
            ("1:02:30.5", 3_750.5),
            ("0", 0.0),
        ] {
            assert_eq!(time(text), Ok(seconds), "{text}");
        }
        for text in ["", "now", "-1", "1:60", "1:2:3:4", "NaN", "inf", "1:-2"] {
            assert!(time(text).is_err(), "{text}");
        }
        assert_eq!(clock(3_750.55), "1:02:30.5");
    }

    #[test]
    fn options_are_read_and_nonsense_is_refused() {
        let good = args("songs --at 59:30 --for 5 --render mix.wav").unwrap();
        assert_eq!(good.files, ["songs"]);
        assert_eq!((good.at, good.long), (3_570.0, Some(5.0)));
        assert_eq!(good.render.as_deref(), Some("mix.wav"));
        for line in ["--at", "--at soon", "--loud", "--render"] {
            assert!(args(line).is_err(), "{line}");
        }
    }

    #[test]
    fn a_folder_gives_its_sound_files_by_name() {
        let folder = std::env::temp_dir().join(format!("tracks-folder-{}", std::process::id()));
        std::fs::create_dir(&folder).unwrap();
        for name in ["b.WAV", "a.aiff", "notes.txt", "._b.WAV"] {
            std::fs::File::create(folder.join(name)).unwrap();
        }
        let found = files(&[folder.to_string_lossy().into_owned()]);
        std::fs::remove_dir_all(&folder).unwrap();
        let found = found.unwrap();
        let names = found.iter().map(|path| path.file_name().unwrap());
        assert_eq!(names.collect::<Vec<_>>(), ["a.aiff", "b.WAV"]);
    }
}
