//! The command line of blueprint 31: list the curves, change them, play the loop through the default device, write it
//! to a WAV file, or run the self-test. Drawing curves belongs on a page, and `web/` has the engine for one.

#![forbid(unsafe_code)]

use std::io::{BufRead, Write};
use std::sync::mpsc;
use std::time::Duration;

use aethergate::{Direction, Host, OpenRequest};
use aethergate_cpal::CpalHost;
use automation::curves::{BARS, BEATS, Curve, LENGTH, Song, TABLE, parameter};
use automation::engine::{self, Control};
use automation::selftest;
use procession::{Frame, PPQ, Ticks};

/// Every allocation goes through `runecraft-rt`'s guarded allocator. If the audio callback ever allocates or frees, the
/// program stops at once and says so.
#[global_allocator]
static GUARD: runecraft_rt::alloc_guard::GuardedAlloc = runecraft_rt::alloc_guard::GuardedAlloc;

const HELP: &str = "\
automation: blueprint 31, curves over a loop

USAGE
  automation                     list the curves: every point, and the value on each beat
  automation --play              play the loop with its curves until Enter
  automation --render loop.wav   write it to a 24-bit WAV file with no audio device
  automation --self-test         run the headless checks; exit 0 if all pass

The loop has 16 beats. Beat 0 is its beginning and beat 16 its end. The parameters are level (dB), cutoff (Hz),
pan (-1 to 1) and echo (0 to 1).

OPTIONS
  --flat                    begin with no curves: every parameter rests
  --clear <p>               take one parameter's points away, for example --clear pan
  --point <p@beat=value>    a point, for example --point cutoff@4=800
                            with the line to the next point: cutoff@4=800:bent (step, straight or bent)
  --rest <p=value>          where a parameter rests while it has no curve
  --tempo <bpm>             beats a minute, 40 to 240 (default 120)
  --tempo-at <beat=bpm>     another tempo from a beat on, for example --tempo-at 8=90
  --hand <p@from..to=value> a hand holds a parameter from one beat to another, counted from the start:
                            --hand cutoff@4..6=300
  --rounds <n>              how often --render plays the loop (default 2)
  --replace                 write over a file that is there already
";

/// A hand on a knob: the parameter, the value, and the beats it takes it on and lets it go on.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Held {
    parameter: usize,
    value: f32,
    from: f64,
    to: f64,
}

#[derive(Debug)]
struct Args {
    help: bool,
    self_test: bool,
    replace: bool,
    play: bool,
    render: Option<String>,
    rounds: u64,
    song: Song,
    hands: Vec<Held>,
}

fn number<T: std::str::FromStr>(word: &str) -> Result<T, String> {
    word.parse().map_err(|_| format!("{word} is not a number"))
}

fn which(id: &str) -> Result<usize, String> {
    let ids = TABLE.map(|row| row.id).join(", ");
    parameter(id).ok_or_else(|| format!("no parameter {id}; there are {ids}"))
}

/// A beat as a tick. Beat 16 is the loop's end.
fn tick(beat: f64) -> Result<Ticks, String> {
    if (0.0..=(BARS * BEATS) as f64).contains(&beat) {
        Ok((beat * PPQ as f64).round() as Ticks)
    } else {
        Err(format!("the loop has beats 0 to {}", BARS * BEATS))
    }
}

/// `cutoff@4=800:bent`
fn point(song: &mut Song, words: &str) -> Result<(), String> {
    let form = "--point takes a parameter, a beat and a value, for example cutoff@4=800:bent";
    let (id, rest) = words.split_once('@').ok_or(form)?;
    let (beat, rest) = rest.split_once('=').ok_or(form)?;
    let (value, line) = rest.split_once(':').unwrap_or((rest, "straight"));
    let curve = match line {
        "step" => Curve::Hold,
        "straight" => Curve::Linear,
        "bent" => Curve::Exponential,
        other => {
            return Err(format!(
                "no line {other}; there are step, straight and bent"
            ));
        }
    };
    song.set_point(which(id)?, tick(number(beat)?)?, number(value)?, curve)?;
    Ok(())
}

/// `cutoff@4..6=300`
fn hand(words: &str) -> Result<Held, String> {
    let form = "--hand takes a parameter, two beats and a value, for example cutoff@4..6=300";
    let (id, rest) = words.split_once('@').ok_or(form)?;
    let (beats, value) = rest.split_once('=').ok_or(form)?;
    let (from, to) = beats.split_once("..").ok_or(form)?;
    let held = Held {
        parameter: which(id)?,
        value: number(value)?,
        from: number(from)?,
        to: number(to)?,
    };
    if held.from >= 0.0 && held.from < held.to && held.value.is_finite() {
        Ok(held)
    } else {
        Err("a hand lets go after it takes".into())
    }
}

fn parse_args(mut args: impl Iterator<Item = String>) -> Result<Args, String> {
    let mut out = Args {
        help: false,
        self_test: false,
        replace: false,
        play: false,
        render: None,
        rounds: 2,
        song: Song::demo(),
        hands: Vec::new(),
    };
    while let Some(arg) = args.next() {
        let mut value = || args.next().ok_or_else(|| format!("{arg} needs a value"));
        match arg.as_str() {
            "--help" | "-h" => out.help = true,
            "--self-test" => out.self_test = true,
            "--replace" => out.replace = true,
            "--play" => out.play = true,
            "--render" => out.render = Some(value()?),
            "--flat" => out.song = Song::flat(),
            "--clear" => {
                let parameter = which(&value()?)?;
                while !out.song.points(parameter).is_empty() {
                    out.song.remove_point(parameter, 0)?;
                }
            }
            "--point" => point(&mut out.song, &value()?)?,
            "--rest" => {
                let words = value()?;
                let (id, value) = words
                    .split_once('=')
                    .ok_or("--rest takes a parameter and a value, for example pan=-0.5")?;
                out.song.set_rest(which(id)?, number(value)?)?;
            }
            "--tempo" => out.song.set_tempo(number(&value()?)?)?,
            "--tempo-at" => {
                let words = value()?;
                let (beat, bpm) = words
                    .split_once('=')
                    .ok_or("--tempo-at takes a beat and a tempo, for example 8=90")?;
                out.song.add_tempo(tick(number(beat)?)?, number(bpm)?)?;
            }
            "--hand" => out.hands.push(hand(&value()?)?),
            "--rounds" => match value()?.parse() {
                Ok(n @ 1..=100) => out.rounds = n,
                _ => return Err("--rounds takes a number from 1 to 100".into()),
            },
            other => return Err(format!("unknown option {other}; try --help")),
        }
    }
    Ok(out)
}

fn print_song(song: &Song) {
    let beat = |tick: Ticks| tick as f64 / PPQ as f64;
    for tempo in song.tempos() {
        let bpm = f64::from(tempo.milli_bpm) / 1000.0;
        println!("tempo   {bpm} beats a minute from beat {}", beat(tempo.at));
    }
    for (parameter, row) in TABLE.iter().enumerate() {
        let points = song.points(parameter);
        if points.is_empty() {
            println!(
                "\n{:<7} no curve: it rests at {} {}",
                row.id,
                song.rest(parameter),
                row.unit
            );
            continue;
        }
        println!("\n{:<7} {} points", row.id, points.len());
        for point in points {
            let line = match point.curve {
                Curve::Hold => "step",
                Curve::Linear => "straight",
                Curve::Exponential => "bent",
            };
            println!(
                "  beat {:<7} {:>9.2} {:<3} {line}",
                beat(point.at),
                point.value,
                row.unit
            );
        }
        let on_beats: Vec<String> = (0..BARS * BEATS)
            .map(|number| format!("{:.2}", song.value_at(parameter, number * PPQ)))
            .collect();
        println!("  on the beats: {}", on_beats.join(" "));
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
            if let Some(path) = &args.render {
                return render(&args, path).map(|()| 0);
            }
            print_song(&args.song);
            if args.play {
                play(&args)?;
            }
            Ok(0)
        });
    std::process::exit(done.unwrap_or_else(|error| {
        eprintln!("{error}");
        1
    }));
}

/// The hands of the command line as things to do, each on an output frame, in order.
fn moves(args: &Args, rate: u32, start: Frame) -> Result<Vec<(Frame, usize, Option<f32>)>, String> {
    let map = args.song.tempo_map(rate)?;
    let round = map.frame_at(LENGTH);
    let frame = |beat: f64| {
        let ticks = (beat * PPQ as f64).round() as Ticks;
        start + (ticks / LENGTH) as u64 * round + map.frame_at(ticks % LENGTH)
    };
    let mut moves = Vec::new();
    for held in &args.hands {
        moves.push((frame(held.from), held.parameter, Some(held.value)));
        moves.push((frame(held.to), held.parameter, None));
    }
    moves.sort_by_key(|(frame, ..)| *frame);
    Ok(moves)
}

/// Do the moves whose frame is as near as a change can be made now.
fn perform(
    control: &mut Control,
    moves: &mut Vec<(Frame, usize, Option<f32>)>,
) -> Result<(), String> {
    while let Some((frame, parameter, value)) = moves.first().copied() {
        if control.earliest() < frame {
            break;
        }
        moves.remove(0);
        match value {
            Some(value) => control.touch(parameter, value)?,
            None => control.release(parameter)?,
        };
    }
    Ok(())
}

/// Write the loop to a WAV file with no audio device: the same engine, run by `aethergate`'s offline renderer.
fn render(args: &Args, path: &str) -> Result<(), String> {
    const RATE: u32 = 48_000;
    const BLOCK: usize = 256;
    let (mut renderer, mut control) = engine::offline(false, RATE, BLOCK as u32)?;
    control.apply(&args.song)?;
    let start = control.play(0)?;
    let mut moves = moves(args, RATE, start)?;
    let frames = args.rounds * args.song.tempo_map(RATE)?.frame_at(LENGTH);
    let mut all = vec![0.0f32; 2 * (start + frames) as usize];
    for block in all.chunks_mut(2 * BLOCK) {
        perform(&mut control, &mut moves)?;
        control.pump()?;
        renderer.render(block);
    }
    let sides = blueprint_testkit::deinterleave(&all[2 * start as usize..], 2);
    let bytes = scriptorium_codec::encode_wav(&sides, RATE, scriptorium_codec::SampleFormat::I24)
        .map_err(|e| format!("could not encode the WAV: {e:?}"))?;
    blueprint_testkit::save(path, args.replace, |file| file.write_all(&bytes))?;
    let loudest = blueprint_testkit::peak(&all);
    println!(
        "{path}: {:.1} s, the loudest sample is {:.1} dB",
        frames as f64 / f64::from(RATE),
        cantrips::gain::gain_to_db(loudest)
    );
    Ok(())
}

/// Play the loop through the default output device until a line is typed.
fn play(args: &Args) -> Result<(), String> {
    let (process, ready) = engine::deferred(false);
    let stream = CpalHost::new()
        .open(&OpenRequest::new(Direction::Output), process)
        .map_err(|e| format!("could not open the default output device: {e:?}"))?;
    let begin = |control: &mut Control| {
        control.apply(&args.song)?;
        let start = control.play(0)?;
        moves(args, control.rate(), start)
    };
    let mut control = ready
        .recv_timeout(Duration::from_secs(5))
        .map_err(|_| "the device opened but the engine was never prepared".to_string())??;
    let mut moves = begin(&mut control)?;
    println!("\nplaying; press Enter to stop");
    let (typed, line) = mpsc::channel();
    std::thread::spawn(move || {
        let _ = std::io::stdin().lock().read_line(&mut String::new());
        let _ = typed.send(());
    });
    while line.recv_timeout(Duration::from_millis(5)).is_err() && !stream.is_stopped() {
        // The device can be granted again at another rate. Then there is a new engine, and it needs the song.
        if let Ok(fresh) = ready.try_recv() {
            control = fresh?;
            moves = begin(&mut control)?;
        }
        perform(&mut control, &mut moves)?;
        control.pump()?;
        if let Some(tick) = control.tick_at(control.now()) {
            eprint!("\rbeat {:>5.2}", tick as f64 / PPQ as f64);
        }
    }
    eprintln!();
    stream.close();
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use automation::curves::{CUTOFF, PAN};

    fn args(line: &str) -> Result<Args, String> {
        parse_args(line.split_whitespace().map(String::from))
    }

    #[test]
    fn points_tempos_and_hands_are_read_and_nonsense_is_refused() {
        let line = "--flat --point cutoff@4=800:bent --point CUTOFF@8.5=2000 --point pan@16=1:step \
                    --tempo 97.3 --tempo-at 8=90 --rest pan=-0.5 --hand cutoff@4..6=300 --rounds 3";
        let read = args(line).unwrap();
        let cutoff = read.song.points(CUTOFF);
        assert_eq!(
            (cutoff[0].at, cutoff[0].value, cutoff[0].curve),
            (4 * PPQ, 800.0, Curve::Exponential)
        );
        assert_eq!(
            (cutoff[1].at, cutoff[1].curve),
            (17 * PPQ / 2, Curve::Linear)
        );
        assert_eq!(read.song.points(PAN)[0].at, LENGTH);
        assert_eq!(read.song.rest(PAN), -0.5);
        assert_eq!(read.song.tempos().len(), 2);
        let held = Held {
            parameter: CUTOFF,
            value: 300.0,
            from: 4.0,
            to: 6.0,
        };
        assert_eq!((read.hands, read.rounds), (vec![held], 3));
        assert!(
            args("--clear cutoff")
                .unwrap()
                .song
                .points(CUTOFF)
                .is_empty()
        );
        for line in [
            "--point volume@1=2",
            "--point cutoff@17=800",
            "--point cutoff@1=x",
            "--point cutoff@1=800:round",
            "--point level@1=-6:bent",
            "--point cutoff",
            "--hand cutoff@6..4=300",
            "--hand cutoff@4=300",
            "--tempo 10",
            "--tempo-at 16=90",
            "--rest pan",
            "--rounds 0",
            "--render",
            "--loud",
        ] {
            assert!(args(line).is_err(), "{line}");
        }
    }

    #[test]
    fn a_hand_becomes_two_moves_on_their_frames() {
        let read = args("--hand pan@2..18=0.5").unwrap();
        // At 120 beats a minute and 48 000 frames a second a beat is 24 000 frames.
        let moves = moves(&read, 48_000, 1_000).unwrap();
        assert_eq!(moves, [(49_000, PAN, Some(0.5)), (433_000, PAN, None)]);
    }
}
