//! The explorer's command line: print a key's chords and why one leads to another, play a progression through the default
//! device, write it to a WAV file, or run the self-test.

#![forbid(unsafe_code)]

use std::io::{BufRead, Write};
use std::sync::mpsc;
use std::time::Duration;

use aethergate::{Direction, Host, OpenRequest};
use aethergate_cpal::CpalHost;
use music_theory_explorer::song::{Bar, MAX_BARS, METERS, Meter, Song};
use music_theory_explorer::theory::{DEGREES, Key, Scale};
use music_theory_explorer::{engine, selftest};

/// Every allocation goes through `runecraft-rt`'s guarded allocator. If the audio callback ever allocates or frees, the
/// program stops at once and says so.
#[global_allocator]
static GUARD: runecraft_rt::alloc_guard::GuardedAlloc = runecraft_rt::alloc_guard::GuardedAlloc;

const HELP: &str = "\
theory-explorer: blueprint 12, the music theory explorer

USAGE
  theory-explorer                      print the chords of C major and where each leads
  theory-explorer --play               and play a progression in a loop until Enter
  theory-explorer --render chords.wav  write it to a 24-bit WAV file with no audio device
  theory-explorer --self-test          run the headless checks; exit 0 if all pass

OPTIONS
  --key <name>         C, C#, Db, D ... B (default C)
  --scale <name>       major, minor, harmonic, dorian, mixolydian (default major)
  --sevenths           chords of four notes
  --bars <list>        chords by number, each with a meter if it is not 4/4: 1,5,6:7/8,4
                       (default 1,5,6,4; meters 4/4 3/4 5/4 6/8 7/8)
  --tempo <bpm>        40 to 240 quarter notes a minute (default 100)
  --rounds <n>         how often --render plays the bars (default 2)
  --replace            write over a file that is there already
";

struct Args {
    help: bool,
    self_test: bool,
    replace: bool,
    play: bool,
    render: Option<String>,
    rounds: u64,
    song: Song,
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
    };
    let (mut pitch, mut scale) = (0, Scale::Major);
    while let Some(arg) = args.next() {
        let mut value = || args.next().ok_or_else(|| format!("{arg} needs a value"));
        match arg.as_str() {
            "--help" | "-h" => out.help = true,
            "--self-test" => out.self_test = true,
            "--replace" => out.replace = true,
            "--play" => out.play = true,
            "--sevenths" => out.song.sevenths = true,
            "--render" => out.render = Some(value()?),
            "--rounds" => out.rounds = number(&value()?, 1, 1_000)?.into(),
            "--tempo" => out.song.tempo = number(&value()?, 40, 240)?,
            "--key" => pitch = pitch_named(&value()?)?,
            "--scale" => scale = scale_named(&value()?)?,
            "--bars" => {
                let bars = bars(&value()?)?;
                out.song.count = bars.len();
                out.song.bars[..bars.len()].copy_from_slice(&bars);
            }
            other => return Err(format!("unknown option {other}; try --help")),
        }
    }
    out.song.key = Key::on(pitch, scale);
    Ok(out)
}

fn number(text: &str, low: u32, high: u32) -> Result<u32, String> {
    match text.parse() {
        Ok(n) if (low..=high).contains(&n) => Ok(n),
        _ => Err(format!("{text} is not a number from {low} to {high}")),
    }
}

fn pitch_named(text: &str) -> Result<i32, String> {
    let mut letters = text.chars();
    let letter = letters.next().map(|c| c.to_ascii_uppercase());
    let place = "C D EF G A B".find(letter.unwrap_or('?'));
    let sign = match letters.as_str() {
        "" => Some(0),
        "#" | "♯" => Some(1),
        "b" | "♭" => Some(-1),
        _ => None,
    };
    match (place, sign) {
        (Some(place), Some(sign)) if letter != Some(' ') => Ok(place as i32 + sign),
        _ => Err(format!("{text} is not a key; use C, C#, Db ... B")),
    }
}

fn scale_named(text: &str) -> Result<Scale, String> {
    let wanted = text.to_lowercase();
    Scale::ALL
        .into_iter()
        .find(|s| s.name().to_lowercase().split(' ').next() == Some(&wanted))
        .ok_or_else(|| format!("unknown scale {text}; see --help"))
}

fn bars(text: &str) -> Result<Vec<Bar>, String> {
    let bar = |text: &str| {
        let (chord, meter) = text.split_once(':').unwrap_or((text, "4/4"));
        let same = |m: &Meter| format!("{}/{}", m.beats, m.unit) == meter;
        Ok(Bar {
            degree: number(chord, 1, DEGREES as u32)? as usize - 1,
            meter: METERS
                .iter()
                .position(same)
                .ok_or_else(|| format!("unknown meter {meter}; see --help"))?,
        })
    };
    let bars = text
        .split(',')
        .map(bar)
        .collect::<Result<Vec<_>, String>>()?;
    match bars.len() {
        1..=MAX_BARS => Ok(bars),
        n => Err(format!("{n} bars; there can be {MAX_BARS}")),
    }
}

/// The key's chords, and for each the two that it leads to most strongly.
fn print_key(song: &Song) {
    let key = &song.key;
    let scale: Vec<String> = (0..DEGREES).map(|d| key.note(d).name()).collect();
    println!("{}: {}\n", key.name(), scale.join(" "));
    for degree in 0..DEGREES {
        let chord = key.chord(degree, song.sevenths);
        let notes: Vec<String> = chord.notes.iter().map(|n| n.name()).collect();
        println!(
            "{} {:<6} {:<8} {:<8} {}",
            degree + 1,
            chord.roman(),
            chord.symbol(),
            format!("{:?}", chord.function()),
            notes.join(" ")
        );
        let mut next: Vec<_> = (0..DEGREES)
            .map(|d| key.chord(d, song.sevenths))
            .map(|c| (chord.to(&c), c))
            .collect();
        next.sort_by_key(|(to, _)| std::cmp::Reverse(to.pull()));
        for (to, chord) in &next[..2] {
            println!("    to {:<7} {}", chord.symbol(), to.why());
        }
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
            print_key(&args.song);
            if args.play {
                play(&args.song)?;
            }
            Ok(0)
        });
    std::process::exit(done.unwrap_or_else(|error| {
        eprintln!("{error}");
        1
    }));
}

/// Write the song to a WAV file with no audio device: the same engine, run by `aethergate`'s offline renderer.
fn render(args: &Args, path: &str) -> Result<(), String> {
    const RATE: u32 = 48_000;
    const BLOCK: usize = 256;
    let (mut renderer, mut control) = engine::offline(false, RATE, BLOCK as u32)?;
    control.apply(&args.song)?;
    let origin = control.play()?;
    let once = args.song.tempo_map(RATE)?.frame_at(args.song.ticks());
    let end = origin + args.rounds * once;
    let (mut left, mut right) = (Vec::new(), Vec::new());
    let mut block = [0.0f32; 2 * BLOCK];
    let mut stopping = false;
    // Half a second more, so that the last chord falls away.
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

/// Play the song in a loop through the default output device until a line is typed.
fn play(song: &Song) -> Result<(), String> {
    let (process, ready) = engine::deferred(false);
    let stream = CpalHost::new()
        .open(&OpenRequest::new(Direction::Output), process)
        .map_err(|e| format!("could not open the default output device: {e:?}"))?;
    let mut control = ready
        .recv_timeout(Duration::from_secs(5))
        .map_err(|_| "the device opened but the engine was never prepared".to_string())??;
    control.apply(song)?;
    control.play()?;
    println!("\nplaying; press Enter to stop");
    let (typed, line) = mpsc::channel();
    std::thread::spawn(move || {
        let _ = std::io::stdin().lock().read_line(&mut String::new());
        let _ = typed.send(());
    });
    while line.recv_timeout(Duration::from_millis(4)).is_err() && !stream.is_stopped() {
        // The device can be granted again at another rate. Then there is a new engine, and it needs the song.
        if let Ok(fresh) = ready.try_recv() {
            control = fresh?;
            control.apply(song)?;
            control.play()?;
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
    fn a_key_and_bars_are_read() {
        let song = args("--key Eb --scale harmonic --bars 1,6:7/8,5 --tempo 133")
            .unwrap()
            .song;
        assert_eq!(song.key, Key::on(3, Scale::HarmonicMinor));
        assert_eq!((song.count, song.tempo), (3, 133));
        assert_eq!((song.bars[1].degree, song.bars[1].meter), (5, 4));
        assert_eq!(args("--key f#").unwrap().song.key.tonic.pitch(), 6);
    }

    #[test]
    fn what_makes_no_sense_is_refused() {
        for line in [
            "--key H",
            "--key C##",
            "--scale blues",
            "--bars 8",
            "--bars 1:9/8",
            "--bars 1,1,1,1,1,1,1,1,1",
            "--tempo 20",
            "--tempo",
            "--loud",
        ] {
            assert!(args(line).is_err(), "{line}");
        }
    }
}
