//! The count-in recorder's command line: record through the default input and output devices, render the click
//! track to a WAV file, or run the self-test. The microphone is opened only for `--microphone`.
//!
//! This file is the only part that knows about a terminal or a real device. Everything else is in the library and
//! runs the same way against simulated devices.

#![forbid(unsafe_code)]

use std::io::Write;
use std::time::{Duration, Instant};

use aethergate::{Direction, Host, OpenRequest};
use aethergate_cpal::CpalHost;
use blueprint_testkit::made_up_input;
use count_in_recorder::click::Settings;
use count_in_recorder::engine::{self, Counters, TimeSource};
use count_in_recorder::recorder::{Phase, Recorder, StreamFacts, Take};
use count_in_recorder::selftest;

/// Every allocation in this program goes through `runecraft-rt`'s guarded allocator. If either audio callback ever
/// allocates or frees, the program stops at once and says so, in debug and release builds alike.
#[global_allocator]
static GUARD: runecraft_rt::alloc_guard::GuardedAlloc = runecraft_rt::alloc_guard::GuardedAlloc;

const HELP: &str = "\
count-in-recorder: blueprint 06, the count-in recorder

USAGE
  count-in-recorder [options]              count in, record a made-up input, show its level, report
  count-in-recorder --microphone           the same with your default input; nothing else opens a microphone
  count-in-recorder --out take.wav         the same, and write the take as a 24-bit WAV file
  count-in-recorder --render clicks.wav    write the click track with no audio device
  count-in-recorder --self-test            run the headless checks; exit 0 if all pass

OPTIONS
  --tempo <bpm>        30 to 300 (default 120)
  --beats <n>          beats in a bar, 1 to 12 (default 4)
  --count-in <bars>    0 to 4 (default 1)
  --bars <n>           bars to record, 1 to 64 (default 2)
  --rate <hz>          sample rate for --render (default 48000)
  --replace            write over a file that is there already
";

struct Args {
    self_test: bool,
    replace: bool,
    help: bool,
    microphone: bool,
    render: Option<String>,
    out: Option<String>,
    rate: u32,
    settings: Settings,
}

fn parse_args(args: impl Iterator<Item = String>) -> Result<Args, String> {
    let mut out = Args {
        self_test: false,
        replace: false,
        help: false,
        microphone: false,
        render: None,
        out: None,
        rate: 48_000,
        settings: Settings::default(),
    };
    let mut args = args;
    while let Some(arg) = args.next() {
        let mut value = |name: &str| args.next().ok_or_else(|| format!("{name} needs a value"));
        match arg.as_str() {
            "--self-test" => out.self_test = true,
            "--replace" => out.replace = true,
            "--microphone" => out.microphone = true,
            "--help" | "-h" => out.help = true,
            "--render" => out.render = Some(value("--render")?),
            "--out" => out.out = Some(value("--out")?),
            "--rate" => out.rate = number(&value("--rate")?)?.clamp(8_000.0, 192_000.0) as u32,
            "--tempo" => {
                out.settings.milli_bpm =
                    (number(&value("--tempo")?)? * 1000.0).round().min(1e9) as u32
            }
            "--beats" => out.settings.beats_per_bar = number(&value("--beats")?)?.min(1e6) as u32,
            "--count-in" => {
                out.settings.count_in_bars = number(&value("--count-in")?)?.min(1e6) as u32
            }
            "--bars" => out.settings.record_bars = number(&value("--bars")?)?.min(1e6) as u32,
            other => return Err(format!("unknown option {other}; try --help")),
        }
    }
    out.settings.check()?;
    Ok(out)
}

fn number(text: &str) -> Result<f64, String> {
    match text.trim().parse::<f64>() {
        Ok(n) if n.is_finite() && n >= 0.0 => Ok(n),
        _ => Err(format!("{text} is not a number")),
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
                None => record(&args),
            };
            done.unwrap_or_else(|error| {
                eprintln!("{error}");
                1
            })
        }
    };
    std::process::exit(code);
}

/// The click track, with no audio device: the same player, run by `aethergate`'s offline renderer.
fn render(args: &Args, path: &str) -> Result<(), String> {
    let track = selftest::render(args.settings, args.rate, &[256])?;
    write_wav(path, args.replace, &[&track, &track], args.rate)?;
    println!(
        "{path}: {} bars of count-in and {} recorded, at {} bpm, {} Hz, {:.2} s, fingerprint {:016x}",
        args.settings.count_in_bars,
        args.settings.record_bars,
        f64::from(args.settings.milli_bpm) / 1000.0,
        args.rate,
        track.len() as f64 / f64::from(args.rate),
        blueprint_testkit::fingerprint(&track)
    );
    Ok(())
}

fn write_wav(path: &str, replace: bool, channels: &[&[f32]], rate: u32) -> Result<(), String> {
    let bytes = scriptorium_codec::encode_wav(channels, rate, scriptorium_codec::SampleFormat::I24)
        .map_err(|e| format!("could not encode the WAV: {e:?}"))?;
    blueprint_testkit::save(path, replace, |file| file.write_all(&bytes))
}

fn db(linear: f32) -> String {
    if linear <= 0.0 {
        "-inf".into()
    } else {
        format!("{:.1}", cantrips::gain::gain_to_db(linear))
    }
}

/// Count in, record and report. The output is the default device; the input is it only for `--microphone`.
fn record(args: &Args) -> Result<i32, String> {
    // Asked before the first beat: a take that finds no place is lost.
    if let Some(path) = &args.out {
        blueprint_testkit::may_write(path, args.replace)?;
    }
    let t0 = Instant::now();
    let (player, capture, wiring) = engine::parts(args.settings, TimeSource::Since(t0));
    let host = CpalHost::new();
    // The input first, so it is running when the first beat sounds.
    let input = if args.microphone {
        host.open(&OpenRequest::new(Direction::Input), Box::new(capture))
            .map_err(|e| format!("could not open the default input device: {e:?}"))?
    } else {
        println!("{}", made_up_input::NO_MICROPHONE);
        made_up_input::open(Box::new(capture), 48_000).map_err(|e| e.to_string())?
    };
    let output = host
        .open(&OpenRequest::new(Direction::Output), Box::new(player))
        .map_err(|e| format!("could not open the default output device: {e:?}"))?;
    let (gi, go) = (input.granted(), output.granted());
    for (what, g) in [("output", go), ("input", gi)] {
        println!(
            "{what}: {} at {} Hz, {} channels, period {} frames; latency reported: {:?}; capture time: {}; clock domain: {:?}",
            g.device.0,
            g.rate,
            g.channels,
            g.period_frames,
            g.latency,
            g.capture_time,
            g.clock_domain
        );
    }
    let mut rec = Recorder::new(
        args.settings,
        wiring,
        StreamFacts::output(go),
        StreamFacts::input(gi, true),
    )?;

    // Ten level lines a second, until the last bar has been played.
    let mut shown = Instant::now();
    let deadline = Instant::now() + Duration::from_secs(600);
    loop {
        rec.pump();
        if input.is_stopped() || output.is_stopped() {
            break;
        }
        let phase = rec.phase();
        if phase == Phase::Played || Instant::now() > deadline {
            break;
        }
        if shown.elapsed() >= Duration::from_millis(100) {
            shown = Instant::now();
            let (peak, rms, _) = rec.level();
            let at = match phase {
                Phase::Starting => "starting".to_string(),
                Phase::CountIn(beat, of) => format!("count-in {beat}/{of}"),
                Phase::Recording(s, of) => format!("recording {s:.1}/{of:.1} s"),
                Phase::Played => String::new(),
            };
            println!(
                "{at:<24} peak {:>6} dBFS  rms {:>6} dBFS",
                db(peak),
                db(rms)
            );
        }
        std::thread::sleep(Duration::from_millis(5));
    }

    // Line the take up, then wait for the input to pass its end.
    let mut taken: Result<(Take, _), String> = Err("the streams stopped before the take".into());
    let wait = Instant::now();
    while wait.elapsed() < Duration::from_secs(3) && !input.is_stopped() {
        rec.pump();
        match rec.align() {
            Ok(a) if rec.has_take(&a) => {
                taken = rec.take(&a).map(|t| (t, a));
                break;
            }
            Ok(_) => taken = Err("the input did not reach the end of the take".into()),
            Err(why) => taken = Err(why),
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    let ended = (input.ended_by(), output.ended_by());
    let (ci, co) = (input.counters().read(), output.counters().read());
    input.close();
    output.close();
    rec.pump();

    let c = rec.counters();
    println!(
        "input: {} calls, {} frames dropped (the app's ring was full), {} frames lost (the device), {} clock jumps; output: {} calls",
        Counters::read(&c.in_calls),
        Counters::read(&c.in_dropped_frames),
        Counters::read(&c.in_lost_frames),
        Counters::read(&c.in_discontinuities),
        Counters::read(&c.out_calls),
    );
    println!(
        "devices: input {} late, {} starved; output {} late, {} starved",
        ci.late, ci.starved, co.late, co.starved
    );
    for gap in rec.gaps() {
        println!(
            "gap: {} frames at input frame {} ({} the device's)",
            gap.frames, gap.at, gap.device_lost
        );
    }
    if rec.gaps_unlisted() > 0 {
        println!("and {} more gaps, counted", rec.gaps_unlisted());
    }
    let (take, a) = match taken {
        Ok(t) => t,
        Err(e) => {
            eprintln!("no take: {e}; ended: {ended:?}");
            return Ok(3);
        }
    };
    println!(
        "lined up: downbeat at output frame {}, take from input frame {}; latency used: output {} frames, input {} frames; \
         call timing spread: output {:.1}, input {:.1} frames over {} and {} calls",
        a.downbeat,
        a.start,
        a.out_latency,
        a.in_latency,
        a.out_spread,
        a.in_spread,
        a.out_calls,
        a.in_calls
    );
    let left = &take.channels[0];
    let (peak, mean_square) = cantrips::meter::peak_and_mean_square(left);
    println!(
        "take: {:.2} s at {} Hz, peak {} dBFS, rms {} dBFS, {} gap(s)",
        left.len() as f64 / f64::from(take.rate),
        take.rate,
        db(peak),
        db(mean_square.sqrt()),
        take.gaps.len()
    );
    if let Some(path) = &args.out {
        write_wav(
            path,
            args.replace,
            &[&take.channels[0], &take.channels[1]],
            take.rate,
        )?;
        println!("{path}: written");
    }
    Ok(if take.gaps.is_empty() { 0 } else { 4 })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn args(list: &[&str]) -> Result<Args, String> {
        parse_args(list.iter().map(|s| s.to_string()))
    }

    #[test]
    fn options_set_the_session() {
        let a = args(&[
            "--tempo",
            "96.5",
            "--beats",
            "3",
            "--count-in",
            "2",
            "--bars",
            "4",
        ])
        .unwrap();
        assert_eq!(
            a.settings,
            Settings {
                milli_bpm: 96_500,
                beats_per_bar: 3,
                count_in_bars: 2,
                record_bars: 4
            }
        );
        assert!(args(&["--tempo"]).is_err());
        assert!(args(&["--tempo", "400"]).is_err());
        assert!(args(&["--bars", "0"]).is_err());
        assert!(args(&["--loud"]).is_err());
        assert!(args(&["--self-test"]).unwrap().self_test);
        // No microphone unless it is asked for by name.
        assert!(!a.microphone && !args(&["--out", "take.wav"]).unwrap().microphone);
        assert!(args(&["--microphone"]).unwrap().microphone);
    }
}
