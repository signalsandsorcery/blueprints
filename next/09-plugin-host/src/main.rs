//! The plug-in host's command line: open one plug-in, play it, show its window, save and load its sound.
//!
//! This file is the only part that knows about a terminal, a real sound card or the operating system.

#![forbid(unsafe_code)]

use std::io::{BufRead, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::Ordering;
use std::sync::mpsc::{Receiver, TryRecvError, channel};
use std::time::{Duration, Instant};

use aethergate::{Direction, Host as _, OpenRequest};
use aethergate_cpal::CpalHost;
use cantrips::gain::{MIN_DB, gain_to_db};
use plugin_host::find::{Found, plug_ins};
use plugin_host::host::{Host, News, Setup};
use plugin_host::phrase::{self, Note};
use plugin_host::player::player;
use plugin_host::render::render;
use plugin_host::selftest::{self, Lab};
use plugin_host::sound_file;
use plugin_host::stand_in;
use summoner_proto::plugin::PluginRef;

/// Every allocation in this program goes through `runecraft-rt`'s guarded allocator. If the audio callback ever
/// allocates or frees, the program stops at once and says so, in debug and release builds alike.
#[global_allocator]
static GUARD: runecraft_rt::alloc_guard::GuardedAlloc = runecraft_rt::alloc_guard::GuardedAlloc;

const HELP: &str = "\
plugin-host: blueprint 09, a host for one audio plug-in

USAGE
  plugin-host <plug-in.vst3>                      open it and play
  plugin-host <plug-in.vst3> --render out.wav     write the built-in phrase to a file, with no sound card
  plugin-host --self-test                         run the checks, with no sound card and no plug-in

OPTIONS
  --host <program>     Summoner's host program (otherwise `summoner-host` beside this program)
  --number <n>         which plug-in, when the file holds several (default 1)
  --sound <file>       load this saved sound first
  --replace            write over a file that is there already
  --plug-ins <folder>  for --self-test: check Summoner's lab plug-ins too (needs --host)
";

const COMMANDS: &str = "  play            the built-in phrase
  asdf ...        play these keys: a is middle C, w e t y u are the black keys, - is a rest
  window          open or close the plug-in's window
  save <file>     keep its sound
  load <file>     bring a saved sound back
  again           start it once more after too many crashes
  quit
";

/// How to get Summoner's host program: the same commit that `next/Cargo.toml` names.
const BUILD_THE_HOST: &str = "\
Build it once, with git and a C++ compiler. It fetches Steinberg's VST3 SDK:

  git clone https://github.com/signalsandsorcery/summoner-plugin-host
  cd summoner-plugin-host
  git checkout 515fbb026768d2ddaf844e771ee6767098d6a203
  cargo build-host

Its last line says where the program is. Name it: --host summoner-plugin-host/target.noindex/host/summoner-host
";

#[derive(Default)]
struct Args {
    self_test: bool,
    replace: bool,
    help: bool,
    plug_in: Option<PathBuf>,
    host: Option<PathBuf>,
    number: usize,
    render: Option<PathBuf>,
    sound: Option<PathBuf>,
    plug_ins: Option<PathBuf>,
}

fn parse_args(mut args: impl Iterator<Item = String>) -> Result<Args, String> {
    let mut out = Args {
        number: 1,
        ..Args::default()
    };
    while let Some(arg) = args.next() {
        let mut path = || {
            args.next()
                .map(PathBuf::from)
                .ok_or_else(|| format!("{arg} needs a value"))
        };
        match arg.as_str() {
            "--self-test" => out.self_test = true,
            "--replace" => out.replace = true,
            "--help" | "-h" => out.help = true,
            "--host" => out.host = Some(path()?),
            "--render" => out.render = Some(path()?),
            "--sound" => out.sound = Some(path()?),
            "--plug-ins" => out.plug_ins = Some(path()?),
            "--number" => {
                let text = path()?;
                out.number = text
                    .to_str()
                    .and_then(|t| t.parse().ok())
                    .filter(|n| *n > 0)
                    .ok_or("--number needs a number from 1")?;
            }
            other if other.starts_with('-') => {
                return Err(format!("unknown option {other}; try --help"));
            }
            _ if out.plug_in.is_some() => return Err("one plug-in at a time; try --help".into()),
            _ => out.plug_in = Some(arg.into()),
        }
    }
    Ok(out)
}

fn main() {
    stand_in::be_it_if_asked();
    let code = match blueprint_testkit::args().and_then(parse_args) {
        Err(error) => {
            eprintln!("{error}");
            2
        }
        Ok(args) if args.self_test => self_test(&args),
        Ok(args) => match &args.plug_in {
            Some(path) if !args.help => open(&args, path).map(|()| 0).unwrap_or_else(|error| {
                eprintln!("{error}");
                1
            }),
            _ => {
                print!("{HELP}\nWHILE IT RUNS, type a line and press Enter:\n{COMMANDS}");
                if args.help { 0 } else { 2 }
            }
        },
    };
    std::process::exit(code);
}

/// A program that is delivered beside this one.
fn beside(name: &str) -> PathBuf {
    let file = format!("{name}{}", std::env::consts::EXE_SUFFIX);
    std::env::current_exe()
        .map(|me| me.with_file_name(&file))
        .unwrap_or_else(|_| file.into())
}

/// The path from the drive's root on: the plug-in's program has another working folder.
fn whole(path: &Path) -> Result<PathBuf, String> {
    std::path::absolute(path).map_err(|e| format!("{}: {e}", path.display()))
}

fn self_test(args: &Args) -> i32 {
    let lab = match (&args.host, &args.plug_ins) {
        (Some(host), Some(plug_ins)) => match (whole(host), whole(plug_ins)) {
            (Ok(host), Ok(plug_ins)) => Some(Lab { host, plug_ins }),
            (Err(e), _) | (_, Err(e)) => {
                eprintln!("{e}");
                return 2;
            }
        },
        (None, None) => None,
        _ => {
            eprintln!("--plug-ins and --host go together");
            return 2;
        }
    };
    let report = match std::env::current_exe() {
        Ok(me) => selftest::run(&me, lab.as_ref()),
        Err(e) => {
            eprintln!("this program does not find itself: {e}");
            return 2;
        }
    };
    print!("{}", report.render());
    report.exit_code()
}

fn open(args: &Args, path: &Path) -> Result<(), String> {
    let program = whole(&args.host.clone().unwrap_or_else(|| beside("summoner-host")))?;
    if !program.is_file() {
        return Err(format!(
            "Summoner's host program is not at {}.\n{BUILD_THE_HOST}",
            program.display()
        ));
    }
    let mut all =
        plug_ins(&program, &whole(path)?).map_err(|why| format!("{}: {why}.", path.display()))?;
    if all.len() > 1 {
        println!("This file holds {} plug-ins; --number chooses:", all.len());
        for (i, one) in all.iter().enumerate() {
            println!("  {} {}", i + 1, one.name);
        }
    }
    if args.number > all.len() {
        return Err(format!("There is no plug-in number {}.", args.number));
    }
    let found = all.swap_remove(args.number - 1);
    let kind = if found.instrument {
        "an instrument"
    } else {
        "an effect; it works on a built-in plucked sound"
    };
    println!("{}: {kind}.", found.name);
    let sound = args
        .sound
        .as_deref()
        .map(|path| read(path, &found.plugin))
        .transpose()?;
    match &args.render {
        Some(out) => to_file(&found, program, sound, out, args.replace),
        None => play(&found, program, sound),
    }
}

/// The saved sound in a file, if it is one of this plug-in's.
fn read(path: &Path, plugin: &PluginRef) -> Result<Vec<u8>, String> {
    let shown = path.display();
    let file = std::fs::read(path).map_err(|e| format!("{shown} cannot be read: {e}"))?;
    let sound = sound_file::unpack(plugin, &file).map_err(|why| format!("{shown}: {why}"))?;
    Ok(sound.to_vec())
}

/// The phrase through the plug-in, into a WAV file.
fn to_file(
    found: &Found,
    program: PathBuf,
    sound: Option<Vec<u8>>,
    out: &Path,
    replace: bool,
) -> Result<(), String> {
    let rate = 48_000;
    let setup = Setup {
        program,
        plugin: found.plugin.clone(),
        rate,
        most_frames: 512,
        stand_in: false,
    };
    let notes = phrase::built_in();
    // Two seconds more, for what goes on sounding after the last note.
    let frames = (phrase::length_ms(&notes) + 2_000) as usize * rate as usize / 1000;
    let sound = render(
        &setup,
        !found.instrument,
        &phrase::cues(&notes, rate),
        frames,
        sound.map(Into::into),
    )
    .map_err(|why| format!("The plug-in gave no sound: {why}."))?;
    let format = scriptorium_codec::SampleFormat::I24;
    let bytes = scriptorium_codec::encode_wav(&[&sound.left, &sound.right], rate, format)
        .map_err(|e| format!("The sound could not be written as a WAV file: {e:?}"))?;
    blueprint_testkit::save(out, replace, |file| file.write_all(&bytes))?;
    let (peak, _) = cantrips::meter::peak_and_mean_square(&sound.left);
    println!(
        "{}: {:.1} s, {}.",
        out.display(),
        frames as f64 / f64::from(rate),
        loudness(peak)
    );
    Ok(())
}

fn loudness(peak: f32) -> String {
    match gain_to_db(peak) {
        MIN_DB => "silent".into(),
        db => format!("loudest {db:.1} dB"),
    }
}

/// The lines typed, from a thread of their own: reading a terminal waits.
fn typed() -> Receiver<String> {
    let (sender, lines) = channel();
    std::thread::spawn(move || {
        for line in std::io::stdin().lock().lines().map_while(Result::ok) {
            if sender.send(line).is_err() {
                break;
            }
        }
    });
    lines
}

fn play(found: &Found, program: PathBuf, sound: Option<Vec<u8>>) -> Result<(), String> {
    let (player, wires) = player(!found.instrument);
    let card = CpalHost::new()
        .open(&OpenRequest::new(Direction::Output), Box::new(player))
        .map_err(|e| format!("The sound card could not be opened: {e:?}. --render needs none."))?;
    let granted = card.granted();
    println!(
        "Playing through {} at {} Hz.",
        granted.device.0, granted.rate
    );
    let mut host = Host::open(
        Setup {
            program,
            plugin: found.plugin.clone(),
            rate: granted.rate,
            most_frames: granted.max_frames_per_call,
            stand_in: false,
        },
        wires,
    )?;
    let lines = typed();
    let mut first_sound = sound;
    let mut level_at: Option<Instant> = None;
    loop {
        if let Some(news) = host.turn(Duration::from_millis(20)) {
            println!("{news}");
            if let News::Ready { .. } = news {
                if let Some(bytes) = first_sound.take() {
                    say(host
                        .set_sound(&bytes, WAIT)
                        .map(|()| "The saved sound is loaded.".into()));
                }
                print!("{COMMANDS}");
                level_at = start(&mut host, &phrase::built_in(), granted.rate);
            }
        }
        if card.is_stopped() {
            host.close();
            return Err("The sound card stopped. Start the program again.".into());
        }
        if level_at.is_some_and(|at| Instant::now() >= at) {
            level_at = None;
            let late = host.meter().exchange.late.load(Ordering::Relaxed);
            let late = match late {
                0 => String::new(),
                n => format!(" The plug-in was late {n} times."),
            };
            println!("That was {}.{late}", loudness(host.meter().take_peak()));
        }
        let line = match lines.try_recv() {
            Ok(line) => line,
            Err(TryRecvError::Empty) => continue,
            Err(TryRecvError::Disconnected) if level_at.is_some() => continue,
            Err(TryRecvError::Disconnected) => break,
        };
        let line = line.trim();
        let (word, rest) = line.split_once(' ').unwrap_or((line, ""));
        let file = Path::new(rest.trim());
        match word {
            "" => {}
            "quit" | "exit" => break,
            "play" => level_at = start(&mut host, &phrase::built_in(), granted.rate),
            "window" => say(host.window().map(|open| {
                if open {
                    "Opening its window.".into()
                } else {
                    "Closing its window.".into()
                }
            })),
            "save" if !rest.is_empty() => say(save(&mut host, &found.plugin, file)),
            "load" if !rest.is_empty() => say(read(file, &found.plugin).and_then(|bytes| {
                host.set_sound(&bytes, WAIT)?;
                Ok(format!("{} is loaded.", file.display()))
            })),
            "again" => say(host.again().map(|()| "Starting it again...".into())),
            _ => match phrase::from_letters(line) {
                Some(notes) => level_at = start(&mut host, &notes, granted.rate),
                None => print!("That is neither a command nor keys of the piano:\n{COMMANDS}"),
            },
        }
    }
    host.close();
    card.close();
    Ok(())
}

/// How long a plug-in may take to give or take its sound.
const WAIT: Duration = Duration::from_secs(10);

fn say(answer: Result<String, String>) {
    match answer {
        Ok(words) | Err(words) => println!("{words}"),
    }
}

/// Writes the plug-in's sound to a new file. A file that is there already is left as it is.
fn save(host: &mut Host, plugin: &PluginRef, path: &Path) -> Result<String, String> {
    let sound = sound_file::pack(plugin, &host.sound(WAIT)?);
    let write = || -> std::io::Result<()> {
        let mut file = std::fs::File::create_new(path)?;
        std::io::Write::write_all(&mut file, &sound)?;
        file.sync_all()
    };
    match write() {
        Ok(()) => Ok(format!("{} is saved.", path.display())),
        Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => Err(format!(
            "{} is there already. Choose another name.",
            path.display()
        )),
        Err(e) => Err(format!("{} cannot be written: {e}", path.display())),
    }
}

/// Plays the notes and returns when to say how loud they were.
fn start(host: &mut Host, notes: &[Note], rate: u32) -> Option<Instant> {
    if !host.is_ready() {
        println!("The plug-in is not running.");
        return None;
    }
    // What was counted before, during a crash for example, is not these notes'.
    host.meter().take_peak();
    host.meter().exchange.late.store(0, Ordering::Relaxed);
    if !host.play(&phrase::cues(notes, rate)) {
        println!("Too many notes at once.");
        return None;
    }
    let length = u64::from(phrase::length_ms(notes)) + 300;
    Some(Instant::now() + Duration::from_millis(length))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn args(list: &[&str]) -> Result<Args, String> {
        parse_args(list.iter().map(|s| s.to_string()))
    }

    #[test]
    fn the_host_program_is_built_from_the_commit_of_the_library() {
        let commit = BUILD_THE_HOST
            .split_once("git checkout ")
            .and_then(|(_, rest)| rest.lines().next())
            .unwrap();
        let workspace = include_str!("../../Cargo.toml");
        assert!(workspace.contains(&format!("rev = \"{commit}\"")));
        let readme = include_str!("../README.md");
        for line in BUILD_THE_HOST.lines().filter(|l| l.starts_with("  ")) {
            assert!(readme.contains(line.trim()), "the README lacks: {line}");
        }
    }

    #[test]
    fn options_name_one_plug_in() {
        let a = args(&["x.vst3", "--number", "2", "--sound", "s"]).unwrap();
        assert_eq!((a.plug_in, a.number), (Some("x.vst3".into()), 2));
        assert!(args(&["x.vst3", "y.vst3"]).is_err());
        assert!(args(&["--number", "0"]).is_err());
        assert!(args(&["--host"]).is_err());
        assert!(args(&["--loud"]).is_err());
    }
}
