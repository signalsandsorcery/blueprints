//! The command line: a text in, a song out, and the song played if you like.

#![forbid(unsafe_code)]

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use aethergate::{Direction, Host, OpenRequest, Want};
use aethergate_cpal::CpalHost;
use minstrel_engine::MinstrelControls;
use minstrel_engine::song::{Ending, PlayableSong, open_song};
use song_from_text::{Problem, band, compose, selftest, song, text};

/// Every allocation goes through `runecraft-rt`'s guarded allocator. If the audio callback ever allocates or frees, the
/// program stops at once and says so.
#[global_allocator]
static GUARD: runecraft_rt::alloc_guard::GuardedAlloc = runecraft_rt::alloc_guard::GuardedAlloc;

const HELP: &str = "\
song-from-text: blueprint 34, a song from a few lines of text

USAGE
  song-from-text <tune.txt> -o <song.sasplay>    write the song
  song-from-text <tune.txt> --play               play it through the default output device
  song-from-text <tune.txt> --check              only say what is wrong with the text
  song-from-text --self-test                     run the headless checks; exit 0 if all pass

-o and --play go together: the song is written, and then that file is played.

THE TEXT
  tempo 110                      beats a minute, 40 to 240
  track bass saw -6              a track: its name, its sound, and its level in decibels if you like
  track drums kit                sounds: saw, square, soft, bell, kit
  scene Verse 4 bars             the lines below it are its notes
  bass   c2 . . c2 | eb2 - g2 .  notes share their bar evenly; . is a rest, - holds, c3+e3+g3 is a chord
  drums  k h s+c h               k kick, s snare, c clap, h closed hat, o open hat
  order Verse Chorus Verse       the scenes as they are played
  # a remark

EXIT STATUS
  0  the song is written, or the text is right
  1  the text or the song it makes has something wrong, which is named
  2  a file or the sound device did not work, or the command was not understood
";

/// What the command line asks for.
#[derive(Debug, Default, PartialEq)]
struct Asked {
    tune: PathBuf,
    out: Option<PathBuf>,
    play: bool,
    check: bool,
}

/// `None` if the answer is already given.
fn read_args(args: impl IntoIterator<Item = String>) -> Result<Option<Asked>, String> {
    let mut asked = Asked::default();
    let mut args = args.into_iter();
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "-h" | "--help" => {
                print!("{HELP}");
                return Ok(None);
            }
            "-o" => asked.out = Some(args.next().ok_or("-o needs a file name")?.into()),
            "--play" => asked.play = true,
            "--check" => asked.check = true,
            other if other.starts_with('-') => return Err(format!("unknown argument {other}")),
            _ if !asked.tune.as_os_str().is_empty() => return Err("one tune at a time".into()),
            _ => asked.tune = arg.into(),
        }
    }
    if asked.tune.as_os_str().is_empty() {
        return Err("which tune? song-from-text <tune.txt> -o <song.sasplay>, or --help".into());
    }
    if asked.check && (asked.play || asked.out.is_some()) {
        return Err("--check writes and plays nothing: leave out -o and --play, or --check".into());
    }
    if !asked.check && !asked.play && asked.out.is_none() {
        return Err("say -o <song.sasplay>, --play or --check".into());
    }
    Ok(Some(asked))
}

/// The largest text that is opened, in bytes. The longest tune is far shorter.
const LARGEST: u64 = 1 << 20;

fn run(asked: &Asked) -> Result<i32, String> {
    let from = asked.tune.display();
    let unread = |e: std::io::Error| format!("could not read {from}: {e}");
    // Before it is read: no memory is taken for a file that is refused anyway.
    let size = std::fs::metadata(&asked.tune).map_err(unread)?.len();
    if size > LARGEST {
        return Err(format!(
            "{from} has {size} bytes, and the most is {LARGEST}"
        ));
    }
    let bytes = std::fs::read(&asked.tune).map_err(unread)?;
    let words = String::from_utf8(bytes).map_err(|_| format!("{from} is not a text in UTF-8"))?;
    let wrong = |problem: Problem| {
        eprintln!("{from}: {problem}");
        Ok(1)
    };
    if asked.check {
        // All of it, up to the file: a tune can be read and still be too loud.
        return match text::read(&words)
            .map_err(Problem::from)
            .and_then(|t| song::make(&t))
        {
            Ok(_) => {
                println!("{from}: nothing is wrong");
                Ok(0)
            }
            Err(problem) => wrong(problem),
        };
    }
    let name = asked.out.as_deref().unwrap_or(&asked.tune).file_stem();
    let id = song::id(&name.unwrap_or_default().to_string_lossy());
    let bytes = match compose(&words, &id) {
        Ok(bytes) => bytes,
        Err(problem) => return wrong(problem),
    };
    let song = open_song(&bytes).map_err(|refusal| format!("the player refuses it: {refusal}"))?;
    if let Some(out) = &asked.out {
        save(out, &bytes)?;
        println!("{}: {}", out.display(), describe(&song));
    }
    if asked.play {
        play(&song)?;
    }
    Ok(0)
}

/// Writes the file beside its place and then puts it there. So the name never stands for half a song, and a song that is
/// there already stays until the new one is whole.
fn save(out: &Path, bytes: &[u8]) -> Result<(), String> {
    let mut beside = out.as_os_str().to_owned();
    beside.push(format!(".part-{}", std::process::id()));
    std::fs::write(&beside, bytes)
        .and_then(|()| std::fs::rename(&beside, out))
        .map_err(|error| {
            let _ = std::fs::remove_file(&beside);
            format!("could not write {}: {error}", out.display())
        })
}

fn describe(song: &PlayableSong) -> String {
    let seconds = song.frames().div_ceil(u64::from(band::RATE));
    let names = song.song().order.iter();
    let names: Vec<&str> = names
        .map(|&at| song.song().scenes[at].name.as_str())
        .collect();
    format!("{}:{:02}, {}", seconds / 60, seconds % 60, names.join(", "))
}

/// Plays the song to its end through the default output device.
fn play(song: &PlayableSong) -> Result<(), String> {
    let controls = Arc::new(MinstrelControls::default());
    let mut request = OpenRequest::new(Direction::Output);
    request.rate = Want::Require(band::RATE);
    let process = song.start(Ending::Stop, Arc::clone(&controls));
    let stream = CpalHost::new()
        .open(&request, Box::new(process))
        .map_err(|e| format!("could not open the default output device: {e:?}"))?;
    println!("playing {}", describe(song));
    let mut shown = None;
    while !controls.is_finished() {
        if stream.is_stopped() {
            return Err("the sound device stopped".into());
        }
        let now = controls.current_theme();
        if now != shown
            && let Some(theme) = now
        {
            let scene = song.places()[theme.0 as usize];
            println!("  {}", song.song().scenes[scene].name);
            shown = now;
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    Ok(())
}

fn main() {
    let args = blueprint_testkit::args().map(Vec::from_iter);
    if args.as_deref() == Ok(&["--self-test".to_string()]) {
        let report = selftest::run();
        print!("{}", report.render());
        std::process::exit(report.exit_code());
    }
    let status = match args.and_then(read_args) {
        Ok(None) => Ok(0),
        Ok(Some(asked)) => run(&asked),
        Err(why) => Err(why),
    };
    std::process::exit(status.unwrap_or_else(|error| {
        eprintln!("{error}");
        2
    }));
}
