//! The sound check in a terminal.

#![forbid(unsafe_code)]

use std::sync::atomic::Ordering;
use std::time::{Duration, Instant};

use aethergate::{Direction, Host, OpenRequest, RoleReport, Stream};
use aethergate_cpal::CpalHost;
use sound_check::result::Measured;
use sound_check::selftest;
use sound_check::tone::{LEVEL_DB, SECONDS, Tone};

/// Every allocation goes through `runecraft-rt`'s guarded allocator. If the audio callback ever allocates or frees, the
/// program stops at once and says so.
#[global_allocator]
static GUARD: runecraft_rt::alloc_guard::GuardedAlloc = runecraft_rt::alloc_guard::GuardedAlloc;

const HELP: &str = "\
sound-check: blueprint 17, how steady is this computer's audio?

USAGE
  sound-check               play a quiet tone for 30 seconds and say what was measured
  sound-check --silent      the same without the tone
  sound-check --seconds 5   shorter, or longer: 1 to 3600
  sound-check --self-test   run the headless checks; exit 0 if all pass
";

fn main() {
    let done = blueprint_testkit::args().and_then(run);
    std::process::exit(done.unwrap_or_else(|error| {
        eprintln!("{error}");
        1
    }));
}

fn run(mut args: impl Iterator<Item = String>) -> Result<i32, String> {
    let (mut silent, mut seconds) = (false, SECONDS);
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--help" | "-h" => {
                print!("{HELP}");
                return Ok(0);
            }
            "--self-test" => {
                let report = selftest::run();
                print!("{}", report.render());
                return Ok(report.exit_code());
            }
            "--silent" => silent = true,
            "--seconds" => {
                let number = args.next().and_then(|n| n.parse().ok());
                seconds = number
                    .filter(|n| (1..=3_600).contains(n))
                    .ok_or("--seconds needs a whole number from 1 to 3600")?;
            }
            other => return Err(format!("unknown option {other}; try --help")),
        }
    }
    if silent {
        println!("{seconds} seconds of silence. Nothing is sent anywhere.");
    } else {
        println!(
            "A quiet tone for {seconds} seconds, {:.0} dB below full level. Nothing is sent anywhere.",
            -LEVEL_DB
        );
    }
    print!("\n{}", check(silent, seconds)?.text());
    Ok(0)
}

fn check(silent: bool, seconds: u32) -> Result<Measured, String> {
    let (tone, switch) = Tone::new();
    let stream = CpalHost::new()
        .open(&OpenRequest::new(Direction::Output), Box::new(tone))
        .map_err(|e| format!("could not open the default output device: {e:?}"))?;
    // The device's first calls fill its buffer all at once. The count begins after them.
    std::thread::sleep(Duration::from_millis(500));
    let before = stream.counters().read();
    let (began, frames_before) = tick(&stream);
    switch.set(!silent);
    let end = began + Duration::from_secs(seconds.into());
    while Instant::now() < end && !stream.is_stopped() {
        std::thread::sleep(Duration::from_millis(20).min(end - Instant::now().min(end)));
    }
    let complete = !stream.is_stopped();
    let (ended, frames_after) = if complete {
        tick(&stream)
    } else {
        (Instant::now(), stream.counters().read().frames)
    };
    let after = stream.counters().read();
    switch.set(false);
    std::thread::sleep(Duration::from_millis(400));

    let granted = stream.granted().clone();
    let latency = granted.latency;
    let parts = [
        latency.output_queue_frames.or(latency.buffer_frames),
        latency.output_safety_frames,
        latency.output_device_frames,
    ];
    let known: u32 = parts.iter().flatten().sum();
    let ms = |frames: f64| 1_000.0 * frames / f64::from(granted.rate);
    let elapsed = ended.duration_since(began).as_secs_f64();
    let played = ms((frames_after - frames_before) as f64);
    let measured = Measured {
        system: format!("{} ({})", std::env::consts::OS, std::env::consts::ARCH),
        seconds: elapsed,
        complete,
        rate: Some(granted.rate),
        block: Some(granted.max_frames_per_call),
        period: Some(granted.period_frames),
        delay_ms: (known > 0).then(|| ms(f64::from(known))),
        delay_without: parts[2].is_none().then(|| "the device's own".into()),
        calls: Some(after.callbacks - before.callbacks),
        late: Some(after.late - before.late),
        gaps: Some(after.starved - before.starved),
        behind_ms: complete.then_some(elapsed * 1_000.0 - played),
        thread: Some(match &granted.role {
            RoleReport::Realtime { by } => format!("realtime, by {by}"),
            RoleReport::Host { by } => format!("in the hands of {by}"),
            RoleReport::Degraded { reason } => format!("not realtime: {reason}"),
            other => format!("{other:?}"),
        }),
        hidden: None,
    };
    if let Some(why) = stream.ended_by() {
        eprintln!("The stream ended: {why:?}");
    }
    stream.close();
    Ok(measured)
}

/// The moment of the next call, and the frames given up to then. Two of these are a whole number of calls apart, so the
/// sound's clock can be held against the system's.
fn tick(stream: &Stream) -> (Instant, u64) {
    let frames = &stream.counters().frames;
    let before = frames.load(Ordering::Relaxed);
    let give_up = Instant::now() + Duration::from_secs(1);
    while frames.load(Ordering::Relaxed) == before && Instant::now() < give_up {
        std::thread::sleep(Duration::from_micros(200));
    }
    (Instant::now(), frames.load(Ordering::Relaxed))
}
