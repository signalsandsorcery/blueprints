//! The tempo track's command line: the self-test, or the song as a WAV file. The app itself is the web page (`web/`).

#![forbid(unsafe_code)]

use std::io::Write;

use scriptorium_codec::{SampleFormat, encode_wav};
use tempo_track::engine;
use tempo_track::loops::Loop;
use tempo_track::selftest;
use tempo_track::song::{BEAT, LENGTH, Song, Tempo};

// With this allocator the self-test can count allocations, and one inside the audio callback ends the program.
#[global_allocator]
static GUARD: runecraft_rt::alloc_guard::GuardedAlloc = runecraft_rt::alloc_guard::GuardedAlloc;

const HELP: &str = "\
tempo-track: blueprint 37, a tempo track

USAGE
  tempo-track --self-test                       run the checks; exit 0 if all pass
  tempo-track render <out.wav> [options]        play the song once round into a WAV file, with no sound device

OPTIONS
  --line \"0:92 8:92> 16:126 24:126> 30:92\"      the tempo line: beat:tempo for each point, from beat 0 to 32 and
                                                from 70 to 140; > after a tempo is a ramp to the next point
  --loop <file.wav>                             a drum loop of your own, WAV or AIFF, of 1, 2, 4, 8, 16 or 32 beats
  --rounds <n>                                  how often the eight bars go round (1 to 16)
  --replace                                     write over a file that is there already

The app itself is a web page: cargo run --release -p tempo-track-web
";

/// A tempo line from words: `beat:tempo` for each point, and `>` after a tempo for a ramp to the next point.
fn line(text: &str) -> Result<Song, String> {
    let mut tempos = Vec::new();
    for word in text.split_whitespace() {
        let (word, ramp) = match word.strip_suffix('>') {
            Some(word) => (word, true),
            None => (word, false),
        };
        let point = word.split_once(':').and_then(|(beat, bpm)| {
            let beat = beat
                .parse::<f64>()
                .ok()
                .filter(|beat| (0.0..32.0).contains(beat))?;
            Some(Tempo::new(
                (beat * BEAT as f64).round() as i64,
                bpm.parse().ok()?,
                ramp,
            ))
        });
        tempos.push(point.ok_or(format!("{word}: a point is beat:tempo, as in 8:92"))?);
    }
    Song::new(&tempos)
}

fn render(mut args: impl Iterator<Item = String>) -> Result<(), String> {
    let out = args.next().ok_or("render into which file?")?;
    let (mut song, mut drums, mut rounds) = (Song::demo(), None, 1u64);
    let mut replace = false;
    while let Some(arg) = args.next() {
        let mut value = || args.next().ok_or(format!("{arg} needs a value"));
        match arg.as_str() {
            "--replace" => replace = true,
            "--line" => song = line(&value()?)?,
            "--loop" => {
                let path = value()?;
                let bytes =
                    std::fs::read(&path).map_err(|e| format!("could not read {path}: {e}"))?;
                drums = Some(Loop::read(&bytes).map_err(|why| format!("{path}: {why}"))?);
            }
            "--rounds" => {
                rounds = value()?
                    .parse()
                    .ok()
                    .filter(|n| (1..=16).contains(n))
                    .ok_or("--rounds takes 1 to 16")?;
            }
            other => return Err(format!("unknown argument {other}")),
        }
    }
    // The engine runs at the loop's sample rate: the stretch plays one frame of it for one frame of the output.
    let rate = drums.as_ref().map_or(48_000, Loop::rate);
    const BLOCK: usize = 256;
    let (mut renderer, mut control) = engine::offline(rate, BLOCK as u32)?;
    control.apply(&song)?;
    if let Some(drums) = drums {
        control.set_loop(drums)?;
    }
    let begun = control.play(0)?;
    let end = begun + rounds * song.tempo_map(rate)?.frame_at(LENGTH);
    let mut sound = vec![0.0f32; 2 * end.next_multiple_of(BLOCK as u64) as usize];
    for block in sound.chunks_mut(2 * BLOCK) {
        control.pump()?;
        renderer.render(block);
    }
    let from = 2 * begun as usize;
    let sides: Vec<Vec<f32>> = (0..2)
        .map(|side| {
            sound[from..2 * end as usize]
                .iter()
                .skip(side)
                .step_by(2)
                .copied()
                .collect()
        })
        .collect();
    let bytes = encode_wav(&sides, rate, SampleFormat::I24).map_err(|e| e.to_string())?;
    blueprint_testkit::save(&out, replace, |file| file.write_all(&bytes))?;
    let stats = control.stats();
    println!(
        "{out}: {:.1} s at {rate} Hz, the loop at {:.1} beats a minute of its own, {} events late",
        (end - begun) as f64 / f64::from(rate),
        control.drums().bpm(),
        stats.trouble
    );
    Ok(())
}

fn run() -> Result<i32, String> {
    let mut args = blueprint_testkit::args()?;
    match args.next().as_deref() {
        Some("--self-test") => {
            let report = selftest::run();
            print!("{}", report.render());
            Ok(report.exit_code())
        }
        Some("render") => render(args).map(|()| 0),
        None | Some("-h" | "--help") => {
            print!("{HELP}");
            Ok(0)
        }
        Some(other) => Err(format!("unknown argument {other}; see --help")),
    }
}

fn main() {
    std::process::exit(run().unwrap_or_else(|error| {
        eprintln!("{error}");
        1
    }));
}
