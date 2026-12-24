//! The command line: a folder of songs in, the same songs out at the target, and the report beside them.

#![forbid(unsafe_code)]

use std::collections::BTreeSet;
use std::fs;
use std::path::{Component, Path, PathBuf};

use mastering_command_line::master::{Mastered, Measure, master, measure, run, together};
use mastering_command_line::report::{Outline, Song, page, table};
use mastering_command_line::sound::{Sound, Writer};
use mastering_command_line::target::{BUILT_IN, FIRST_CHOICE, Target, parse};
use mastering_command_line::{demo, selftest};
use scriptorium_codec::SampleFormat;

const HELP: &str = "\
mastering-command-line: blueprint 15, songs at one loudness and under one peak level

USAGE
  mastering-command-line <songs> <out>   master every WAV and AIFF file in the folder <songs> into the folder <out>
  mastering-command-line --demo <out>    the same with three songs of its own
  mastering-command-line --self-test     run the headless checks; exit 0 if all pass

  <songs> can be one file as well. Your songs are only read. Then open report.html in <out>: see each song before and
  after, and switch between the two while it plays.

HOW LOUD
  --target strong              soft, even, strong or dense; strong if not said
  --loudness -14 --peak -1     your own numbers: LUFS, and the highest true peak in dBTP
  --targets my.txt             your own list of names and numbers
  --print-targets              print the built-in list, to begin your own with
  --limit 6                    the limiter may turn a peak down by at most this many dB (0 to 24). A song that would need
                               more stays softer, and the report says so
  --album                      the loudest song gets the target; the others stay as much softer as they were

FILES
  --bits 24                    16, 24 or 32 (floats)
  --replace                    write over songs that are already in <out>
";

#[derive(Debug, PartialEq)]
struct Args {
    help: bool,
    self_test: bool,
    print_targets: bool,
    demo: bool,
    folders: Vec<String>,
    target: String,
    targets: Option<String>,
    loudness: Option<f32>,
    peak: Option<f32>,
    limit: f32,
    album: bool,
    format: SampleFormat,
    replace: bool,
}

fn parse_args(mut args: impl Iterator<Item = String>) -> Result<Args, String> {
    let mut out = Args {
        help: false,
        self_test: false,
        print_targets: false,
        demo: false,
        folders: Vec::new(),
        target: FIRST_CHOICE.into(),
        targets: None,
        loudness: None,
        peak: None,
        limit: 6.0,
        album: false,
        format: SampleFormat::I24,
        replace: false,
    };
    while let Some(arg) = args.next() {
        let mut value = || args.next().ok_or(format!("{arg} needs a value"));
        let number = |text: String| {
            let number = text.parse::<f32>();
            number.map_err(|_| format!("{arg} {text}: a number"))
        };
        match arg.as_str() {
            "--help" | "-h" => out.help = true,
            "--self-test" => out.self_test = true,
            "--print-targets" => out.print_targets = true,
            "--demo" => out.demo = true,
            "--target" => out.target = value()?,
            "--targets" => out.targets = Some(value()?),
            "--loudness" => out.loudness = Some(number(value()?)?),
            "--peak" => out.peak = Some(number(value()?)?),
            "--limit" => {
                out.limit = number(value()?)?;
                if !(0.0..=24.0).contains(&out.limit) {
                    return Err(format!("--limit {}: 0 to 24 dB", out.limit));
                }
            }
            "--album" => out.album = true,
            "--bits" => {
                out.format = match value()?.as_str() {
                    "16" => SampleFormat::I16,
                    "24" => SampleFormat::I24,
                    "32" => SampleFormat::F32,
                    other => return Err(format!("--bits {other}: 16, 24 or 32")),
                }
            }
            "--replace" => out.replace = true,
            other if other.starts_with("--") => {
                return Err(format!("unknown option {other}; try --help"));
            }
            _ => out.folders.push(arg),
        }
    }
    Ok(out)
}

fn main() {
    let done = parse_args(std::env::args().skip(1)).and_then(|args| {
        if args.help || (args.folders.is_empty() && !args.self_test && !args.print_targets) {
            print!("{HELP}");
            return Ok(0);
        }
        if args.print_targets {
            print!("{BUILT_IN}");
            return Ok(0);
        }
        if args.self_test {
            let report = selftest::run();
            print!("{}", report.render());
            return Ok(report.exit_code());
        }
        work(&args)
    });
    std::process::exit(done.unwrap_or_else(|error| {
        eprintln!("{error}");
        1
    }));
}

/// The target that was asked for.
fn target(args: &Args) -> Result<Target, String> {
    let (list, name) = match &args.targets {
        Some(file) => (read_text(file)?, file.as_str()),
        None => (BUILT_IN.to_string(), "the built-in list"),
    };
    let list = parse(&list).map_err(|e| format!("{name}, {e}"))?;
    let named = list.iter().find(|(name, _)| *name == args.target);
    let own = args.loudness.zip(args.peak);
    let target = match (named, own) {
        (_, Some((loudness, peak))) => Target { loudness, peak },
        (Some((_, target)), None) => Target {
            loudness: args.loudness.unwrap_or(target.loudness),
            peak: args.peak.unwrap_or(target.peak),
        },
        (None, None) => {
            let names: Vec<&str> = list.iter().map(|(name, _)| name.as_str()).collect();
            return Err(format!(
                "no target {} in {name}; there are {}",
                args.target,
                names.join(", ")
            ));
        }
    };
    Target::new(target.loudness, target.peak)
}

fn read_text(file: &str) -> Result<String, String> {
    fs::read_to_string(file).map_err(|e| format!("{file}: {e}"))
}

/// A song that is to be mastered.
struct Job {
    from: PathBuf,
    /// The name of the file to write.
    name: String,
    before: Measure,
    largest: f32,
}

/// Master all songs. Gives the program's exit code: 0 only if every song was done.
fn work(args: &Args) -> Result<i32, String> {
    let target = target(args)?;
    let (songs, out) = match (&args.folders[..], args.demo) {
        ([out], true) => {
            let songs = Path::new(out).join("songs");
            make(&songs)?;
            for (name, bytes) in demo::songs() {
                write(&songs.join(name), &bytes)?;
            }
            (songs, Path::new(out).join("mastered"))
        }
        ([songs, out], false) => (PathBuf::from(songs), PathBuf::from(out)),
        _ => return Err("give the folder of the songs and the folder for the new ones".into()),
    };
    let files = files_in(&songs)?;
    make(&out)?;
    let home = fs::canonicalize(&out).map_err(|e| format!("{}: {e}", out.display()))?;
    if fs::canonicalize(&songs).is_ok_and(|songs| songs == home) {
        return Err("the new songs need a folder of their own".into());
    }

    let mut refused = 0;
    let mut refuse = |file: &Path, why: &str| {
        eprintln!("{}: {why}", file.display());
        refused += 1;
    };
    let mut jobs: Vec<Job> = Vec::new();
    let mut names = BTreeSet::new();
    for from in files {
        let name = from.file_stem().unwrap_or_default().to_string_lossy();
        let name = format!("{name}.wav");
        let there = home.join(&name);
        // Compared in small letters, because some systems do so too.
        if !names.insert(name.to_lowercase()) {
            refuse(&from, &format!("another song is already called {name}"));
        } else if fs::canonicalize(&from).is_ok_and(|from| from.parent() == Some(&home)) {
            refuse(&from, "the new songs need a folder of their own");
        } else if !args.replace && there.exists() {
            refuse(
                &from,
                &format!("{} exists; --replace writes over it", shown(&there)),
            );
        } else {
            let measured = load(&from).and_then(|s| Ok((measure(&s)?, s.peak())));
            match measured {
                Ok((before, largest)) => jobs.push(Job {
                    from,
                    name,
                    before,
                    largest,
                }),
                Err(why) => refuse(&from, &why),
            }
        }
    }
    let targets = match args.album {
        true => {
            let songs: Vec<_> = jobs.iter().map(|j| (j.before, j.largest)).collect();
            together(&songs, target, args.limit)
        }
        false => vec![target; jobs.len()],
    };

    let mut done = Vec::new();
    for (job, target) in jobs.iter().zip(targets) {
        eprintln!("{} of {}: {}", done.len() + 1, jobs.len(), job.name);
        match one(job, target, args, &home) {
            Ok(song) => done.push(song),
            Err(why) => refuse(&job.from, &why),
        }
    }
    if done.is_empty() {
        return Err("no song was mastered".into());
    }
    let report = table(&done);
    print!("{report}");
    write(&home.join("report.txt"), report.as_bytes())?;
    write(&home.join("report.html"), page(&done).as_bytes())?;
    println!("see and hear it: {}", out.join("report.html").display());
    Ok(i32::from(refused > 0))
}

/// Master one song and write it.
fn one(job: &Job, target: Target, args: &Args, home: &Path) -> Result<Song, String> {
    let sound = load(&job.from)?;
    let done: Mastered = master(&sound, job.before, target, args.limit)?;
    let mut outlines = [Outline::new(sound.frames()), Outline::new(sound.frames())];
    let all: Vec<&[f32]> = sound.channels.iter().map(Vec::as_slice).collect();
    outlines[0].add(&all);
    let mut file = Writer::new(&sound, args.format)?;
    // Once more with the settings that were found, and this time it is kept.
    run(&sound, done.chain, |block| {
        outlines[1].add(block);
        file.add(block)
    })?;
    write(&home.join(&job.name), &file.finish())?;
    let from = fs::canonicalize(&job.from).map_err(|e| e.to_string())?;
    Ok(Song {
        name: job.name.clone(),
        from: relative(home, &from),
        to: job.name.clone(),
        seconds: sound.seconds(),
        target,
        done,
        outlines,
    })
}

fn load(file: &Path) -> Result<Sound, String> {
    Sound::read(&fs::read(file).map_err(|e| e.to_string())?)
}

/// The WAV and AIFF files in a folder, by name. A file is a folder of one.
fn files_in(songs: &Path) -> Result<Vec<PathBuf>, String> {
    let problem = |e: std::io::Error| format!("{}: {e}", songs.display());
    if fs::metadata(songs).map_err(problem)?.is_file() {
        return Ok(vec![songs.into()]);
    }
    let mut files = Vec::new();
    for entry in fs::read_dir(songs).map_err(problem)? {
        let path = entry.map_err(problem)?.path();
        let kind = path.extension().unwrap_or_default().to_ascii_lowercase();
        // A name that begins with a dot is hidden, such as those that macOS leaves on other disks.
        let hidden = path
            .file_name()
            .is_some_and(|name| name.to_string_lossy().starts_with('.'));
        let known = ["wav", "wave", "aif", "aiff", "aifc"]
            .iter()
            .any(|k| kind == *k);
        if known && !hidden && path.is_file() {
            files.push(path);
        }
    }
    files.sort();
    if files.is_empty() {
        return Err(format!("no WAV or AIFF file in {}", songs.display()));
    }
    Ok(files)
}

fn make(folder: &Path) -> Result<(), String> {
    fs::create_dir_all(folder).map_err(|e| format!("{}: {e}", folder.display()))
}

/// Write a file under another name first, so that a run that is stopped never leaves half a song under the right name.
fn write(path: &Path, bytes: &[u8]) -> Result<(), String> {
    let mut part = path.as_os_str().to_owned();
    part.push(".part");
    fs::write(&part, bytes)
        .and_then(|()| fs::rename(&part, path))
        .map_err(|e| {
            let _ = fs::remove_file(&part);
            // Windows does not replace a file that another program has open, and says only "access is denied".
            let open = cfg!(windows) && path.exists();
            let hint = if open {
                " Is it open in another program?"
            } else {
                ""
            };
            format!("{}: {e}{hint}", shown(path))
        })
}

/// A path as people write it. Windows puts `\\?\` before a whole path.
fn shown(path: &Path) -> String {
    let path = path.display().to_string();
    match path.strip_prefix(r"\\?\") {
        Some(rest) => match rest.strip_prefix(r"UNC\") {
            Some(share) => format!(r"\\{share}"),
            None => rest.into(),
        },
        None => path,
    }
}

/// How a page in the folder `home` finds `file`. Both are whole paths.
fn relative(home: &Path, file: &Path) -> String {
    let mut home = home.components().peekable();
    let mut file = file.components().peekable();
    while home.peek().is_some() && home.peek() == file.peek() {
        home.next();
        file.next();
    }
    let up = home.map(|_| "..".to_string());
    let down = file.map(|part| match part {
        // On another disk of a Windows computer the page cannot find it, and says so when it is to play it.
        Component::Prefix(_) | Component::RootDir => String::new(),
        part => part.as_os_str().to_string_lossy().into_owned(),
    });
    up.chain(down).collect::<Vec<_>>().join("/")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn args(line: &str) -> Result<Args, String> {
        parse_args(line.split_whitespace().map(String::from))
    }

    #[test]
    fn numbers_on_the_command_line_go_before_the_list() {
        let asked = |line| target(&args(line).unwrap());
        let of = |loudness, peak| Ok(Target { loudness, peak });
        assert_eq!(asked("a b"), of(-14.0, -1.0));
        assert_eq!(asked("a b --target soft"), of(-23.0, -1.0));
        assert_eq!(asked("a b --target soft --peak -2"), of(-23.0, -2.0));
        assert_eq!(asked("a b --loudness -12 --peak -3"), of(-12.0, -3.0));
        assert!(asked("a b --target loud").is_err());
        assert!(asked("a b --loudness 3").is_err());
        assert!(args("a b --limit 30").is_err());
    }

    #[test]
    fn paths_are_shown_as_people_write_them() {
        assert_eq!(shown(Path::new(r"\\?\C:\new\a.wav")), r"C:\new\a.wav");
        assert_eq!(
            shown(Path::new(r"\\?\UNC\nas\new\a.wav")),
            r"\\nas\new\a.wav"
        );
        assert_eq!(shown(Path::new("/new/a.wav")), "/new/a.wav");
    }

    /// The old song stays when the new one cannot take its place, and nothing half is left beside it.
    #[test]
    fn a_song_that_cannot_be_replaced_leaves_nothing_behind() {
        let folder = std::env::temp_dir().join(format!("mastering-write-{}", std::process::id()));
        // A folder of this name cannot be replaced by a file, on any system.
        let song = folder.join("song.wav");
        fs::create_dir_all(song.join("inside")).unwrap();
        assert!(write(&song, b"new").is_err());
        let left: Vec<_> = fs::read_dir(&folder).unwrap().flatten().collect();
        let names: Vec<_> = left.iter().map(|entry| entry.file_name()).collect();
        fs::remove_dir_all(&folder).unwrap();
        assert_eq!(names, ["song.wav"]);
    }

    #[test]
    fn the_page_finds_the_songs() {
        let path = |home, file| relative(Path::new(home), Path::new(file));
        assert_eq!(path("/a/out", "/a/in/x.wav"), "../in/x.wav");
        assert_eq!(path("/a/in/out", "/a/in/x.wav"), "../x.wav");
        assert_eq!(path("/a", "/a/in/x.wav"), "in/x.wav");
    }
}
