//! The sketchpad's command line: play the tune and tap into it, pull the plug, write a WAV file, or run the self-test.

#![forbid(unsafe_code)]

use std::io::{BufRead, Write};
use std::path::{Path, PathBuf};
use std::sync::mpsc;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use aethergate::{Direction, Host, OpenRequest};
use aethergate_cpal::CpalHost;
use tapestry_store::io::RealIo;
use tapestry_store::{Access, VolumePolicy};
use unbreakable_sketchpad::keep::{Book, Found, Keeper};
use unbreakable_sketchpad::play::{self, Desk};
use unbreakable_sketchpad::plug::{Plug, Plugged};
use unbreakable_sketchpad::selftest;
use unbreakable_sketchpad::tune::{BAR, Edit, KEYS, STEPS, Sketch, TEMPO, are_notes};

/// Every allocation goes through `runecraft-rt`'s guarded allocator. If the audio callback ever allocates or frees, the
/// program stops at once and says so.
#[global_allocator]
static GUARD: runecraft_rt::alloc_guard::GuardedAlloc = runecraft_rt::alloc_guard::GuardedAlloc;

const HELP: &str = "\
unbreakable-sketchpad: blueprint 18, a tune that survives anything

USAGE
  unbreakable-sketchpad                    play the tune and change it; an empty line stops
  unbreakable-sketchpad --line \"a-d-g\"     do what the line says, with no sound; as often as you like
  unbreakable-sketchpad --render out.wav   write four bars, and what rings on, to a 24-bit WAV file
  unbreakable-sketchpad --self-test        run the headless checks; exit 0 if all pass

OPTIONS
  --tune <folder>                          the folder the tune is in, or is to be made in (my-tune)
  --replace                                write over a file that is there already

LINES
  a                 tap a note where the music is now: a s d f g h j k, from low to high
  a-d-g             several, a sixteenth apart; - is a rest
  2 a-d-g           the same, from the beginning of bar 2
  tempo 96          40 to 240 beats a minute
  undo, redo        as far back as the tune goes, also after the plug
  clear             every note goes; undo brings them back
  !                 PULL THE PLUG, somewhere in the middle of a save
  list              the tune as it is now
";

#[derive(Default)]
struct Args {
    help: bool,
    self_test: bool,
    replace: bool,
    tune: Option<PathBuf>,
    render: Option<String>,
    lines: Vec<String>,
}

fn parse_args(mut args: impl Iterator<Item = String>) -> Result<Args, String> {
    let mut out = Args::default();
    while let Some(arg) = args.next() {
        let mut value = || args.next().ok_or_else(|| format!("{arg} needs a value"));
        match arg.as_str() {
            "--help" | "-h" => out.help = true,
            "--self-test" => out.self_test = true,
            "--replace" => out.replace = true,
            "--tune" => out.tune = Some(value()?.into()),
            "--render" => out.render = Some(value()?),
            "--line" => out.lines.push(value()?),
            other => return Err(format!("unknown option {other}; try --help")),
        }
    }
    Ok(out)
}

/// What a line means. `near` is the step that is heard now.
fn read_line(line: &str, near: usize) -> Result<Edit, String> {
    let put = |step, notes: &str| {
        if !are_notes(notes) {
            return Err(format!(
                "{line}: the notes are {}, and - is a rest; type help",
                KEYS.map(String::from).join(" ")
            ));
        }
        Ok(Edit::Put {
            step,
            notes: notes.into(),
        })
    };
    match line.split_once(' ').unwrap_or((line, "")) {
        ("undo", "") => Ok(Edit::Undo),
        ("redo", "") => Ok(Edit::Redo),
        ("clear", "") => Ok(Edit::Clear),
        ("tempo", tempo) => match tempo.trim().parse() {
            Ok(tempo) if TEMPO.contains(&tempo) => Ok(Edit::Tempo(tempo)),
            _ => Err(format!("a tempo is {} to {}", TEMPO.start(), TEMPO.end())),
        },
        (bar, notes) if !notes.is_empty() => match bar.parse::<usize>() {
            Ok(bar) if (1..=STEPS / BAR).contains(&bar) => put((bar - 1) * BAR, notes.trim()),
            _ => Err(format!("{line}: a bar is 1 to {}; type help", STEPS / BAR)),
        },
        (notes, _) => put(near, notes),
    }
}

/// What there is on opening, and how old it is.
fn welcome(found: &Found, sketch: &Sketch) -> String {
    let Some(saved) = found.saved else {
        return "a new tune".into();
    };
    let seconds = saved.elapsed().unwrap_or_default().as_secs();
    let old = match seconds {
        0..60 => format!("{seconds} seconds ago"),
        60..7200 => format!("{} minutes ago", seconds / 60),
        7200..172_800 => format!("{} hours ago", seconds / 3600),
        _ => format!("{} days ago", seconds / 86_400),
    };
    let how = match (found.cut, found.unsaved) {
        (false, _) => format!("as you left it {old}"),
        (true, 0) => format!("as of your last safe change, {old}; then it was cut off"),
        (true, more) => {
            format!("as of your last safe change, {old}, and {more} after it; then it was cut off")
        }
    };
    let (notes, plugs) = (sketch.tune().notes(), sketch.plugs());
    let plugs = match plugs {
        0 => String::new(),
        1 => "; the plug was pulled once so far".into(),
        n => format!("; the plug was pulled {n} times so far"),
    };
    format!("{notes} notes, {how}{plugs}")
}

/// A tune that is kept: what the window of a bigger app would hold.
struct Pad {
    sketch: Sketch,
    /// How many edits have made it.
    edits: usize,
    keeper: Keeper,
    plug: Plug,
}

impl Pad {
    fn open(folder: &Path) -> Result<Pad, String> {
        // The end of a program with no word of farewell: nothing is written out, nothing is closed.
        let plug = Plug::new(|| std::process::abort());
        let door = {
            let (folder, plug) = (folder.to_owned(), plug.clone());
            move || {
                let disk =
                    RealIo::create_and_open(&folder, Access::ReadWrite, &VolumePolicy::default());
                Ok(Plugged::new(disk?, plug.clone()))
            }
        };
        let (book, found) = Book::open(door).map_err(|e| format!("{}: {e}", folder.display()))?;
        let sketch = Sketch::of(&found.edits);
        let edits = found.edits.len();
        println!("{}: {}", folder.display(), welcome(&found, &sketch));
        Ok(Pad {
            sketch,
            edits,
            keeper: Keeper::start(book, found.edits),
            plug,
        })
    }

    /// Does what a line says, and gives what is to be printed.
    fn obey(&mut self, line: &str, desk: Option<&mut Desk>) -> Result<String, String> {
        match line {
            "list" => return Ok(self.sketch.tune().to_string()),
            "help" => return Ok(HELP.into()),
            "!" => self.pull_the_plug(),
            _ => {}
        }
        let near = desk.as_ref().map_or(0, |desk| desk.near());
        let edit = read_line(line, near)?;
        if !self.sketch.apply(&edit) {
            return Ok("nothing to change\n".into());
        }
        if let Some(desk) = desk {
            let tune = self.sketch.tune();
            let tapped = |key: &char| line.starts_with(*key) && line.len() == 1;
            match KEYS.iter().position(tapped) {
                Some(bit) => desk.tap(tune, near, 1 << bit),
                None => desk.play(tune),
            };
        }
        self.keeper.keep(edit);
        self.edits += 1;
        Ok(String::new())
    }

    /// Ends the program in the middle of a save, at a step picked by the clock.
    fn pull_the_plug(&mut self) -> ! {
        println!("the plug is pulled");
        let now = SystemTime::now().duration_since(UNIX_EPOCH);
        self.plug
            .pull_at(1 + u64::from(now.unwrap_or_default().subsec_nanos()) / 100 % 40);
        self.keeper.keep(Edit::Plug);
        // A save can have fewer steps than that. Then it ends behind it.
        std::thread::sleep(Duration::from_secs(1));
        std::process::abort()
    }

    /// One line about what is safe. `None`: as last time.
    fn news(&self, told: &mut String) -> Option<String> {
        let status = self.keeper.status();
        let text = match status.trouble {
            Some(why) => format!("NOT SAVED: {why}. It tries again."),
            None if status.safe == self.edits => format!("safe: all {} changes", self.edits),
            None => return None,
        };
        (text != *told).then(|| {
            told.clone_from(&text);
            text
        })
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
            let folder = args.tune.clone().unwrap_or_else(|| "my-tune".into());
            let mut pad = Pad::open(&folder)?;
            for line in &args.lines {
                println!("> {line}");
                print!("{}", pad.obey(line.trim(), None)?);
            }
            if let Some(path) = &args.render {
                render(&pad.sketch, path, args.replace)?;
            } else if args.lines.is_empty() {
                play(&mut pad)?;
            } else {
                print!("{}", pad.sketch.tune());
            }
            let edits = pad.edits;
            pad.keeper.finish()?;
            println!("safe: all {edits} changes");
            Ok(0)
        });
    std::process::exit(done.unwrap_or_else(|error| {
        eprintln!("{error}");
        1
    }));
}

/// Writes the loop once, and two seconds to ring on, with no audio device: the same player, run by `aethergate`'s offline
/// renderer.
fn render(sketch: &Sketch, path: &str, replace: bool) -> Result<(), String> {
    const RATE: u32 = 48_000;
    const BLOCK: usize = 256;
    let (mut renderer, mut desk) = play::offline(RATE, BLOCK as u32)?;
    desk.play(sketch.tune());
    let round = STEPS * RATE as usize * 15 / usize::from(sketch.tune().tempo);
    let mut sound = Vec::new();
    let mut block = [0.0f32; 2 * BLOCK];
    while sound.len() < round + 2 * RATE as usize {
        if sound.len() + BLOCK > round {
            // The loop would begin again: the last notes ring on alone.
            let mut silent = *sketch.tune();
            silent.steps = [0; STEPS];
            desk.play(&silent);
        }
        renderer.render(&mut block);
        sound.extend(block.as_chunks::<2>().0.iter().map(|frame| frame[0]));
    }
    let bytes =
        scriptorium_codec::encode_wav(&[&sound], RATE, scriptorium_codec::SampleFormat::I24)
            .map_err(|e| format!("could not encode the WAV: {e:?}"))?;
    blueprint_testkit::save(path, replace, |file| file.write_all(&bytes))?;
    let peak = sound.iter().fold(0.0f32, |peak, x| peak.max(x.abs()));
    println!(
        "{path}: {:.1} s, peak {peak:.2}",
        sound.len() as f64 / f64::from(RATE)
    );
    Ok(())
}

/// Plays the tune through the default output device, and changes it by what is typed.
fn play(pad: &mut Pad) -> Result<(), String> {
    let (process, ready) = play::deferred();
    let stream = CpalHost::new()
        .open(&OpenRequest::new(Direction::Output), process)
        .map_err(|e| format!("could not open the default output device: {e:?}"))?;
    let mut desk = ready
        .recv_timeout(Duration::from_secs(5))
        .map_err(|_| "the device opened but the player was never prepared".to_string())??;
    desk.play(pad.sketch.tune());
    print!("{}", pad.sketch.tune());
    println!(
        "playing; tap with a s d f g h j k and Enter, ! pulls the plug, help, or Enter to stop"
    );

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
    let mut told = String::new();
    while !stream.is_stopped() {
        match lines.recv_timeout(Duration::from_millis(20)) {
            Ok(line) if line.trim().is_empty() => break,
            Ok(line) => match pad.obey(line.trim(), Some(&mut desk)) {
                Ok(text) => print!("{text}"),
                Err(why) => println!("{why}"),
            },
            Err(mpsc::RecvTimeoutError::Timeout) => {}
            Err(mpsc::RecvTimeoutError::Disconnected) => break,
        }
        if let Some(news) = pad.news(&mut told) {
            println!("{news}");
        }
        // The device can be granted again at another rate. Then there is a new player, and it gets the tune.
        if let Ok(new) = ready.try_recv() {
            desk = new?;
            desk.play(pad.sketch.tune());
        }
    }
    stream.close();
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_line_is_a_tap_a_row_or_a_command() {
        let put = |step, notes: &str| {
            Ok(Edit::Put {
                step,
                notes: notes.into(),
            })
        };
        assert_eq!(read_line("a", 7), put(7, "a"));
        assert_eq!(read_line("a-d", 7), put(7, "a-d"));
        assert_eq!(read_line("4 a-d", 7), put(48, "a-d"));
        assert_eq!(read_line("tempo 96", 0), Ok(Edit::Tempo(96)));
        assert_eq!(read_line("undo", 0), Ok(Edit::Undo));
        for line in [
            "5 a", "0 a", "x", "-", "tempo 9", "tempo", "undo 2", "1 x", "b a",
        ] {
            assert!(read_line(line, 0).is_err(), "{line}");
        }
    }

    #[test]
    fn opening_says_what_was_found_and_how_old_it_is() {
        let edits = vec![Edit::from_line("put 0 a-d").unwrap(), Edit::Plug];
        let sketch = Sketch::of(&edits);
        let mut found = Found {
            edits,
            saved: Some(SystemTime::now() - Duration::from_secs(185)),
            ..Found::default()
        };
        assert_eq!(
            welcome(&found, &sketch),
            "2 notes, as you left it 3 minutes ago; the plug was pulled once so far"
        );
        found.cut = true;
        let text = welcome(&found, &sketch);
        assert!(
            text.starts_with("2 notes, as of your last safe change, 3 minutes ago;"),
            "{text}"
        );
        found.unsaved = 1;
        let text = welcome(&found, &sketch);
        assert!(
            text.contains("3 minutes ago, and 1 after it; then it was cut off"),
            "{text}"
        );
        found.saved = None;
        assert_eq!(welcome(&found, &sketch), "a new tune");
    }

    #[test]
    fn options_are_read_and_nonsense_is_refused() {
        let args = |line: &[&str]| parse_args(line.iter().map(ToString::to_string));
        let read = args(&["--tune", "x", "--line", "a", "--line", "undo"]).unwrap();
        assert_eq!(read.tune, Some("x".into()));
        assert_eq!(read.lines, ["a", "undo"]);
        assert!(args(&["--line"]).is_err());
        assert!(args(&["--loud"]).is_err());
    }
}
