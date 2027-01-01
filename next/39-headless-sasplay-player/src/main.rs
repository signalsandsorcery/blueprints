//! The player's program: the real sound card, the keys and the files. The rest is in the library.

#![forbid(unsafe_code)]

use std::io::{BufRead, Write};
use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use aethergate_cpal::CpalHost;
use headless_sasplay_player::machine::{Key, Machine, TURN};
use headless_sasplay_player::selftest;
use headless_sasplay_player::store::{State, Store};

/// Every allocation in this program goes through `runecraft-rt`'s guarded allocator. If the audio callback ever
/// allocates or frees, the program stops at once and says so, in debug and release builds alike.
#[global_allocator]
static GUARD: runecraft_rt::alloc_guard::GuardedAlloc = runecraft_rt::alloc_guard::GuardedAlloc;

const HELP: &str = "\
headless-sasplay-player: blueprint 39, plays a folder of songs with no screen

USAGE
  headless-sasplay-player <folder> [options]   play its .sasplay songs, round and round, until it is told to quit
  headless-sasplay-player --self-test          run the checks with no sound card; exit 0 if all pass

OPTIONS
  --state <folder>         where it remembers what it plays
                           (default: $STATE_DIRECTORY, else .headless-sasplay-player in your home)
  --seconds <n>            play this long, then leave
  --hours <n>              with --self-test: how long the long run is, in the player's time

KEYS (press Enter after each)
  Enter alone, or p        stop, or go on
  n or +, b or -           the next song, the song before
  1 to 99                  this scene of the song, when the one that sounds is over
  s or *                   stay: once more the passage that the artist marked
  q                        leave; the next start goes on from here
";

/// What the keyboard says.
enum Said {
    Key(Key),
    Quit,
    Unknown(String),
}

#[derive(Default)]
struct Args {
    self_test: bool,
    help: bool,
    songs: Option<PathBuf>,
    state: Option<PathBuf>,
    seconds: Option<f64>,
    hours: Option<f64>,
}

fn parse_args(mut args: impl Iterator<Item = String>) -> Result<Args, String> {
    let mut out = Args::default();
    while let Some(arg) = args.next() {
        let mut value = || args.next().ok_or_else(|| format!("{arg} needs a value"));
        match arg.as_str() {
            "--self-test" => out.self_test = true,
            "--help" | "-h" => out.help = true,
            "--state" => out.state = Some(value()?.into()),
            "--seconds" => out.seconds = Some(number(&value()?)?),
            "--hours" => out.hours = Some(number(&value()?)?),
            option if option.starts_with('-') => {
                return Err(format!("unknown option {option}; try --help"));
            }
            _ if out.songs.is_some() => return Err("one folder at a time; try --help".into()),
            _ => out.songs = Some(arg.into()),
        }
    }
    if out.songs.is_none() && !out.self_test && !out.help {
        return Err("which folder of songs? Try --help".into());
    }
    Ok(out)
}

fn number(text: &str) -> Result<f64, String> {
    match text.parse::<f64>() {
        Ok(n) if (0.0..=1e6).contains(&n) => Ok(n),
        _ => Err(format!("{text} is not a number from 0 to 1000000")),
    }
}

/// One line for the log. With nobody listening a line may have nowhere to go, and that is no reason to stop playing.
fn say(line: impl std::fmt::Display) {
    let _ = writeln!(std::io::stdout(), "{line}");
}

fn main() {
    selftest::become_child_if_asked();
    let code = match blueprint_testkit::args().and_then(parse_args) {
        Err(error) => {
            eprintln!("{error}");
            2
        }
        Ok(args) if args.help => {
            print!("{HELP}");
            0
        }
        Ok(args) if args.self_test => {
            let report = selftest::run(args.hours.unwrap_or(selftest::HOURS));
            print!("{}", report.render());
            report.exit_code()
        }
        Ok(args) => {
            if let Some(songs) = &args.songs {
                live(songs, &args);
            }
            0
        }
    };
    std::process::exit(code);
}

/// Play until told to quit. There is no error that ends it: a player that cannot save still plays, and one that cannot
/// play waits for its songs and for a sound card.
fn live(songs: &Path, args: &Args) {
    let folder = args.state.clone().unwrap_or_else(home);
    let (store, before) = match Store::open(&folder) {
        Ok((store, before)) => (Some(store), before),
        Err(error) => {
            say(format!("it will forget what it plays: {error}"));
            (None, None)
        }
    };
    let mut kept = before.unwrap_or_default();
    say(&kept);
    let mut machine = Machine::new(CpalHost::new(), songs.to_path_buf(), kept.clone());
    let (to_save, saving) = keep(store);
    let keys = listen();

    let started = Instant::now();
    let end = args.seconds.map(Duration::from_secs_f64);
    while end.is_none_or(|end| started.elapsed() < end) {
        match keys.recv_timeout(TURN) {
            Ok(Said::Quit) => break,
            Ok(Said::Key(key)) => machine.press(key),
            Ok(Said::Unknown(line)) => say(format!("no key does {line:?}")),
            Err(RecvTimeoutError::Timeout) => {}
            // No keyboard, or it is gone. The songs go on.
            Err(RecvTimeoutError::Disconnected) => thread::sleep(TURN),
        }
        for line in machine.turn(started.elapsed()) {
            say(line);
        }
        // A key, a new scene or a new song.
        if machine.is_news(&kept) {
            kept = machine.state().clone();
            let _ = to_save.send(kept.clone());
        }
    }
    // Closing the channel ends the thread once the last state is saved.
    drop(to_save);
    let _ = saving.join();
    say(&kept);
}

/// Where to remember if nobody says. systemd names a folder for a service that asks for one.
fn home() -> PathBuf {
    if let Some(folder) = std::env::var_os("STATE_DIRECTORY") {
        return folder.into();
    }
    let home = std::env::var_os("HOME").or_else(|| std::env::var_os("USERPROFILE"));
    PathBuf::from(home.unwrap_or_default()).join(".headless-sasplay-player")
}

/// A thread for saving. A memory card can take a second to say that something is written, and the next song cannot wait.
fn keep(store: Option<Store>) -> (Sender<State>, JoinHandle<()>) {
    let (to_save, states) = mpsc::channel::<State>();
    let thread = thread::spawn(move || {
        let Some(mut store) = store else { return };
        // A card that is full or worn out fails at every scene. One line about it is enough.
        let mut said = String::new();
        while let Ok(state) = states.recv() {
            // Only the last of several changes matters.
            let state = states.try_iter().last().unwrap_or(state);
            match store.save(&state) {
                Ok(()) => said.clear(),
                Err(error) if error != said => {
                    say(format!("not saved: {error}"));
                    said = error;
                }
                Err(_) => {}
            }
        }
    });
    (to_save, thread)
}

/// A thread for the keys: one line, one key. Whatever can write lines can work the player.
fn listen() -> Receiver<Said> {
    let (said, keys) = mpsc::channel();
    thread::spawn(move || {
        for line in std::io::stdin().lock().lines().map_while(Result::ok) {
            let what = match Key::read(&line) {
                Some(key) => Said::Key(key),
                None if line.trim() == "q" => Said::Quit,
                None => Said::Unknown(line),
            };
            if said.send(what).is_err() {
                return;
            }
        }
    });
    keys
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn options_are_read() {
        let args = |list: &[&str]| parse_args(list.iter().map(|s| s.to_string()));
        let a = args(&["songs", "--state", "/tmp/x", "--seconds", "2.5"]).unwrap();
        assert_eq!(a.songs, Some("songs".into()));
        assert_eq!((a.state, a.seconds), (Some("/tmp/x".into()), Some(2.5)));
        assert!(args(&["--self-test", "--hours", "72"]).unwrap().self_test);
        for wrong in [
            &[][..],
            &["a", "b"],
            &["a", "--state"],
            &["a", "--hours", "-1"],
            &["a", "--seconds", "NaN"],
            &["a", "--now"],
        ] {
            assert!(args(wrong).is_err(), "{wrong:?}");
        }
    }
}
