//! The sampler's command line: hear a tune with one of the three sounds or with a file of your own, or write it to a WAV
//! file. The keys to play by hand are on the page in `web/`.

#![forbid(unsafe_code)]

use std::io::Write;
use std::sync::Arc;
use std::time::Duration;

use aethergate::{Direction, Host, OpenRequest};
use aethergate_cpal::CpalHost;
use sampler::patch::Patch;
use sampler::sound::Sound;
use sampler::{demo, engine, selftest, tune};
use scriptorium_codec::{SampleFormat, encode_wav};

/// Every allocation goes through `runecraft-rt`'s guarded allocator. If the audio callback ever allocates or frees, the
/// program stops at once and says so.
#[global_allocator]
static GUARD: runecraft_rt::alloc_guard::GuardedAlloc = runecraft_rt::alloc_guard::GuardedAlloc;

const HELP: &str = "\
sampler: blueprint 27, the sampler

USAGE
  sampler [sound] [how it is played]                   play a tune with it, until Ctrl+C
  sampler [sound] [how it is played] --save tune.wav   write the tune to a WAV file, with no audio device
  sampler --self-test                                  run the headless checks; exit 0 if all pass

SOUND
  reed, strings or bell, or a WAV or AIFF file. Without one: reed

HOW IT IS PLAYED, places in seconds of the sound
  --root <key>          the key on which it has its own pitch, 0 to 127; 60 is middle C
  --cents <n>           fine tuning, -100 to 100 hundredths of a half step
  --range <from> <to>   play only this part
  --loop <from> <to>    repeat this part while a key is held
  --find                move the end of the loop to where it is heard least
  --crossfade <ms>      fade the end of the loop into its beginning
  --attack <ms>         how long it takes to reach its level
  --release <ms>        how long it takes to fall away
  --replace             write over a file that is there already

To play it by hand, build the page: cargo run --release -p sampler-web
";

#[derive(Clone, Copy, Debug, PartialEq)]
enum Change {
    Root(f64),
    Cents(f64),
    Range(f64, f64),
    Loop(f64, f64),
    Find,
    Crossfade(f64),
    Attack(f64),
    Release(f64),
}

#[derive(Debug, Default)]
struct Args {
    help: bool,
    self_test: bool,
    replace: bool,
    sound: Option<String>,
    save: Option<String>,
    changes: Vec<Change>,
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
        let mut part = || {
            let (from, to) = (number(0.0, 3_600.0)?, number(0.0, 3_600.0)?);
            if from < to {
                Ok((from, to))
            } else {
                Err(format!("{arg} needs a beginning and a later end"))
            }
        };
        let change = match arg.as_str() {
            "--help" | "-h" => {
                out.help = true;
                continue;
            }
            "--self-test" => {
                out.self_test = true;
                continue;
            }
            "--replace" => {
                out.replace = true;
                continue;
            }
            "--save" => {
                out.save = Some(value()?);
                continue;
            }
            "--root" => Change::Root(number(0.0, 127.0)?),
            "--cents" => Change::Cents(number(-100.0, 100.0)?),
            "--range" => part().map(|(from, to)| Change::Range(from, to))?,
            "--loop" => part().map(|(from, to)| Change::Loop(from, to))?,
            "--find" => Change::Find,
            "--crossfade" => Change::Crossfade(number(0.0, 10_000.0)?),
            "--attack" => Change::Attack(number(0.0, 10_000.0)?),
            "--release" => Change::Release(number(0.0, 10_000.0)?),
            other if !other.starts_with('-') && out.sound.is_none() => {
                out.sound = Some(other.into());
                continue;
            }
            other => return Err(format!("unknown option {other}; try --help")),
        };
        out.changes.push(change);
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
            let (sound, patch) = open(args.sound.as_deref().unwrap_or("reed"))?;
            let patch = changed(patch, &sound, &args.changes);
            tell(&sound, &patch);
            match &args.save {
                Some(path) => save(Arc::new(sound), patch, path, args.replace)?,
                None => play(&Arc::new(sound), patch)?,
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

/// One of the three sounds by its name, or a file.
fn open(name: &str) -> Result<(Sound, Patch), String> {
    let known = demo::NAMES
        .iter()
        .position(|n| n.eq_ignore_ascii_case(name));
    if let Some(number) = known {
        return Ok(demo::sound(number));
    }
    let mut sound = Sound::read(bytes_of(name)?).map_err(|e| format!("{name}: {e}"))?;
    sound.name = name.into();
    let patch = Patch::whole(&sound);
    Ok((sound, patch))
}

fn changed(mut patch: Patch, sound: &Sound, changes: &[Change]) -> Patch {
    let frames = |second: f64| (second * f64::from(sound.hertz())).round() as usize;
    for change in changes {
        match *change {
            Change::Root(root) => patch.root = root,
            Change::Cents(cents) => patch.cents = cents,
            Change::Range(from, to) => (patch.start, patch.end) = (frames(from), frames(to)),
            Change::Loop(from, to) => {
                patch.looping = true;
                (patch.loop_start, patch.loop_end) = (frames(from), frames(to));
            }
            Change::Find => patch = patch.find_loop(sound),
            Change::Crossfade(ms) => patch.crossfade = frames(ms / 1000.0),
            Change::Attack(ms) => patch.attack_ms = ms,
            Change::Release(ms) => patch.release_ms = ms,
        }
    }
    patch.settled(sound)
}

fn tell(sound: &Sound, patch: &Patch) {
    let seconds = |frame: usize| frame as f64 / f64::from(sound.hertz());
    let (from, to) = (seconds(patch.start), seconds(patch.end));
    println!("{}: from {from:.3} s to {to:.3} s", sound.name);
    if patch.looping {
        let (from, to) = (seconds(patch.loop_start), seconds(patch.loop_end));
        let fade = 1000.0 * seconds(patch.crossfade);
        println!("the loop: from {from:.4} s to {to:.4} s, faded over {fade:.0} ms");
    }
}

/// Play the tune through the default output device.
fn play(sound: &Arc<Sound>, patch: Patch) -> Result<(), String> {
    let (process, ready) = engine::deferred();
    let stream = CpalHost::new()
        .open(&OpenRequest::new(Direction::Output), process)
        .map_err(|e| format!("could not open the default output device: {e:?}"))?;
    println!("playing; Ctrl+C ends it");
    let mut wait = Duration::from_secs(5);
    let mut control = None;
    while !stream.is_stopped() {
        // The device can be granted again at another rate. Then there is a new engine, and it begins again.
        if let Ok(fresh) = ready.recv_timeout(wait) {
            let mut fresh = fresh?;
            fresh.set_sound(Arc::clone(sound), patch)?;
            fresh.play()?;
            control = Some(fresh);
        }
        let control = control
            .as_mut()
            .ok_or("the device opened but the engine was never prepared")?;
        wait = Duration::from_millis(50);
        while control.report().is_some() {}
    }
    Err("the device stopped".into())
}

/// The tune once, and what rings after it.
fn save(sound: Arc<Sound>, patch: Patch, path: &str, replace: bool) -> Result<(), String> {
    const BLOCK: usize = 256;
    let (mut renderer, mut control) = engine::offline(demo::RATE, BLOCK as u32)?;
    control.set_sound(sound, patch)?;
    control.play()?;
    let length = tune::events(demo::RATE).1;
    let mut sides = [Vec::new(), Vec::new()];
    let mut block = [0.0f32; 2 * BLOCK];
    // It ends just before the tune begins again.
    let mut render = |frames: usize| {
        for at in (0..frames).step_by(BLOCK) {
            let count = BLOCK.min(frames - at);
            renderer.render(&mut block[..2 * count]);
            for frame in block[..2 * count].as_chunks::<2>().0 {
                sides[0].push(frame[0]);
                sides[1].push(frame[1]);
            }
        }
    };
    render(length - 1);
    control.stop()?;
    let rings = 1.0 + patch.release_ms / 1000.0;
    render((rings * f64::from(demo::RATE)) as usize);
    let bytes = encode_wav(&sides, demo::RATE, SampleFormat::I24).map_err(|e| format!("{e:?}"))?;
    blueprint_testkit::save(path, replace, |file| file.write_all(&bytes))?;
    println!("saved {path}");
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn args(line: &str) -> Result<Args, String> {
        parse_args(line.split_whitespace().map(String::from))
    }

    #[test]
    fn a_file_that_is_too_large_is_refused_before_it_is_read() {
        let path = std::env::temp_dir().join(format!("sampler-too-large-{}", std::process::id()));
        std::fs::File::create(&path)
            .and_then(|file| file.set_len(LARGEST + 1))
            .unwrap();
        let answer = bytes_of(path.to_str().unwrap());
        std::fs::remove_file(&path).unwrap();
        assert!(answer.unwrap_err().contains("and the most is"));
    }

    #[test]
    fn changes_are_read_in_order_and_nonsense_is_refused() {
        let good =
            args("a.wav --root 62 --loop 0.5 1.25 --find --save t.wav --release 300").unwrap();
        assert_eq!(good.sound.as_deref(), Some("a.wav"));
        assert_eq!(good.save.as_deref(), Some("t.wav"));
        assert_eq!(
            good.changes,
            [
                Change::Root(62.0),
                Change::Loop(0.5, 1.25),
                Change::Find,
                Change::Release(300.0),
            ]
        );
        for line in [
            "a.wav b.wav",
            "--root 128",
            "--loop 2 1",
            "--loop 1",
            "--cents much",
            "--crossfade -5",
            "--faster",
        ] {
            assert!(args(line).is_err(), "{line}");
        }
    }
}
