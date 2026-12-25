//! The mixer's command line: play a mix through the default device, write it to a WAV file, or run the self-test. The
//! faders belong on a page, and `web/` has the engine for one.

#![forbid(unsafe_code)]

use std::io::{BufRead, Write};
use std::sync::{Arc, mpsc};
use std::time::Duration;

use aethergate::{Direction, Host, OpenRequest};
use aethergate_cpal::CpalHost;
use cantrips::gain::{MIN_DB, gain_to_db};
use mixer::engine::{self, Control};
use mixer::settings::{Insert, OFF, Settings, TRACKS};
use mixer::{music, selftest};

/// Every allocation goes through `runecraft-rt`'s guarded allocator. If the audio callback ever allocates or frees, the
/// program stops at once and says so.
#[global_allocator]
static GUARD: runecraft_rt::alloc_guard::GuardedAlloc = runecraft_rt::alloc_guard::GuardedAlloc;

const HELP: &str = "\
mixer: blueprint 28, the mixer

USAGE
  mixer                      list the tracks and where the faders stand
  mixer --play               play the mix in a loop, with meters, until Enter
  mixer --render mix.wav     write it to a 24-bit WAV file with no audio device
  mixer --self-test          run the headless checks; exit 0 if all pass

OPTIONS
  --flat             every fader at 0 dB, everything in the middle
  --solo <names>     only these tracks, for example --solo bass,keys
  --mute <names>     all but these
  --insert <n=e>     another effect in a track's insert, for example --insert bass=dark
  --rounds <n>       how often --render plays the four bars (default 1)
  --replace          write over a file that is there already
";

struct Args {
    help: bool,
    self_test: bool,
    replace: bool,
    play: bool,
    render: Option<String>,
    rounds: usize,
    settings: Settings,
}

fn parse_args(mut args: impl Iterator<Item = String>) -> Result<Args, String> {
    let mut out = Args {
        help: false,
        self_test: false,
        replace: false,
        play: false,
        render: None,
        rounds: 1,
        settings: Settings::OURS,
    };
    let (mut flat, mut solo, mut mute) = (false, Vec::new(), Vec::new());
    let mut inserts = Vec::new();
    while let Some(arg) = args.next() {
        let mut value = || args.next().ok_or_else(|| format!("{arg} needs a value"));
        match arg.as_str() {
            "--help" | "-h" => out.help = true,
            "--self-test" => out.self_test = true,
            "--replace" => out.replace = true,
            "--play" => out.play = true,
            "--flat" => flat = true,
            "--render" => out.render = Some(value()?),
            "--solo" => solo = tracks(&value()?)?,
            "--mute" => mute = tracks(&value()?)?,
            "--insert" => inserts.push(insert(&value()?)?),
            "--rounds" => match value()?.parse() {
                Ok(n @ 1..=100) => out.rounds = n,
                _ => return Err("--rounds takes a number from 1 to 100".into()),
            },
            other => return Err(format!("unknown option {other}; try --help")),
        }
    }
    if flat {
        out.settings = Settings::FLAT;
    }
    for (number, strip) in out.settings.strips.iter_mut().enumerate() {
        strip.solo = solo.contains(&number);
        strip.mute = mute.contains(&number);
    }
    for (number, insert) in inserts {
        out.settings.strips[number].insert = insert;
    }
    Ok(out)
}

fn tracks(names: &str) -> Result<Vec<usize>, String> {
    let find = |name: &str| {
        let at = music::NAMES
            .iter()
            .position(|known| known.eq_ignore_ascii_case(name));
        at.ok_or_else(|| format!("no track {name}; there are {}", music::NAMES.join(", ")))
    };
    names.split(',').map(find).collect()
}

fn insert(words: &str) -> Result<(usize, Insert), String> {
    let (name, effect) = words
        .split_once('=')
        .ok_or("--insert takes a track and an effect, for example bass=dark")?;
    let number = tracks(name)?[0];
    let known = Insert::ALL
        .iter()
        .find(|e| e.1.eq_ignore_ascii_case(effect));
    let (insert, _) = known.ok_or_else(|| {
        let names = Insert::ALL.map(|e| e.1).join(", ");
        format!("no effect {effect}; there are {names}")
    })?;
    Ok((number, *insert))
}

fn print_settings(settings: &Settings) {
    let level = |db: f32| {
        if db <= OFF {
            "off".into()
        } else {
            format!("{db:+.0} dB")
        }
    };
    println!("track     insert    fader     pan    echo      room");
    for (name, strip) in music::NAMES.iter().zip(&settings.strips) {
        let marks = match (strip.mute, strip.solo) {
            (true, _) => "  muted",
            (_, true) => "  solo",
            _ => "",
        };
        println!(
            "{name:<9} {:<9} {:<9} {:<+6.2} {:<9} {}{marks}",
            strip.insert.name(),
            level(strip.level_db),
            strip.pan,
            level(strip.echo_db),
            level(strip.room_db),
        );
    }
    println!("{:<19} {}", "Master", level(settings.master_db));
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
            if let Some(path) = &args.render {
                return render(&args, path).map(|()| 0);
            }
            print_settings(&args.settings);
            if args.play {
                play(&args.settings)?;
            }
            Ok(0)
        });
    std::process::exit(done.unwrap_or_else(|error| {
        eprintln!("{error}");
        1
    }));
}

fn load(control: &mut Control, settings: &Settings) -> Result<(), String> {
    let rate = control.rate();
    let sounds: Vec<Arc<[f32]>> = (0..TRACKS)
        .map(|number| music::track(number, rate).into())
        .collect();
    control.set(settings);
    control.load(&sounds)?;
    control.play();
    Ok(())
}

/// Write the mix to a WAV file with no audio device: the same engine, run by `aethergate`'s offline renderer.
fn render(args: &Args, path: &str) -> Result<(), String> {
    const RATE: u32 = 48_000;
    const BLOCK: usize = 256;
    let (mut renderer, mut control) = engine::offline(true, RATE, BLOCK as u32)?;
    load(&mut control, &args.settings)?;
    let frames = args.rounds * music::frames(RATE);
    let mut all = vec![0.0f32; 2 * (frames + control.late() as usize)];
    all.chunks_mut(2 * BLOCK)
        .for_each(|block| renderer.render(block));
    let sides = blueprint_testkit::deinterleave(&all[2 * control.late() as usize..], 2);
    let bytes = scriptorium_codec::encode_wav(&sides, RATE, scriptorium_codec::SampleFormat::I24)
        .map_err(|e| format!("could not encode the WAV: {e:?}"))?;
    blueprint_testkit::save(path, args.replace, |file| file.write_all(&bytes))?;
    let [left, right, ..] = control.meters()[TRACKS];
    println!(
        "{path}: {:.1} s, {}",
        frames as f64 / f64::from(RATE),
        match gain_to_db(left.max(right)) {
            MIN_DB => "silent".into(),
            db => format!("the loudest sample is {db:.1} dB"),
        }
    );
    Ok(())
}

/// Play the mix in a loop through the default output device until a line is typed.
fn play(settings: &Settings) -> Result<(), String> {
    let (process, ready) = engine::deferred(true);
    let stream = CpalHost::new()
        .open(&OpenRequest::new(Direction::Output), process)
        .map_err(|e| format!("could not open the default output device: {e:?}"))?;
    let mut control = ready
        .recv_timeout(Duration::from_secs(5))
        .map_err(|_| "the device opened but the engine was never prepared".to_string())??;
    load(&mut control, settings)?;
    println!("\nplaying; press Enter to stop");
    let (typed, line) = mpsc::channel();
    std::thread::spawn(move || {
        let _ = std::io::stdin().lock().read_line(&mut String::new());
        let _ = typed.send(());
    });
    while line.recv_timeout(Duration::from_millis(100)).is_err() && !stream.is_stopped() {
        // The device can be granted again at another rate. Then there is a new engine, and it needs the tracks.
        if let Ok(fresh) = ready.try_recv() {
            control = fresh?;
            load(&mut control, settings)?;
        }
        control.tick();
        let [left, right, ..] = control.meters()[TRACKS];
        let bar = |peak: f32| {
            let lit = ((60.0 + gain_to_db(peak)) / 3.0) as usize;
            format!("{:<20}", "█".repeat(lit.min(20)))
        };
        eprint!("\r{} {}", bar(left), bar(right));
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
    fn tracks_are_found_by_name_and_nonsense_is_refused() {
        let settings = args("--flat --solo bass,Keys --mute lead --insert bass=dark")
            .unwrap()
            .settings;
        let solo: Vec<usize> = (0..TRACKS).filter(|n| settings.strips[*n].solo).collect();
        assert_eq!(solo, [3, 4]);
        assert_eq!(settings.strips[3].insert, Insert::Dark);
        assert!(settings.strips[7].mute && settings.strips[0].level_db == 0.0);
        for line in [
            "--solo drums",
            "--rounds 0",
            "--solo",
            "--loud",
            "--insert bass=big",
        ] {
            assert!(args(line).is_err(), "{line}");
        }
    }
}
