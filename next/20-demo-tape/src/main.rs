//! The command line of blueprint 20: put takes on the tape, choose one, mix it, save the four bars, play them, record
//! a take with the default devices, or run the self-test. A page suits this better, and `web/` has the engine for one.

#![forbid(unsafe_code)]

use std::io::{BufRead, Write};
use std::sync::Arc;
use std::sync::mpsc;
use std::time::{Duration, Instant};

use aethergate::align::StreamFacts;
use aethergate::{Direction, Granted, Host, OpenRequest, Stream, Want};
use aethergate_cpal::CpalHost;
use cantrips::gain::gain_to_db;
use demo_tape::beat::{Beat, TEMPO, melody};
use demo_tape::player::{Clock, Counters, Mix, SLOTS, parts};
use demo_tape::selftest;
use demo_tape::tape::{Lineup, State, Tape, place};
use scriptorium_codec::{SampleFormat, decode, encode_wav};

/// The test kit's own file, built here with this app's Aethergate, which is ahead of the test kit's.
#[path = "../../../crates/blueprint-testkit/src/made_up_input.rs"]
mod made_up_input;

/// Every allocation goes through `runecraft-rt`'s guarded allocator. If an audio callback ever allocates or frees,
/// the program stops at once and says so.
#[global_allocator]
static GUARD: runecraft_rt::alloc_guard::GuardedAlloc = runecraft_rt::alloc_guard::GuardedAlloc;

const HELP: &str = "\
demo-tape: blueprint 20, takes over a beat

USAGE
  demo-tape                      say what is on the tape
  demo-tape --save tape.wav      write the four bars once: the beat and the chosen take, with no audio device
  demo-tape --play               play them round and round until Enter
  demo-tape --record take.wav    count one bar in, record four bars of a made-up input over the beat, and
                                 write the take, lined up with what was heard
  demo-tape --record take.wav --microphone
                                 the same with your default input; nothing else opens a microphone
  demo-tape --self-test          run the headless checks; exit 0 if all pass

The tape has four bars of a beat and room for three takes, A, B and C. A take is one channel and as long as the
four bars; its first frame is the downbeat.

OPTIONS
  --take <file.wav>   put a take on the tape: the file's first channel. Up to three, in the order A, B, C
  --melody            put the test melody on the tape as a take: something to try with no microphone
  --choose <take>     the take that is heard: A, B, C or none (default: the last one)
  --level <dB>        the take's level, -48 to 6 (default 0). At -48 it is silent
  --pan <p>           the take's place, -1 (left) to 1 (right) (default 0)
  --beat <dB>         the beat's level, -48 to 6 (default 0). At -48 it is silent
  --tempo <bpm>       beats a minute, 60 to 160 (default 96). Takes fit one tempo only
  --rate <Hz>         the sample rate (default 48000). Takes and devices must have the same
  --bits <n>          --save writes 16 or 24 bits (default 24)
  --replace           write over a file that is there already
  --offset <ms>       --record: how much later the input hears the loudspeaker than the devices say (default 0)
  --shift <ms>        the takes put on the tape lie this much later, or earlier if negative (default 0).
                      The files stay as they are. What is pushed past an end of the four bars is dropped
";

#[derive(Debug, PartialEq)]
enum Source {
    File(String),
    Melody,
}

#[derive(Debug, PartialEq)]
struct Args {
    help: bool,
    self_test: bool,
    replace: bool,
    play: bool,
    record: Option<String>,
    microphone: bool,
    save: Option<String>,
    takes: Vec<Source>,
    /// `Some(None)` is "none".
    choose: Option<Option<usize>>,
    level: f32,
    pan: f32,
    beat: f32,
    tempo: f32,
    rate: u32,
    bits: u32,
    offset_ms: f32,
    shift_ms: f32,
}

fn number<T: std::str::FromStr>(word: &str) -> Result<T, String> {
    word.parse().map_err(|_| format!("{word} is not a number"))
}

fn name(slot: usize) -> char {
    (b'A' + slot as u8) as char
}

fn parse_args(mut args: impl Iterator<Item = String>) -> Result<Args, String> {
    let mut out = Args {
        help: false,
        self_test: false,
        replace: false,
        play: false,
        record: None,
        microphone: false,
        save: None,
        takes: Vec::new(),
        choose: None,
        level: 0.0,
        pan: 0.0,
        beat: 0.0,
        tempo: TEMPO,
        rate: 48_000,
        bits: 24,
        offset_ms: 0.0,
        shift_ms: 0.0,
    };
    while let Some(arg) = args.next() {
        let mut value = || args.next().ok_or_else(|| format!("{arg} needs a value"));
        match arg.as_str() {
            "--help" | "-h" => out.help = true,
            "--self-test" => out.self_test = true,
            "--replace" => out.replace = true,
            "--play" => out.play = true,
            "--record" => out.record = Some(value()?),
            "--microphone" => out.microphone = true,
            "--save" => out.save = Some(value()?),
            "--take" => out.takes.push(Source::File(value()?)),
            "--melody" => out.takes.push(Source::Melody),
            "--choose" => {
                out.choose = Some(match value()?.as_str() {
                    "none" => None,
                    "A" | "a" => Some(0),
                    "B" | "b" => Some(1),
                    "C" | "c" => Some(2),
                    other => return Err(format!("no take {other}; there are A, B, C and none")),
                });
            }
            "--level" => out.level = number(&value()?)?,
            "--pan" => out.pan = number(&value()?)?,
            "--beat" => out.beat = number(&value()?)?,
            "--tempo" => out.tempo = number(&value()?)?,
            "--rate" => out.rate = number(&value()?)?,
            "--bits" => out.bits = number(&value()?)?,
            "--offset" => out.offset_ms = number(&value()?)?,
            "--shift" => out.shift_ms = number(&value()?)?,
            other => return Err(format!("unknown option {other}; try --help")),
        }
    }
    if out.microphone && out.record.is_none() {
        return Err("--microphone goes with --record".into());
    }
    if out.takes.len() > SLOTS {
        return Err(format!("the tape has room for {SLOTS} takes"));
    }
    if out.record.is_some() && out.takes.len() == SLOTS {
        return Err(format!(
            "the tape has room for {SLOTS} takes, and --record makes one"
        ));
    }
    if out.bits != 16 && out.bits != 24 {
        return Err("--save writes 16 or 24 bits".into());
    }
    if !out.offset_ms.is_finite() || out.offset_ms.abs() > 1000.0 {
        return Err("--offset is in milliseconds, up to 1000 either way".into());
    }
    if !out.shift_ms.is_finite() || out.shift_ms.abs() > 1000.0 {
        return Err("--shift is in milliseconds, up to 1000 either way".into());
    }
    Ok(out)
}

fn db(gain: f32) -> String {
    format!("{:.1} dB", gain_to_db(gain))
}

fn peak(samples: &[f32]) -> f32 {
    samples.iter().fold(0.0, |most, x| most.max(x.abs()))
}

/// The first channel of a WAV file, which must be at the tape's sample rate.
fn read(path: &str, rate: u32) -> Result<Vec<f32>, String> {
    let bytes = std::fs::read(path).map_err(|e| format!("could not read {path}: {e}"))?;
    let file = decode(&bytes, 1)
        .map_err(|e| format!("{path} is not a WAV file that can be read: {e:?}"))?;
    let its = file.header.format.sample_rate;
    if its != f64::from(rate) {
        return Err(format!(
            "{path} is at {its} Hz and the tape at {rate} Hz: start with --rate {its}, or make the file anew"
        ));
    }
    Ok(file.channel(0).to_vec())
}

fn write(
    path: &str,
    replace: bool,
    sides: &[&[f32]],
    rate: u32,
    format: SampleFormat,
) -> Result<(), String> {
    let bytes =
        encode_wav(sides, rate, format).map_err(|e| format!("could not encode the WAV: {e:?}"))?;
    blueprint_testkit::save(path, replace, |file| file.write_all(&bytes))
}

/// Put the takes of the command line on the tape and set the mix. Returns how many takes there are.
fn load(tape: &mut Tape, args: &Args) -> Result<usize, String> {
    let (rate, frames) = (tape.beat().rate, tape.frames());
    for (slot, source) in args.takes.iter().enumerate() {
        let (samples, from) = match source {
            Source::File(path) => (read(path, rate)?, path.as_str()),
            Source::Melody => (melody(rate, args.tempo)?, "the test melody"),
        };
        // A file that is longer than the four bars loses its end, and says so.
        if samples.len() > frames {
            println!("{from} is longer than the four bars: its first {frames} frames are the take");
        }
        // The copy that goes on the tape is moved. The file is not written to.
        let (mut room, later) = (samples, shift_frames(frames, args.shift_ms, rate));
        // `place` takes no more of it than the four bars.
        let had = room.len();
        room.resize(frames, 0.0);
        let length = place(&mut room, had, later, rate);
        let kept = &room[..length];
        tape.put(slot, kept)?;
        println!(
            "take {}: {from}, {:.2} s, the loudest sample is {}{}",
            name(slot),
            kept.len() as f64 / f64::from(rate),
            db(peak(kept)),
            match later {
                0 => String::new(),
                later if later > 0 => format!("; it lies {later} frames later"),
                earlier => format!("; it lies {} frames earlier", -earlier),
            }
        );
    }
    let last = args.takes.len().checked_sub(1);
    tape.mix(Mix {
        chosen: args.choose.unwrap_or(last),
        take_db: args.level,
        pan: args.pan,
        beat_db: args.beat,
    })?;
    Ok(args.takes.len())
}

/// How many frames later a take lies for `--shift`: milliseconds to the nearest frame, and never more than the four
/// bars are long.
fn shift_frames(frames: usize, shift_ms: f32, rate: u32) -> i64 {
    let later = (f64::from(shift_ms) / 1000.0 * f64::from(rate)).round() as i64;
    later.clamp(-(frames as i64), frames as i64)
}

fn describe(tape: &Tape, tempo: f32) {
    let (beat, mix) = (tape.beat(), tape.mixed());
    println!(
        "the tape: four bars at {tempo} beats a minute and {} Hz, {} frames ({:.2} s), after one bar of count-in",
        beat.rate,
        tape.frames(),
        tape.frames() as f64 / f64::from(beat.rate)
    );
    match mix.chosen {
        Some(slot) => println!(
            "heard: take {} at {} dB, pan {}; the beat at {} dB",
            name(slot),
            mix.take_db,
            mix.pan,
            mix.beat_db
        ),
        None => println!("heard: no take; the beat at {} dB", mix.beat_db),
    }
}

/// Write the four bars once, as they are heard.
fn save(tape: &Tape, path: &str, args: &Args) -> Result<(), String> {
    let sound = tape.mixdown()?;
    let format = if args.bits == 16 {
        SampleFormat::I16
    } else {
        SampleFormat::I24
    };
    write(
        path,
        args.replace,
        &[&sound.left, &sound.right],
        tape.beat().rate,
        format,
    )?;
    let loudest = peak(&sound.left).max(peak(&sound.right));
    println!(
        "{path}: the four bars, {} bits, the loudest sample is {}",
        args.bits,
        db(loudest)
    );
    if loudest > 1.0 {
        println!("that is more than a file can hold, and it is cut off there: lower a level");
    }
    Ok(())
}

fn ask(direction: Direction, rate: u32) -> OpenRequest {
    let mut request = OpenRequest::new(direction);
    request.rate = Want::Prefer(rate);
    request
}

/// A device that runs at another sample rate than the tape cannot play or record it.
fn same_rate(what: &str, granted: u32, rate: u32) -> Result<(), String> {
    if granted == rate {
        return Ok(());
    }
    Err(format!(
        "the {what} device runs at {granted} Hz and the tape at {rate} Hz: start with --rate {granted}"
    ))
}

/// A line that is typed. Where nobody can type (the program was started by another one, with no keyboard), the end of
/// the input counts as a line only if `or_its_end` says so.
fn typed(or_its_end: bool) -> mpsc::Receiver<()> {
    let (typed, line) = mpsc::channel();
    std::thread::spawn(move || {
        let read = std::io::stdin().lock().read_line(&mut String::new());
        if or_its_end || read.is_ok_and(|bytes| bytes > 0) {
            let _ = typed.send(());
        }
        // Without a line the sender stays, so that the other side is not told of an end.
        std::thread::park();
    });
    line
}

/// Play the four bars round and round through the default output device until a line is typed.
fn play(args: &Args, beat: Arc<Beat>) -> Result<i32, String> {
    let (player, _, ends) = parts(beat.clone(), None)?;
    let stream = CpalHost::new()
        .open(&ask(Direction::Output, beat.rate), Box::new(player))
        .map_err(|e| format!("could not open the default output device: {e:?}"))?;
    same_rate("output", stream.granted().rate, beat.rate)?;
    let mut tape = Tape::new(beat, ends, Lineup::OneClock);
    load(&mut tape, args)?;
    describe(&tape, args.tempo);
    tape.play()?;
    println!("playing; press Enter to stop");
    let line = typed(true);
    while line.recv_timeout(Duration::from_millis(5)).is_err() && !stream.is_stopped() {
        tape.pump();
    }
    tape.stop()?;
    // The fade.
    std::thread::sleep(Duration::from_millis(50));
    stream.close();
    Ok(0)
}

/// What a person should know about a stream's grant at the end of a take, against the grant it was opened with.
///
/// A device says how long sound waits in it only after it has run for a while, so the grant is read when the take
/// is over. If it still does not say, or if the device was granted anew in between, that is said here, not guessed.
fn grant_lines(what: &str, opened: &Granted, now: &Granted) -> Vec<String> {
    let mut lines = Vec::new();
    if now.direction == Direction::Output {
        lines.push(match now.latency.output_queue_frames {
            Some(frames) => format!("{what}: the device's wait was measured: {frames} frames"),
            None => format!(
                "{what}: the device's wait was not measured yet: the take is laid by the opening figure"
            ),
        });
    }
    if now.generation != opened.generation {
        lines.push(format!(
            "{what}: the device was granted anew during the take ({} times): the take is lined up by its last grant",
            now.generation.wrapping_sub(opened.generation)
        ));
    }
    lines
}

/// Read both streams' grants as they are now, tell the tape their facts, and say what a person should know.
fn tell(tape: &mut Tape, input: &Stream, output: &Stream) {
    let (gi, go) = (input.grant(), output.grant());
    for line in grant_lines("output", output.granted(), &go)
        .into_iter()
        .chain(grant_lines("input", input.granted(), &gi))
    {
        println!("{line}");
    }
    tape.facts(StreamFacts::output(&go), StreamFacts::input(&gi, true));
}

/// Record a take over the beat and the chosen take, and write it. The output is the default device; the input is it
/// only for `--microphone`.
fn record(args: &Args, beat: Arc<Beat>, path: &str) -> Result<i32, String> {
    // Asked before the count-in: a take that finds no place is lost.
    for file in [Some(path), args.save.as_deref()].into_iter().flatten() {
        blueprint_testkit::may_write(file, args.replace)?;
    }
    let rate = beat.rate;
    let (player, capture, ends) = parts(beat.clone(), Some(Clock::Since(Instant::now())))?;
    let host = CpalHost::new();
    // The input first, so it is running when the count-in begins.
    let input = if args.microphone {
        host.open(&ask(Direction::Input, rate), Box::new(capture))
            .map_err(|e| format!("could not open the default input device: {e:?}"))?
    } else {
        println!("{}", made_up_input::NO_MICROPHONE);
        made_up_input::open(Box::new(capture), rate).map_err(|e| e.to_string())?
    };
    let output = host
        .open(&ask(Direction::Output, rate), Box::new(player))
        .map_err(|e| format!("could not open the default output device: {e:?}"))?;
    let (gi, go) = (input.granted(), output.granted());
    same_rate("input", gi.rate, rate)?;
    same_rate("output", go.rate, rate)?;
    for (what, g) in [("output", go), ("input", gi)] {
        println!(
            "{what}: {} at {} Hz, {} channels, calls of {} frames; latency reported: {:?}",
            g.device.0, g.rate, g.channels, g.period_frames, g.latency
        );
    }
    let lineup = Lineup::TwoClocks {
        output: StreamFacts::output(go),
        input: StreamFacts::input(gi, true),
    };
    let mut tape = Tape::new(beat, ends, lineup);
    let slot = load(&mut tape, args)?;
    describe(&tape, args.tempo);

    // A second of both streams first: the take is lined up by the times of their calls around the count-in.
    let begun = Instant::now();
    while begun.elapsed() < Duration::from_secs(1) {
        tape.pump();
        std::thread::sleep(Duration::from_millis(5));
    }
    let late = (f64::from(args.offset_ms) / 1000.0 * f64::from(rate)).round() as i64;
    tape.record(slot, late, None)?;
    println!("recording take {}; press Enter to stop early", name(slot));
    // Started by another program, it records to the end of the take.
    let (line, mut shown, mut told) = (typed(false), Instant::now(), false);
    while tape.recording().is_some() && !input.is_stopped() && !output.is_stopped() {
        tape.pump();
        if line.try_recv().is_ok() {
            break;
        }
        // The take's last frame has been played: now the devices are asked, and the take is lined up.
        if tape.due() && !told {
            tell(&mut tape, &input, &output);
            told = true;
        }
        if shown.elapsed() >= Duration::from_millis(250) {
            shown = Instant::now();
            let doing = match tape.played() {
                None => "counting in".to_string(),
                Some(frames) => {
                    let frames = frames.min(tape.frames() as u64);
                    format!("recording, {:.1} s", frames as f64 / f64::from(rate))
                }
            };
            println!(
                "{doing:<22} the input's loudest sample: {}",
                db(tape.peak())
            );
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    // Stopped early: what is there is lined up by the devices' facts as they are now.
    if !told {
        tell(&mut tape, &input, &output);
    }
    tape.stop()?;
    std::thread::sleep(Duration::from_millis(50));
    let counters = (
        Counters::read(&tape.counters().in_dropped_frames),
        Counters::read(&tape.counters().in_bad_samples),
    );
    input.close();
    output.close();
    if let Some(problem) = tape.problem() {
        eprintln!("no take: {problem}");
        return Ok(3);
    }
    let Some(take) = tape.take(slot) else {
        eprintln!("no take: it was stopped before the downbeat");
        return Ok(3);
    };
    // 32-bit floating point: the take as it was recorded, to the bit.
    write(path, args.replace, &[take], rate, SampleFormat::F32)?;
    println!(
        "{path}: take {}, {:.2} s, the loudest sample is {}; {} frames never arrived and are silence \
         ({} found the app's ring full); {} samples were no numbers",
        name(slot),
        take.len() as f64 / f64::from(rate),
        db(peak(take)),
        tape.lost(),
        counters.0,
        counters.1
    );
    if let Some(out) = &args.save {
        let mut mix = tape.mixed();
        mix.chosen = args.choose.unwrap_or(Some(slot));
        tape.mix(mix)?;
        save(&tape, out, args)?;
    }
    Ok(if tape.lost() == 0 { 0 } else { 4 })
}

fn run(args: &Args) -> Result<i32, String> {
    if args.help {
        print!("{HELP}");
        return Ok(0);
    }
    if args.self_test {
        let report = selftest::run();
        print!("{}", report.render());
        return Ok(report.exit_code());
    }
    let beat = Arc::new(Beat::new(args.rate, args.tempo)?);
    if let Some(path) = &args.record {
        return record(args, beat, path);
    }
    if args.play {
        return play(args, beat);
    }
    let (_, _, ends) = parts(beat.clone(), None)?;
    let mut tape = Tape::new(beat, ends, Lineup::OneClock);
    load(&mut tape, args)?;
    describe(&tape, args.tempo);
    if let Some(path) = &args.save {
        save(&tape, path, args)?;
    }
    debug_assert_eq!(tape.state(0), State::Rest);
    Ok(0)
}

fn main() {
    let done = blueprint_testkit::args()
        .and_then(parse_args)
        .and_then(|args| run(&args));
    std::process::exit(done.unwrap_or_else(|error| {
        eprintln!("{error}");
        1
    }));
}

#[cfg(test)]
mod tests {
    use super::*;

    fn args(line: &str) -> Result<Args, String> {
        parse_args(line.split_whitespace().map(str::to_string))
    }

    #[test]
    fn a_microphone_is_opened_only_when_it_is_named() {
        assert!(!args("--record a.wav").unwrap().microphone);
        assert!(args("--record a.wav --microphone").unwrap().microphone);
        assert!(args("--play --microphone").is_err());
    }

    #[test]
    fn options_set_the_tape() {
        let a = args("--take one.wav --melody --choose A --level -3 --pan 0.5 --beat -6 --tempo 120 --save out.wav").unwrap();
        assert_eq!(a.takes, [Source::File("one.wav".into()), Source::Melody]);
        assert_eq!(
            (a.choose, a.level, a.pan, a.beat, a.tempo),
            (Some(Some(0)), -3.0, 0.5, -6.0, 120.0)
        );
        assert_eq!(
            (a.save.as_deref(), a.bits, a.rate),
            (Some("out.wav"), 24, 48_000)
        );
        assert_eq!(args("--choose none").unwrap().choose, Some(None));
        assert!(args("--self-test").unwrap().self_test);
    }

    #[test]
    fn what_cannot_be_is_refused_in_words() {
        for (line, words) in [
            ("--take", "--take needs a value"),
            ("--choose D", "no take D; there are A, B, C and none"),
            ("--level loud", "loud is not a number"),
            ("--bits 8", "--save writes 16 or 24 bits"),
            (
                "--offset nan",
                "--offset is in milliseconds, up to 1000 either way",
            ),
            (
                "--shift 1000.5",
                "--shift is in milliseconds, up to 1000 either way",
            ),
            (
                "--melody --melody --melody --melody",
                "the tape has room for 3 takes",
            ),
            (
                "--melody --melody --melody --record x.wav",
                "the tape has room for 3 takes, and --record makes one",
            ),
            ("--loud", "unknown option --loud; try --help"),
        ] {
            assert_eq!(args(line).unwrap_err(), words);
        }
    }

    /// A file of the test's own, away again when the test is over.
    struct File(String);

    impl File {
        fn new(name: &str, sides: &[&[f32]], rate: u32) -> File {
            let folder = std::env::temp_dir();
            let path = folder.join(format!("demo-tape-{}-{name}.wav", std::process::id()));
            let file = File(path.to_string_lossy().into_owned());
            write(&file.0, false, sides, rate, SampleFormat::F32).unwrap();
            file
        }
    }

    impl Drop for File {
        fn drop(&mut self) {
            let _ = std::fs::remove_file(&self.0);
        }
    }

    fn tape(rate: u32) -> Tape {
        let beat = Arc::new(Beat::new(rate, TEMPO).unwrap());
        let (_, _, ends) = parts(beat.clone(), None).unwrap();
        Tape::new(beat, ends, Lineup::OneClock)
    }

    #[test]
    fn a_file_is_a_take_from_its_first_channel() {
        let (first, second) = ([0.25f32, -0.5, 0.125], [0.75f32; 3]);
        let file = File::new("two-sides", &[&first, &second], 48_000);
        assert_eq!(read(&file.0, 48_000).unwrap(), first);
        let refused = read(&file.0, 44_100).unwrap_err();
        assert!(refused.ends_with("is at 48000 Hz and the tape at 44100 Hz: start with --rate 48000, or make the file anew"));
        assert!(
            read("no such file.wav", 48_000)
                .unwrap_err()
                .starts_with("could not read no such file.wav")
        );

        let mut tape = tape(48_000);
        let line = format!("--take {} --level -6", file.0);
        assert_eq!(load(&mut tape, &args(&line).unwrap()), Ok(1));
        assert_eq!(tape.take(0), Some(&first[..]));
        // The last take is the one that is heard, unless another is chosen.
        assert_eq!((tape.mixed().chosen, tape.mixed().take_db), (Some(0), -6.0));
    }

    #[test]
    fn a_take_is_put_later_or_earlier_and_its_file_stays_as_it_is() {
        let sound: Vec<f32> = (1..=100).map(|n| n as f32 / 128.0).collect();
        let file = File::new("moved", &[&sound], 48_000);
        // A millisecond is 48 frames. Later: 48 frames of silence, then the sound, rising over its first 3 ms.
        let mut tape = tape(48_000);
        let line = format!("--take {} --shift 1", file.0);
        assert_eq!(load(&mut tape, &args(&line).unwrap()), Ok(1));
        let take = tape.take(0).unwrap();
        assert_eq!(take.len(), 148);
        assert!(take[..48].iter().all(|x| *x == 0.0));
        for (at, (moved, came)) in take[48..].iter().zip(&sound).enumerate() {
            assert_eq!(*moved, came * ((at as f32 + 0.5) / 144.0), "frame {at}");
        }
        // Earlier: its first 48 frames are gone.
        let mut tape = self::tape(48_000);
        let line = format!("--take {} --shift -1", file.0);
        assert_eq!(load(&mut tape, &args(&line).unwrap()), Ok(1));
        assert_eq!(tape.take(0), Some(&sound[48..]));
        // The file is as it was.
        assert_eq!(read(&file.0, 48_000).unwrap(), sound);
        // To the nearest frame, and never further than the four bars are long.
        assert_eq!(shift_frames(1_000, 0.03, 48_000), 1);
        assert_eq!(shift_frames(1_000, -0.03, 48_000), -1);
        assert_eq!(shift_frames(1_000, 0.01, 48_000), 0);
        assert_eq!(shift_frames(1_000, 1_000.0, 48_000), 1_000);
        assert_eq!(shift_frames(1_000, -1_000.0, 48_000), -1_000);
    }

    #[test]
    fn of_a_file_that_is_too_long_the_first_four_bars_are_the_take() {
        let mut tape = tape(8_000);
        let long: Vec<f32> = (0..tape.frames() + 5)
            .map(|i| (i % 7) as f32 / 8.0)
            .collect();
        let file = File::new("long", &[&long], 8_000);
        let line = format!("--take {} --choose none", file.0);
        assert_eq!(load(&mut tape, &args(&line).unwrap()), Ok(1));
        assert_eq!(tape.take(0), Some(&long[..tape.frames()]));
        assert_eq!(tape.mixed().chosen, None);
    }

    #[test]
    fn what_the_devices_say_at_the_end_of_a_take_is_said() {
        let grant = |direction| {
            Granted::new(
                aethergate::DeviceId("a device".into()),
                direction,
                48_000,
                480,
                2,
                aethergate::SampleFormat::F32,
            )
        };
        let opened = grant(Direction::Output);
        // Not measured: said, and nothing else.
        assert_eq!(
            grant_lines("output", &opened, &opened),
            [
                "output: the device's wait was not measured yet: the take is laid by the opening figure"
            ]
        );
        // Measured, and granted anew twice.
        let mut now = opened.clone();
        (now.latency.output_queue_frames, now.generation) = (Some(1_650), 2);
        assert_eq!(
            grant_lines("output", &opened, &now),
            [
                "output: the device's wait was measured: 1650 frames",
                "output: the device was granted anew during the take (2 times): the take is lined up by its last grant"
            ]
        );
        // An input has no wait of this kind: only a new grant is said.
        let opened = grant(Direction::Input);
        assert!(grant_lines("input", &opened, &opened).is_empty());
        let mut now = opened.clone();
        now.generation = 1;
        assert_eq!(
            grant_lines("input", &opened, &now),
            [
                "input: the device was granted anew during the take (1 times): the take is lined up by its last grant"
            ]
        );
    }

    #[test]
    fn a_device_at_another_rate_is_refused_in_words() {
        assert_eq!(same_rate("input", 48_000, 48_000), Ok(()));
        assert_eq!(
            same_rate("input", 44_100, 48_000).unwrap_err(),
            "the input device runs at 44100 Hz and the tape at 48000 Hz: start with --rate 44100"
        );
    }
}
