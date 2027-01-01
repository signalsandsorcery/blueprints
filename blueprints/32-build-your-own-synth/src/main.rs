//! The synth's command line: list the controls, play the demo tune through the default device, write it to a WAV
//! file, or run the self-test.

#![forbid(unsafe_code)]

use std::io::{BufRead, Write};
use std::sync::mpsc;
use std::time::Duration;

use aethergate::{Direction, Host, OpenRequest};
use aethergate_cpal::CpalHost;
use cantrips_synth::{Curve, Param, Unit};
use my_synth::engine::{self, Control, Frame};
use my_synth::selftest;
use my_synth::tune::DEMO;
use my_synth::voice::TABLE;

/// Every allocation goes through `runecraft-rt`'s guarded allocator. If the audio callback ever allocates or frees, the
/// program stops at once and says so.
#[global_allocator]
static GUARD: runecraft_rt::alloc_guard::GuardedAlloc = runecraft_rt::alloc_guard::GuardedAlloc;

const HELP: &str = "\
my-synth: blueprint 32, build your own synth

USAGE
  my-synth                      list the controls
  my-synth --play               play four bars in a loop; type `cutoff 300` to turn a knob, Enter to stop
  my-synth --render synth.wav   write the four bars to a 24-bit WAV file with no audio device
  my-synth --self-test          run the headless checks; exit 0 if all pass

OPTIONS
  --set <control>=<value>   a control by its id, as often as you like: --set cutoff=300 --set shape=pulse
  --replace                 write over a file that is there already
";

struct Args {
    help: bool,
    self_test: bool,
    replace: bool,
    play: bool,
    render: Option<String>,
    /// Controls to set before the first note: the place in the table, and the value.
    set: Vec<(usize, f32)>,
}

fn parse_args(mut args: impl Iterator<Item = String>) -> Result<Args, String> {
    let mut out = Args {
        help: false,
        self_test: false,
        replace: false,
        play: false,
        render: None,
        set: Vec::new(),
    };
    while let Some(arg) = args.next() {
        let mut value = || args.next().ok_or_else(|| format!("{arg} needs a value"));
        match arg.as_str() {
            "--help" | "-h" => out.help = true,
            "--self-test" => out.self_test = true,
            "--replace" => out.replace = true,
            "--play" => out.play = true,
            "--render" => out.render = Some(value()?),
            "--set" => {
                let text = value()?;
                let (id, to) = text
                    .split_once('=')
                    .ok_or_else(|| format!("{text} is not <control>=<value>"))?;
                out.set.push(setting(id, to)?);
            }
            other => return Err(format!("unknown option {other}; try --help")),
        }
    }
    Ok(out)
}

/// A control's place in the table and a value for it, from its id and a number or the name of a choice.
fn setting(id: &str, value: &str) -> Result<(usize, f32), String> {
    let place = TABLE
        .iter()
        .position(|control| control.id == id)
        .ok_or_else(|| {
            format!("there is no control {id}; run my-synth with no option to see them")
        })?;
    let control = &TABLE[place];
    let chosen = control
        .choices
        .iter()
        .position(|name| name.eq_ignore_ascii_case(value));
    let number = match chosen {
        Some(choice) => choice as f32,
        None => value
            .parse()
            .map_err(|_| format!("{value} is not a value for {id}"))?,
    };
    if !(control.min..=control.max).contains(&number) {
        return Err(format!("{id} goes from {} to {}", control.min, control.max));
    }
    Ok((place, number))
}

/// A control's value with its unit, or the name of the choice.
fn shown(control: &Param, value: f32) -> String {
    if let Some(name) = control.choices.get(value as usize) {
        return (*name).to_string();
    }
    let unit = match control.unit {
        Unit::Hertz => " Hz",
        Unit::Seconds => " s",
        Unit::Semitones => " semitones",
        Unit::Percent => " %",
        Unit::Decibels => " dB",
        Unit::None => "",
    };
    format!("{value}{unit}")
}

fn print_controls() {
    println!(
        "{:<11} {:<20} {:<14} {:<26} knob",
        "id", "name", "now", "range"
    );
    for control in &TABLE {
        let range = match control.choices {
            [] => format!("{} to {}", control.min, shown(control, control.max)),
            names => names.join(", ").to_lowercase(),
        };
        let knob = match control.curve {
            Curve::Linear => "even steps",
            Curve::Log => "even factors",
            Curve::Steps => "a choice",
        };
        println!(
            "{:<11} {:<20} {:<14} {:<26} {knob}",
            control.id,
            control.name,
            shown(control, control.default),
            range
        );
    }
    println!("\nmy-synth --play to hear it, --help for the rest");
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
            if args.play {
                return play(&args).map(|()| 0);
            }
            print_controls();
            Ok(0)
        });
    std::process::exit(done.unwrap_or_else(|error| {
        eprintln!("{error}");
        1
    }));
}

/// Sets the controls of the command line, then sends the tune. Returns the frame its last key goes up on.
fn begin(control: &mut Control, set: &[(usize, f32)], from: Frame) -> Result<Frame, String> {
    for (place, value) in set {
        if !control.set(*place, *value, 0) {
            return Err("too many settings at once".into());
        }
    }
    control
        .play(&DEMO, from)
        .ok_or_else(|| "no room for the tune".to_string())
}

/// Write the tune to a WAV file with no audio device: the same engine, run by `aethergate`'s offline renderer.
fn render(args: &Args, path: &str) -> Result<(), String> {
    const RATE: u32 = 48_000;
    const BLOCK: usize = 256;
    let (mut renderer, mut control) = engine::offline(RATE, BLOCK as u32)?;
    // A second more than the keys are down, so that the last notes die away.
    let end = begin(&mut control, &args.set, 0)? + Frame::from(RATE);
    let (mut left, mut right) = (Vec::new(), Vec::new());
    let mut block = [0.0f32; 2 * BLOCK];
    while control.now() < end {
        renderer.render(&mut block);
        for frame in block.as_chunks::<2>().0 {
            left.push(frame[0]);
            right.push(frame[1]);
        }
    }
    let bytes =
        scriptorium_codec::encode_wav(&[&left, &right], RATE, scriptorium_codec::SampleFormat::I24)
            .map_err(|e| format!("could not encode the WAV: {e:?}"))?;
    blueprint_testkit::save(path, args.replace, |file| file.write_all(&bytes))?;
    let stats = control.stats();
    let peak = left.iter().fold(0.0f32, |peak, x| peak.max(x.abs()));
    println!(
        "{path}: {} notes, {:.1} s, peak {peak:.2}, trouble {}",
        DEMO.notes.len(),
        left.len() as f64 / f64::from(RATE),
        stats.trouble
    );
    Ok(())
}

/// Play the tune in a loop through the default output device. A typed line `cutoff 300` turns a knob, an empty line
/// stops.
fn play(args: &Args) -> Result<(), String> {
    let (process, ready) = engine::deferred();
    let stream = CpalHost::new()
        .open(&OpenRequest::new(Direction::Output), process)
        .map_err(|e| format!("could not open the default output device: {e:?}"))?;
    let mut control = ready
        .recv_timeout(Duration::from_secs(5))
        .map_err(|_| "the device opened but the engine was never prepared".to_string())?
        .map_err(|e| e.to_string())?;
    // A tenth of a second ahead, so that the first notes are not late.
    let ahead = |control: &Control| control.now() + Frame::from(control.rate()) / 10;
    let mut from = ahead(&control);
    begin(&mut control, &args.set, from)?;
    println!(
        "playing; type a control and a value (cutoff 300, shape pulse, voices one), or Enter to stop"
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
    while !stream.is_stopped() {
        match lines.recv_timeout(Duration::from_millis(20)) {
            Ok(line) if line.trim().is_empty() => break,
            Ok(line) => {
                let mut words = line.split_whitespace();
                let turned = setting(words.next().unwrap_or(""), words.next().unwrap_or(""));
                match turned {
                    Ok((place, value)) => {
                        control.set(place, value, 0);
                        println!("{} = {}", TABLE[place].id, shown(&TABLE[place], value));
                    }
                    Err(error) => println!("{error}"),
                }
            }
            Err(mpsc::RecvTimeoutError::Timeout) => {}
            Err(mpsc::RecvTimeoutError::Disconnected) => break,
        }
        // The device can be granted again at another rate. Then there is a new engine, and it needs the tune.
        if let Ok(fresh) = ready.try_recv() {
            control = fresh.map_err(|e| e.to_string())?;
            from = ahead(&control);
            begin(&mut control, &args.set, from)?;
        }
        // The tune again, when the last bar is nearly over.
        let length = DEMO.length(control.rate());
        if control.now() + Frame::from(control.rate()) / 2 >= from + length {
            from += length;
            control
                .play(&DEMO, from)
                .ok_or_else(|| "no room for the tune".to_string())?;
        }
    }
    stream.close();
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use my_synth::voice::{CUTOFF, SHAPE, VOICES};

    fn args(line: &str) -> Result<Args, String> {
        parse_args(line.split_whitespace().map(String::from))
    }

    #[test]
    fn settings_are_read_by_id_as_numbers_or_names() {
        let read =
            args("--set cutoff=300 --set shape=pulse --set voices=One --render a.wav").unwrap();
        assert_eq!(read.set, [(CUTOFF, 300.0), (SHAPE, 3.0), (VOICES, 1.0)]);
        assert_eq!(read.render.as_deref(), Some("a.wav"));
        assert!(!read.play && !read.self_test && !read.help);
    }

    #[test]
    fn what_makes_no_sense_is_refused() {
        for line in [
            "--set",
            "--set cutoff",
            "--set cutoff=loud",
            "--set cutoff=5",
            "--set cutoff=nan",
            "--set knob=1",
            "--set shape=5",
            "--render",
            "--loud",
        ] {
            assert!(args(line).is_err(), "{line}");
        }
    }

    #[test]
    fn values_are_shown_with_their_unit_or_name() {
        assert_eq!(shown(&TABLE[CUTOFF], 300.0), "300 Hz");
        assert_eq!(shown(&TABLE[SHAPE], 3.0), "Pulse");
    }
}
