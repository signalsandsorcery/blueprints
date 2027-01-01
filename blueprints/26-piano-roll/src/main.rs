//! The piano roll's command line: play the example or a MIDI file through the default device, write it to a WAV or a
//! MIDI file, or run the self-test. Notes are drawn on the page in `web/`.

#![forbid(unsafe_code)]

use std::io::{BufRead, Write};
use std::sync::mpsc;
use std::time::Duration;

use aethergate::{Direction, Host, OpenRequest};
use aethergate_cpal::CpalHost;
use piano_roll::clip::{Clip, TEMPOS};
use piano_roll::{engine, midi, selftest};

/// Every allocation goes through `runecraft-rt`'s guarded allocator. If the audio callback ever allocates or frees, the
/// program stops at once and says so.
#[global_allocator]
static GUARD: runecraft_rt::alloc_guard::GuardedAlloc = runecraft_rt::alloc_guard::GuardedAlloc;

const HELP: &str = "\
piano-roll: blueprint 26, the piano roll

USAGE
  piano-roll                       list the notes of the example
  piano-roll --play                play it in a loop until Enter
  piano-roll --render notes.wav    write it to a 24-bit WAV file with no audio device
  piano-roll --self-test           run the headless checks; exit 0 if all pass

OPTIONS
  --open <file>    the notes of a MIDI file in place of the example
  --save <file>    write the notes as a MIDI file
  --tempo <bpm>    30 to 300 quarter notes a minute (default 100, or the file's)
  --rounds <n>     how often --render plays the bars (default 2)
  --replace        write over a file that is there already

Notes are drawn on the page: cargo run --release -p piano-roll-web
";

struct Args {
    help: bool,
    self_test: bool,
    replace: bool,
    play: bool,
    render: Option<String>,
    save: Option<String>,
    rounds: u32,
    clip: Clip,
}

fn parse_args(mut args: impl Iterator<Item = String>) -> Result<Args, String> {
    let mut out = Args {
        help: false,
        self_test: false,
        replace: false,
        play: false,
        render: None,
        save: None,
        rounds: 2,
        clip: Clip::demo(),
    };
    while let Some(arg) = args.next() {
        let mut value = || args.next().ok_or_else(|| format!("{arg} needs a value"));
        match arg.as_str() {
            "--help" | "-h" => out.help = true,
            "--self-test" => out.self_test = true,
            "--replace" => out.replace = true,
            "--play" => out.play = true,
            "--render" => out.render = Some(value()?),
            "--open" => out.clip = open(&value()?)?,
            "--save" => out.save = Some(value()?),
            "--rounds" => out.rounds = number(&value()?, 1, 1_000)?,
            "--tempo" => out.clip.tempo = number(&value()?, TEMPOS.0, TEMPOS.1)?,
            other => return Err(format!("unknown option {other}; try --help")),
        }
    }
    Ok(out)
}

/// The notes of a MIDI file. What the file had beyond them is said, so that nothing is lost in silence.
fn open(path: &str) -> Result<Clip, String> {
    let problem = |e: std::io::Error| format!("could not read {path}: {e}");
    // Before it is read: no memory is taken for a file that is refused anyway.
    let size = std::fs::metadata(path).map_err(problem)?.len();
    midi::fits(size).map_err(|why| format!("{path} was not opened: {why}"))?;
    let bytes = std::fs::read(path).map_err(problem)?;
    let (clip, left) = midi::open(&bytes).map_err(|why| format!("{path} was not opened: {why}"))?;
    if !left.is_nothing() {
        eprintln!("{path} had more than the piano roll holds: {left}");
    }
    Ok(clip)
}

fn number(text: &str, low: u32, high: u32) -> Result<u32, String> {
    match text.parse() {
        Ok(n) if (low..=high).contains(&n) => Ok(n),
        _ => Err(format!("{text} is not a number from {low} to {high}")),
    }
}

/// The notes as a list. Beats are counted from 1.
fn print_notes(clip: &Clip) {
    const NAMES: [&str; 12] = [
        "C", "C#", "D", "D#", "E", "F", "F#", "G", "G#", "A", "A#", "B",
    ];
    println!(
        "{} bars of {}/{}, {} a minute\n",
        clip.bars, clip.beats, clip.unit, clip.tempo
    );
    println!("beat    length  key   velocity");
    let beat = clip.bar() as f64 / f64::from(clip.beats);
    for note in &clip.notes {
        let name = NAMES[usize::from(note.key % 12)];
        let key = format!("{name}{}", i32::from(note.key / 12) - 1);
        let (start, length) = (note.start as f64 / beat + 1.0, note.length as f64 / beat);
        println!("{start:<7.2} {length:<7.2} {key:<5} {}", note.velocity);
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
            if let Some(path) = &args.save {
                let bytes = midi::save(&args.clip).ok_or("these notes cannot be played")?;
                blueprint_testkit::save(path, args.replace, |file| file.write_all(&bytes))?;
                println!("{path}: {} bytes", bytes.len());
            }
            if let Some(path) = &args.render {
                return render(&args, path).map(|()| 0);
            }
            print_notes(&args.clip);
            if args.play {
                play(&args.clip)?;
            }
            Ok(0)
        });
    std::process::exit(done.unwrap_or_else(|error| {
        eprintln!("{error}");
        1
    }));
}

/// Write the notes to a WAV file with no audio device: the same engine, run by `aethergate`'s offline renderer.
fn render(args: &Args, path: &str) -> Result<(), String> {
    const RATE: u32 = 48_000;
    const BLOCK: usize = 256;
    let (mut renderer, mut control) = engine::offline(false, RATE, BLOCK as u32)?;
    control.apply(&args.clip)?;
    let origin = control.play(0)?;
    let whole = args.clip.length() * i64::from(args.rounds);
    let end = origin + args.clip.tempo_map(RATE)?.frame_at(whole);
    let (mut left, mut right) = (Vec::new(), Vec::new());
    let mut block = [0.0f32; 2 * BLOCK];
    let mut stopping = false;
    // Half a second more, so that the last notes fall away.
    while control.now() < end + u64::from(RATE) / 2 {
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
    let skip = origin as usize;
    let bytes = scriptorium_codec::encode_wav(
        &[&left[skip..], &right[skip..]],
        RATE,
        scriptorium_codec::SampleFormat::I24,
    )
    .map_err(|e| format!("could not encode the WAV: {e:?}"))?;
    blueprint_testkit::save(path, args.replace, |file| file.write_all(&bytes))?;
    let stats = control.stats();
    println!(
        "{path}: {} notes, {:.1} s, limiter up to {:.1} dB",
        stats.notes,
        (left.len() - skip) as f64 / f64::from(RATE),
        stats.reduction_db
    );
    Ok(())
}

/// Play the notes in a loop through the default output device until a line is typed.
fn play(clip: &Clip) -> Result<(), String> {
    let (process, ready) = engine::deferred(false);
    let stream = CpalHost::new()
        .open(&OpenRequest::new(Direction::Output), process)
        .map_err(|e| format!("could not open the default output device: {e:?}"))?;
    let mut control = ready
        .recv_timeout(Duration::from_secs(5))
        .map_err(|_| "the device opened but the engine was never prepared".to_string())??;
    control.apply(clip)?;
    control.play(0)?;
    println!("\nplaying; press Enter to stop");
    let (typed, line) = mpsc::channel();
    std::thread::spawn(move || {
        let _ = std::io::stdin().lock().read_line(&mut String::new());
        let _ = typed.send(());
    });
    while line.recv_timeout(Duration::from_millis(4)).is_err() && !stream.is_stopped() {
        // The device can be granted again at another rate. Then there is a new engine, and it needs the notes.
        if let Ok(fresh) = ready.try_recv() {
            control = fresh?;
            control.apply(clip)?;
            control.play(0)?;
        }
        control.pump()?;
    }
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
    fn what_makes_no_sense_is_refused() {
        assert_eq!(args("--tempo 133 --rounds 3").unwrap().clip.tempo, 133);
        for line in [
            "--tempo 20",
            "--tempo",
            "--rounds 0",
            "--loud",
            "--open",
            "--open /nowhere/at/all.mid",
        ] {
            assert!(args(line).is_err(), "{line}");
        }
    }
}
