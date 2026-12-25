//! The pedalboard's command line: hear a riff or a recording of your own through the pedals, let them change places while it
//! plays, or write the result to a WAV file. The board to play with by hand is on the page in `web/`.

#![forbid(unsafe_code)]

use std::io::Write;
use std::sync::Arc;
use std::time::{Duration, Instant};

use aethergate::{Direction, Host, OpenRequest};
use aethergate_cpal::CpalHost;
use pedalboard::engine::{self, Control};
use pedalboard::pedal::Kind;
use pedalboard::sound::Sound;
use pedalboard::{demo, selftest};
use scriptorium_codec::{SampleFormat, encode_wav};

/// Every allocation goes through `runecraft-rt`'s guarded allocator. If the audio callback ever allocates or frees, the
/// program stops at once and says so.
#[global_allocator]
static GUARD: runecraft_rt::alloc_guard::GuardedAlloc = runecraft_rt::alloc_guard::GuardedAlloc;

const HELP: &str = "\
pedalboard: blueprint 08, the pedalboard

USAGE
  pedalboard [sound] [the board]                   play it through the pedals, until Ctrl+C
  pedalboard [sound] [the board] --save out.wav    write one round to a WAV file, with no audio device
  pedalboard --self-test                           run the headless checks; exit 0 if all pass

SOUND
  picking, chords or lead, or a WAV or AIFF file. Without one: lead

THE BOARD
  --order <pedals>              the pedals from the sound to the way out, like drive,echo. Those left out are not on it.
                                Without it: squeeze,drive,tone,echo
  --set <pedal>.<knob>=<value>  turn a knob, like drive.level=-20 or echo.time=300
  --turns                       every four seconds the last pedal goes to the front, while it plays
  --replace                     write over a file that is there already

To play with it by hand, build the page: cargo run --release -p pedalboard-web
";

#[derive(Debug, PartialEq)]
struct Args {
    help: bool,
    self_test: bool,
    replace: bool,
    turns: bool,
    sound: Option<String>,
    save: Option<String>,
    order: Vec<Kind>,
    knobs: Vec<(Kind, usize, f32)>,
}

fn pedal(name: &str) -> Result<Kind, String> {
    let found = Kind::ALL
        .into_iter()
        .find(|kind| kind.name().eq_ignore_ascii_case(name));
    found.ok_or_else(|| format!("no pedal {name}; there are squeeze, drive, tone and echo"))
}

/// `drive.level=-20` as a pedal, the number of its knob and the value.
fn knob(text: &str) -> Result<(Kind, usize, f32), String> {
    let parts = text
        .split_once('=')
        .and_then(|(name, value)| Some((name.split_once('.')?, value)));
    let ((name, knob), value) =
        parts.ok_or_else(|| format!("{text} is not like drive.level=-20"))?;
    let kind = pedal(name)?;
    let number = kind
        .knobs()
        .iter()
        .position(|k| k.name.eq_ignore_ascii_case(knob));
    let Some(number) = number else {
        let names: Vec<_> = kind.knobs().iter().map(|k| k.name.to_lowercase()).collect();
        return Err(format!("{name} has no {knob}; it has {}", names.join(", ")));
    };
    let range = kind.knobs()[number];
    let value = value
        .parse::<f32>()
        .ok()
        .filter(|x| (range.least..=range.most).contains(x));
    let value = value.ok_or_else(|| {
        format!(
            "{name}.{knob} goes from {} to {} {}",
            range.least, range.most, range.unit
        )
    })?;
    Ok((kind, number + 1, value))
}

fn parse_args(mut args: impl Iterator<Item = String>) -> Result<Args, String> {
    let mut out = Args {
        help: false,
        self_test: false,
        replace: false,
        turns: false,
        sound: None,
        save: None,
        order: Kind::ALL.to_vec(),
        knobs: Vec::new(),
    };
    while let Some(arg) = args.next() {
        let mut value = || args.next().ok_or_else(|| format!("{arg} needs a value"));
        match arg.as_str() {
            "--help" | "-h" => out.help = true,
            "--self-test" => out.self_test = true,
            "--replace" => out.replace = true,
            "--turns" => out.turns = true,
            "--save" => out.save = Some(value()?),
            "--order" => out.order = value()?.split(',').map(pedal).collect::<Result<_, _>>()?,
            "--set" => out.knobs.push(knob(&value()?)?),
            other if !other.starts_with('-') && out.sound.is_none() => {
                out.sound = Some(other.into())
            }
            other => return Err(format!("unknown option {other}; try --help")),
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
            let sound = Arc::new(open(args.sound.as_deref().unwrap_or("lead"))?);
            match &args.save {
                Some(path) => save(&sound, &args, path)?,
                None => play(&sound, &args)?,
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

/// One of the three riffs by its name, or a file.
fn open(name: &str) -> Result<Sound, String> {
    let known = demo::NAMES
        .iter()
        .position(|n| n.eq_ignore_ascii_case(name));
    if let Some(number) = known {
        return Ok(demo::riff(number));
    }
    let mut sound = Sound::read(bytes_of(name)?).map_err(|e| format!("{name}: {e}"))?;
    sound.name = name.into();
    Ok(sound)
}

fn set_up(control: &mut Control, sound: &Arc<Sound>, args: &Args) -> Result<(), String> {
    control.arrange(&args.order)?;
    for (kind, knob, value) in &args.knobs {
        control.set(*kind, *knob, *value)?;
    }
    control.set_sound(Arc::clone(sound))?;
    control.play()
}

fn show(order: &[Kind]) {
    let names: Vec<_> = order.iter().map(|kind| kind.name()).collect();
    println!("  {}", names.join(" > "));
}

/// Play it through the default output device.
fn play(sound: &Arc<Sound>, args: &Args) -> Result<(), String> {
    let (process, ready) = engine::deferred();
    let stream = CpalHost::new()
        .open(&OpenRequest::new(Direction::Output), process)
        .map_err(|e| format!("could not open the default output device: {e:?}"))?;
    println!("playing {}; Ctrl+C ends it", sound.name);
    let mut order = args.order.clone();
    show(&order);
    let mut wait = Duration::from_secs(5);
    let mut control = None;
    let mut turned = Instant::now();
    while !stream.is_stopped() {
        // The device can be granted again at another rate. Then there is a new engine, and it begins again.
        if let Ok(fresh) = ready.recv_timeout(wait) {
            let mut fresh = fresh?;
            set_up(&mut fresh, sound, args)?;
            order.clone_from(&args.order);
            control = Some(fresh);
        }
        let control = control
            .as_mut()
            .ok_or("the device opened but the engine was never prepared")?;
        wait = Duration::from_millis(5);
        control.tend()?;
        while control.report().is_some() {}
        if args.turns && turned.elapsed() > Duration::from_secs(4) {
            turned = Instant::now();
            let turn = usize::from(!order.is_empty());
            order.rotate_right(turn);
            control.arrange(&order)?;
            show(&order);
        }
    }
    Err("the device stopped".into())
}

/// The sound once through the pedals, and two seconds of what rings after it.
fn save(sound: &Arc<Sound>, args: &Args, path: &str) -> Result<(), String> {
    const BLOCK: usize = 256;
    let rate = sound.hertz();
    let (mut renderer, mut control) = engine::offline(rate, BLOCK as u32)?;
    let mut block = [0.0f32; 2 * BLOCK];
    // The first cables fade in before the sound begins.
    control.arrange(&args.order)?;
    for _ in 0..rate as usize / 20 / BLOCK {
        renderer.render(&mut block);
    }
    set_up(&mut control, sound, args)?;
    let mut sides = [Vec::new(), Vec::new()];
    let frames = sound.samples()[0].len();
    let turn = 4 * rate as usize;
    let mut order = args.order.clone();
    let mut done = 0;
    while done < frames + 2 * rate as usize {
        // The last block of the sound is a short one, so that it does not begin again.
        let count = match frames.checked_sub(done) {
            Some(left @ 1..) => left.min(BLOCK),
            _ => BLOCK,
        };
        if done == frames {
            control.stop()?;
        }
        if args.turns && done / turn != (done + count) / turn {
            let turn = usize::from(!order.is_empty());
            order.rotate_right(turn);
            control.arrange(&order)?;
        }
        renderer.render(&mut block[..2 * count]);
        control.tend()?;
        while control.report().is_some() {}
        for frame in block[..2 * count].as_chunks::<2>().0 {
            sides[0].push(frame[0]);
            sides[1].push(frame[1]);
        }
        done += count;
    }
    let bytes = encode_wav(&sides, rate, SampleFormat::I24).map_err(|e| format!("{e:?}"))?;
    blueprint_testkit::save(path, args.replace, |file| file.write_all(&bytes))?;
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
        let path =
            std::env::temp_dir().join(format!("pedalboard-too-large-{}", std::process::id()));
        std::fs::File::create(&path)
            .and_then(|file| file.set_len(LARGEST + 1))
            .unwrap();
        let answer = bytes_of(path.to_str().unwrap());
        std::fs::remove_file(&path).unwrap();
        assert!(answer.unwrap_err().contains("and the most is"));
    }

    #[test]
    fn a_board_is_read_and_nonsense_is_refused() {
        let good =
            args("chords --order echo,Drive --set drive.level=-20 --set echo.time=300 --turns")
                .unwrap();
        assert_eq!(good.sound.as_deref(), Some("chords"));
        assert_eq!(good.order, [Kind::Echo, Kind::Drive]);
        assert_eq!(
            good.knobs,
            [(Kind::Drive, 3, -20.0), (Kind::Echo, 1, 300.0)]
        );
        assert!(good.turns);
        for line in [
            "a.wav b.wav",
            "--order",
            "--order drive,fuzz",
            "--set drive",
            "--set drive.level",
            "--set drive.bass=3",
            "--set echo.time=much",
            "--set echo.time=5000",
            "--louder",
        ] {
            assert!(args(line).is_err(), "{line}");
        }
    }
}
