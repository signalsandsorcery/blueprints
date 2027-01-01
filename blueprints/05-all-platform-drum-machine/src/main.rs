//! The drum machine's command line: play through the default audio device, render a WAV file, or run the
//! self-test.
//!
//! This file is the only part that knows about a terminal or a real device. Everything else is in the library and
//! runs the same way with no device at all.

#![forbid(unsafe_code)]

use std::io::{BufRead, Write};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::Receiver;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

use aethergate::{Direction, Host, OpenRequest};
use aethergate_cpal::CpalHost;
use drum_machine::engine::{self, Control, Settings};
use drum_machine::kit::{KITS, PAD_INFO, Sounds, kit_named, pad_named};
use drum_machine::pattern::{MAX_STEPS, Meter, Pattern, Step};
use drum_machine::selftest;
use drum_machine::shuffle::{Shuffle, Undo};
use drum_machine::style::{STYLES, Style, style_named};

/// Every allocation in this program goes through `runecraft-rt`'s guarded allocator. If the audio callback ever
/// allocates or frees, the program stops at once and says so, in debug and release builds alike. That is what makes
/// "the callback never allocates" a fact about this app and not a hope.
#[global_allocator]
static GUARD: runecraft_rt::alloc_guard::GuardedAlloc = runecraft_rt::alloc_guard::GuardedAlloc;

const HELP: &str = "\
drum-machine: blueprint 05, the all-platform drum machine

USAGE
  drum-machine [options]              play through the default output device; type commands
  drum-machine --seconds 10           play for ten seconds, print what happened, exit
  drum-machine --render beat.wav      write a 24-bit WAV file with no audio device
  drum-machine --self-test            run the headless checks; exit 0 if all pass

OPTIONS
  --style <name>       rock, house, hiphop, swing, waltz or ballad: a beat, its tempo
                       and swing, and a kit. The other options then change parts of it
  --tempo <bpm>        30 to 300 quarter notes a minute, in every meter (default 120)
  --swing <percent>    50 to 75; 50 is straight (default 50)
  --meter <name>       4/4, 3/4 or 6/8 (default 4/4)
  --kit <name>         acoustic, electronic, trap or synth: only the sounds
                       (default acoustic)
  --bars <n>           bars to render with --render (default 4)
  --rate <hz>          sample rate for --render (default 48000)
  --replace            write over a file that is there already

COMMANDS WHILE PLAYING
  play, stop           start and stop the bar
  tempo 96.5           change the tempo
  swing 62             change the swing
  meter 3/4            change the meter (the bar starts again)
  kick 5               toggle a step: off, hit, accent, off (steps count from 1)
  kick 5 X             set a step: X accent, x hit, . off
  hat x.x.x.x.x.x.x.x. set a pad's whole row
  hit kick             strike a drum now
  style hiphop         another beat, with its tempo, its swing and its kit
  kit electronic       other sounds; the beat stays
  shuffle kick         another sound for one drum; its steps stay
  shuffle              another sound for every drum
  undo                 go back to the beat and the sounds before the last change
  clear, demo          empty the pattern, or bring the demo beat back
  show, status         print the pattern, or what the audio side has done
  help, quit
";

struct Args {
    self_test: bool,
    replace: bool,
    help: bool,
    render: Option<String>,
    seconds: Option<f64>,
    bars: u64,
    rate: u32,
    pattern: Pattern,
    sounds: Sounds,
}

fn parse_args(args: impl Iterator<Item = String>) -> Result<Args, String> {
    let mut out = Args {
        self_test: false,
        replace: false,
        help: false,
        render: None,
        seconds: None,
        bars: 4,
        rate: 48_000,
        pattern: Pattern::demo(),
        sounds: KITS[0].1,
    };
    // The style first, wherever it stands: the other options are changes to it.
    let args: Vec<String> = args.collect();
    if let Some(at) = args.iter().position(|arg| arg == "--style") {
        let name = args.get(at + 1).ok_or("--style needs a value")?;
        let style = style(name)?;
        (out.pattern, out.sounds) = (style.pattern(), style.sounds());
    }
    let mut args = args.into_iter();
    while let Some(arg) = args.next() {
        let mut value = |name: &str| args.next().ok_or_else(|| format!("{name} needs a value"));
        match arg.as_str() {
            "--self-test" => out.self_test = true,
            "--replace" => out.replace = true,
            "--help" | "-h" => out.help = true,
            "--render" => out.render = Some(value("--render")?),
            "--seconds" => out.seconds = Some(number(&value("--seconds")?)?),
            "--bars" => out.bars = number(&value("--bars")?)?.clamp(1.0, 10_000.0) as u64,
            "--rate" => out.rate = number(&value("--rate")?)?.clamp(8_000.0, 192_000.0) as u32,
            "--tempo" => out.pattern = out.pattern.with_tempo(milli_bpm(&value("--tempo")?)?),
            "--swing" => out.pattern = out.pattern.with_swing(number(&value("--swing")?)? as u8),
            "--meter" => {
                out.pattern = out.pattern.with_meter(Meter::parse(&value("--meter")?)?);
            }
            "--style" => drop(value("--style")?),
            "--kit" => out.sounds = kit(&value("--kit")?)?,
            other => return Err(format!("unknown option {other}; try --help")),
        }
    }
    Ok(out)
}

fn kit(name: &str) -> Result<Sounds, String> {
    kit_named(name).ok_or_else(|| {
        let names = KITS.map(|(name, _)| name).join(", ");
        format!("unknown kit {name}; there are {names}")
    })
}

fn style(name: &str) -> Result<&'static Style, String> {
    style_named(name).ok_or_else(|| {
        let names = STYLES.map(|style| style.name).join(", ");
        format!("unknown style {name}; there are {names}")
    })
}

fn number(text: &str) -> Result<f64, String> {
    match text.trim().parse::<f64>() {
        Ok(n) if n.is_finite() && n >= 0.0 => Ok(n),
        _ => Err(format!("{text} is not a number")),
    }
}

fn milli_bpm(text: &str) -> Result<u32, String> {
    Ok((number(text)? * 1000.0).round().min(1e9) as u32)
}

/// What a typed line asks for.
#[derive(Debug, PartialEq)]
enum Asked {
    /// The pattern was changed; apply it.
    Apply(Pattern),
    /// Strike a pad.
    Hit(usize),
    /// Another beat, and the sounds that go with it.
    Style(Pattern, Sounds),
    /// Put these sounds on.
    Choose(Sounds),
    /// Another sound for one pad, or for all.
    Shuffle(Option<usize>),
    /// Back to the beat and the sounds before.
    Undo,
    Play,
    Stop,
    Show,
    Status,
    Help,
    Quit,
    Nothing,
    Unknown(String),
}

/// Read one typed line against the current pattern.
fn read_line(pattern: &Pattern, line: &str) -> Asked {
    let words: Vec<&str> = line.split_whitespace().collect();
    match words.as_slice() {
        [] => Asked::Nothing,
        ["play"] => Asked::Play,
        ["stop"] => Asked::Stop,
        ["show"] => Asked::Show,
        ["status"] => Asked::Status,
        ["help"] | ["?"] => Asked::Help,
        ["quit"] | ["exit"] | ["q"] => Asked::Quit,
        ["clear"] => Asked::Apply(Pattern {
            steps: Pattern::empty().steps,
            ..*pattern
        }),
        ["demo"] => Asked::Apply(Pattern {
            steps: Pattern::demo().steps,
            ..*pattern
        }),
        ["style", name] => match style(name) {
            Ok(style) => Asked::Style(style.pattern(), style.sounds()),
            Err(e) => Asked::Unknown(e),
        },
        ["kit", name] => kit(name).map_or_else(Asked::Unknown, Asked::Choose),
        ["hit", pad] => match pad_named(pad) {
            Some(pad) => Asked::Hit(pad),
            None => Asked::Unknown(format!("there is no drum called {pad}")),
        },
        ["shuffle"] => Asked::Shuffle(None),
        ["shuffle", pad] => match pad_named(pad) {
            Some(pad) => Asked::Shuffle(Some(pad)),
            None => Asked::Unknown(format!("there is no drum called {pad}")),
        },
        ["undo"] => Asked::Undo,
        ["tempo", bpm] => match milli_bpm(bpm) {
            Ok(m) => Asked::Apply(pattern.with_tempo(m)),
            Err(e) => Asked::Unknown(e),
        },
        ["swing", percent] => match number(percent) {
            Ok(p) => Asked::Apply(pattern.with_swing(p as u8)),
            Err(e) => Asked::Unknown(e),
        },
        ["meter", meter] => match Meter::parse(meter) {
            Ok(m) => Asked::Apply(pattern.with_meter(m)),
            Err(e) => Asked::Unknown(e),
        },
        [pad, rest @ ..] => {
            let Some(index) = pad_named(pad) else {
                return Asked::Unknown(format!("unknown command {pad}; type help"));
            };
            match rest {
                [first] if first.parse::<usize>().is_err() => {
                    Asked::Apply(pattern.with_row(PAD_INFO[index].name, first))
                }
                [step] | [step, _] => {
                    let steps = pattern.meter.steps();
                    let Some(step) = step
                        .parse::<usize>()
                        .ok()
                        .filter(|s| (1..=steps).contains(s))
                    else {
                        return Asked::Unknown(format!("steps go from 1 to {steps}"));
                    };
                    let now = pattern.steps[index][step - 1];
                    let to = match rest.get(1) {
                        None => now.next(),
                        Some(&"X") => Step::Accent,
                        Some(&"x") => Step::On,
                        Some(&".") => Step::Off,
                        Some(other) => return Asked::Unknown(format!("{other} is not X, x or .")),
                    };
                    Asked::Apply(pattern.with_step(index, step - 1, to))
                }
                _ => Asked::Unknown(format!("{pad} needs a step, or a row of {MAX_STEPS} steps")),
            }
        }
    }
}

fn main() {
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
            let report = selftest::run();
            print!("{}", report.render());
            report.exit_code()
        }
        Ok(args) => {
            let done = match &args.render {
                Some(path) => render(&args, path).map(|()| 0),
                None => live(&args),
            };
            done.unwrap_or_else(|error| {
                eprintln!("{error}");
                1
            })
        }
    };
    std::process::exit(code);
}

fn choose(control: &mut Control, sounds: Sounds) -> Result<(), String> {
    match control.choose(sounds) {
        true => Ok(()),
        false => Err("the engine is too busy to take other sounds".into()),
    }
}

/// Render the pattern to a WAV file with no audio device: the same engine, run by `aethergate`'s offline renderer.
fn render(args: &Args, path: &str) -> Result<(), String> {
    const BLOCK: usize = 256;
    let (mut renderer, mut control) =
        engine::offline(Settings::default(), args.rate, BLOCK as u32)?;
    choose(&mut control, args.sounds)?;
    control.apply(&args.pattern)?;
    let origin = control.play()?.effective;
    let bar = control.map().frame_at(args.pattern.meter.bar_ticks());
    let end = origin + args.bars * bar;
    // Half a second more, so the last sounds ring out.
    let total = end + u64::from(args.rate) / 2;

    let (mut left, mut right) = (Vec::new(), Vec::new());
    let mut block = vec![0.0f32; BLOCK * 2];
    let mut stopping = false;
    while control.now() < total {
        // Ask for the stop on the last bar line as soon as that frame is within reach of a change.
        if !stopping && control.earliest() + BLOCK as u64 >= end {
            control.stop_at(end)?;
            stopping = true;
        }
        control.pump()?;
        renderer.render(&mut block);
        for frame in block.as_chunks::<2>().0 {
            left.push(frame[0]);
            right.push(frame[1]);
        }
    }
    // The file starts on the first beat.
    let skip = origin as usize;
    let bytes = scriptorium_codec::encode_wav(
        &[&left[skip..], &right[skip..]],
        args.rate,
        scriptorium_codec::SampleFormat::I24,
    )
    .map_err(|e| format!("could not encode the WAV: {e:?}"))?;
    blueprint_testkit::save(path, args.replace, |file| file.write_all(&bytes))?;

    let stats = control.stats();
    println!(
        "{path}: {} bars of {} at {} Hz, {} hits, {:.2} s, limiter up to {:.1} dB",
        args.bars,
        args.pattern.meter,
        args.rate,
        stats.hits,
        (left.len() - skip) as f64 / f64::from(args.rate),
        stats.reduction_db
    );
    Ok(())
}

/// Play through the default output device until told to stop.
fn live(args: &Args) -> Result<i32, String> {
    let host = CpalHost::new();
    let (process, ready) = engine::deferred(Settings::default());
    let stream = host
        .open(&OpenRequest::new(Direction::Output), process)
        .map_err(|e| format!("could not open the default output device: {e:?}"))?;
    let mut control = ready
        .recv_timeout(Duration::from_secs(5))
        .map_err(|_| "the device opened but the engine was never prepared".to_string())??;
    let granted = stream.granted();
    println!(
        "{}: {} at {} Hz, {} channels, up to {} frames a callback",
        host.name(),
        granted.device.0,
        granted.rate,
        granted.channels,
        granted.max_frames_per_call
    );

    choose(&mut control, args.sounds)?;
    control.apply(&args.pattern)?;
    control.play()?;
    print!("{}", control.pattern().grid());
    let control = Arc::new(Mutex::new(control));
    let running = Arc::new(AtomicBool::new(true));
    let pump = {
        let (control, running) = (Arc::clone(&control), Arc::clone(&running));
        std::thread::spawn(move || keep_feeding(&control, &running, &ready))
    };

    let started = Instant::now();
    match args.seconds {
        Some(seconds) => {
            while started.elapsed().as_secs_f64() < seconds && !stream.is_stopped() {
                std::thread::sleep(Duration::from_millis(50));
            }
        }
        None => {
            println!("type help for the commands, quit to leave");
            talk(&control, &|| stream.is_stopped());
        }
    }

    running.store(false, Ordering::Release);
    let _ = pump.join();
    let stats = control
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .stats();
    let device = stream.counters().read();
    let (ended, reason) = (stream.is_stopped(), stream.ended_by());
    stream.close();
    println!(
        "played {:.1} s: {} hits, {} late, {} stolen, limiter up to {:.1} dB; device: {} callbacks, {} starved, {} late",
        stats.frames as f64 / f64::from(granted_rate(&control)),
        stats.hits,
        stats.late_events + stats.late_changes,
        stats.steals,
        stats.reduction_db,
        device.callbacks,
        device.starved,
        device.late
    );
    if ended {
        eprintln!("the device stopped the stream: {reason:?}");
        return Ok(3);
    }
    if device.panics > 0 || stats.hits == 0 {
        eprintln!("no drum was played");
        return Ok(1);
    }
    Ok(0)
}

fn granted_rate(control: &Mutex<Control>) -> u32 {
    control
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .rate()
        .max(1)
}

/// The control thread: every few milliseconds, compile the next stretch of events for the audio side. If the
/// device is granted again at another rate, carry the pattern over to the engine built for it.
fn keep_feeding(
    control: &Mutex<Control>,
    running: &AtomicBool,
    ready: &Receiver<Result<Control, String>>,
) {
    while running.load(Ordering::Acquire) {
        {
            let mut control = control.lock().unwrap_or_else(PoisonError::into_inner);
            if let Ok(Ok(mut fresh)) = ready.try_recv() {
                let (pattern, playing) = (*control.pattern(), control.is_playing());
                if fresh.choose(*control.sounds())
                    && fresh.apply(&pattern).is_ok()
                    && (!playing || fresh.play().is_ok())
                {
                    *control = fresh;
                }
            }
            if let Err(error) = control.pump() {
                eprintln!("the sequencer stopped: {error}");
                return;
            }
        }
        std::thread::sleep(Duration::from_millis(4));
    }
}

/// Read commands from the terminal until `quit`, the end of input, or the device stopping.
fn talk(control: &Mutex<Control>, stopped: &dyn Fn() -> bool) {
    let stdin = std::io::stdin();
    let mut line = String::new();
    let sounds = *control
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .sounds();
    // Any number will do as a seed, so that each start shuffles differently.
    let seed = std::process::id().wrapping_mul(0x9e37_79b9);
    let mut shuffle = Shuffle::new(sounds, seed);
    let mut undo = Undo::default();
    loop {
        print!("> ");
        let _ = std::io::stdout().flush();
        line.clear();
        if stdin.lock().read_line(&mut line).unwrap_or(0) == 0 || stopped() {
            return;
        }
        let mut control = control.lock().unwrap_or_else(PoisonError::into_inner);
        let asked = read_line(control.pattern(), &line);
        let was = (*control.pattern(), *control.sounds());
        let done = match asked {
            Asked::Quit => return,
            Asked::Nothing => Ok(()),
            Asked::Help => {
                print!("{HELP}");
                Ok(())
            }
            Asked::Show => {
                print!("{}", control.pattern().grid());
                Ok(())
            }
            Asked::Status => {
                let stats = control.stats();
                println!(
                    "{:.1} s played: {} hits, {} stolen, {} refused, {} late, {} dropped, limiter up to {:.1} dB",
                    stats.frames as f64 / f64::from(control.rate()),
                    stats.hits,
                    stats.steals,
                    stats.refused,
                    stats.late_events + stats.late_changes,
                    stats.overflowed + stats.log_dropped,
                    stats.reduction_db
                );
                Ok(())
            }
            Asked::Play => control.play().map(|_| ()),
            Asked::Stop => control.stop().map(|_| ()),
            Asked::Apply(pattern) => play_on(&mut control, &pattern),
            Asked::Style(pattern, sounds) => play_on(&mut control, &pattern)
                .and_then(|()| put_on(&mut control, shuffle.choose(sounds))),
            Asked::Hit(pad) => match control.tap(pad, Step::Accent) {
                true => Ok(()),
                false => Err("too many hits are waiting".into()),
            },
            Asked::Choose(sounds) => put_on(&mut control, shuffle.choose(sounds)),
            Asked::Shuffle(Some(pad)) => put_on(&mut control, shuffle.pad(pad)),
            Asked::Shuffle(None) => put_on(&mut control, shuffle.all()),
            Asked::Undo => match undo.back() {
                Some((pattern, sounds)) => {
                    let done = play_on(&mut control, &pattern)
                        .and_then(|()| put_on(&mut control, shuffle.choose(sounds)));
                    if let Err(error) = done {
                        println!("{error}");
                    }
                    continue;
                }
                None => Err("there is nothing to undo".into()),
            },
            Asked::Unknown(text) => {
                println!("{text}");
                Ok(())
            }
        };
        if let Err(error) = done {
            println!("{error}");
        }
        if was != (*control.pattern(), *control.sounds()) {
            undo.keep(was);
        }
    }
}

/// Play this beat from where the bar is now on, and show it.
fn play_on(control: &mut Control, pattern: &Pattern) -> Result<(), String> {
    let applied = control.apply(pattern)?;
    print!("{}", pattern.grid());
    if let Some(change) = applied.steps.or(applied.tempo) {
        println!("heard from frame {}", change.effective);
    }
    Ok(())
}

/// Make the chosen sounds heard, and say which they are.
fn put_on(control: &mut Control, sounds: Sounds) -> Result<(), String> {
    choose(control, sounds)?;
    let names = PAD_INFO.iter().zip(sounds).map(|(info, n)| match n {
        0 => format!("{} synth", info.name),
        n => format!("{} {n}", info.name),
    });
    println!("{}", names.collect::<Vec<_>>().join(", "));
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn args(list: &[&str]) -> Result<Args, String> {
        parse_args(list.iter().map(|s| s.to_string()))
    }

    #[test]
    fn options_set_the_pattern() {
        let a = args(&[
            "--tempo", "96.5", "--swing", "62", "--meter", "6/8", "--bars", "2",
        ])
        .unwrap();
        assert_eq!(
            (a.pattern.milli_bpm, a.pattern.swing, a.pattern.meter),
            (96_500, 62, Meter::SixEight)
        );
        assert_eq!(a.bars, 2);
        assert!(args(&["--tempo"]).is_err());
        assert!(args(&["--meter", "7/8"]).is_err());
        assert!(args(&["--loud"]).is_err());
        assert_eq!(args(&["--kit", "hiphop"]).unwrap().sounds, [3; 8]);
        assert!(args(&["--kit", "jazz"]).is_err());
        assert_eq!(args(&["--kit", "trap"]).unwrap().sounds, [3; 8]);
        let a = args(&["--tempo", "90", "--style", "house", "--kit", "synth"]).unwrap();
        assert_eq!((a.pattern.milli_bpm, a.pattern.swing), (90_000, 54));
        assert_eq!(a.sounds, [0; 8]);
        assert!(args(&["--style"]).is_err());
        assert!(args(&["--style", "polka"]).is_err());
        assert!(args(&["--self-test"]).unwrap().self_test);
    }

    #[test]
    fn a_step_toggles_through_hit_accent_and_off() {
        let p = Pattern::empty();
        let Asked::Apply(p) = read_line(&p, "kick 5") else {
            panic!()
        };
        assert_eq!(p.steps[0][4], Step::On);
        let Asked::Apply(p) = read_line(&p, "kick 5") else {
            panic!()
        };
        assert_eq!(p.steps[0][4], Step::Accent);
        let Asked::Apply(p) = read_line(&p, "kick 5") else {
            panic!()
        };
        assert_eq!(p.steps[0][4], Step::Off);
        let Asked::Apply(p) = read_line(&p, "snare 16 X") else {
            panic!()
        };
        assert_eq!(p.steps[1][15], Step::Accent);
    }

    #[test]
    fn a_row_a_tempo_and_a_meter_are_read() {
        let p = Pattern::empty();
        let Asked::Apply(p) = read_line(&p, "hat x.x.X...") else {
            panic!()
        };
        assert_eq!(
            p.steps[2][..5],
            [Step::On, Step::Off, Step::On, Step::Off, Step::Accent]
        );
        let Asked::Apply(p) = read_line(&p, "tempo 133.7") else {
            panic!()
        };
        assert_eq!(p.milli_bpm, 133_700);
        let Asked::Apply(p) = read_line(&p, "meter 3/4") else {
            panic!()
        };
        assert_eq!(p.meter, Meter::ThreeFour);
        // Step 13 does not exist in 3/4.
        assert!(matches!(read_line(&p, "kick 13"), Asked::Unknown(_)));
        assert!(matches!(read_line(&p, "meter 7/8"), Asked::Unknown(_)));
        let Asked::Apply(cleared) = read_line(&p, "clear") else {
            panic!()
        };
        assert_eq!(
            (cleared.steps, cleared.milli_bpm),
            (Pattern::empty().steps, 133_700)
        );
    }

    #[test]
    fn other_lines() {
        let p = Pattern::demo();
        assert_eq!(read_line(&p, "  "), Asked::Nothing);
        assert_eq!(read_line(&p, "play"), Asked::Play);
        assert_eq!(read_line(&p, "quit"), Asked::Quit);
        assert_eq!(read_line(&p, "kit synth"), Asked::Choose([0; 8]));
        let hiphop = style_named("hiphop").unwrap();
        assert_eq!(
            read_line(&p, "style hiphop"),
            Asked::Style(hiphop.pattern(), [3; 8])
        );
        assert!(matches!(read_line(&p, "style polka"), Asked::Unknown(_)));
        assert_eq!(read_line(&p, "shuffle"), Asked::Shuffle(None));
        assert_eq!(read_line(&p, "shuffle snare"), Asked::Shuffle(Some(1)));
        assert_eq!(read_line(&p, "undo"), Asked::Undo);
        assert_eq!(read_line(&p, "hit clap"), Asked::Hit(4));
        assert!(matches!(read_line(&p, "shuffle bell"), Asked::Unknown(_)));
        assert!(matches!(read_line(&p, "cowbell 3"), Asked::Unknown(_)));
        assert!(matches!(read_line(&p, "kick 3 loud"), Asked::Unknown(_)));
        assert!(matches!(read_line(&p, "tempo fast"), Asked::Unknown(_)));
    }
}
