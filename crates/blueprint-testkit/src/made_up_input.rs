//! A made-up input: two channels that sing a tone, on a thread that keeps time as a device does.
//!
//! A blueprint that records takes this one, unless it was started with `--microphone`: nobody should be recorded because a
//! program was started.

use std::f64::consts::TAU;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use aethergate::{
    DeviceId, Direction, Granted, IoTime, OpenError, Process, SampleFormat, Stream, runner::Runner,
};

/// What a blueprint says when it records this input.
pub const NO_MICROPHONE: &str = "The input is made up: no microphone is opened unless you ask for it. To record yours, add --microphone.";

/// The level of a frame on the left (0) or the right (1): a note that comes back every second, and the same an octave up.
pub fn sample(channel: usize, frame: u64, rate: u32) -> f32 {
    let second = f64::from(rate);
    let note = 220.0 * (1 + channel) as f64;
    let fall = (-4.0 * (frame % u64::from(rate.max(1))) as f64 / second).exp();
    (0.25 * fall * (TAU * note * frame as f64 / second).sin()) as f32
}

/// What it grants: calls of ten milliseconds.
pub fn granted(rate: u32) -> Granted {
    let name = DeviceId("made-up input".into());
    let period = (rate / 100).max(1);
    Granted::new(name, Direction::Input, rate, period, 2, SampleFormat::F32)
}

/// Opens it, as a host opens a device.
pub fn open(process: Box<dyn Process>, rate: u32) -> Result<Stream, OpenError> {
    let granted = granted(rate);
    let period = granted.period_frames;
    let mut runner = Runner::new(process, &granted, None);
    let (counters, stopped, poisoned) = (runner.counters(), runner.stopped(), runner.poisoned());
    let quit = Arc::new(AtomicBool::new(false));
    let over = quit.clone();
    let play = move || {
        runner.prime(&mut []);
        let began = Instant::now();
        let mut input = vec![0.0; 2 * period as usize];
        let mut at = 0;
        while !over.load(Ordering::Acquire) {
            for (n, frame) in input.as_chunks_mut::<2>().0.iter_mut().enumerate() {
                *frame = [0, 1].map(|channel| sample(channel, at + n as u64, rate));
            }
            let end = at + u64::from(period);
            let due = began + Duration::from_nanos(end * 1_000_000_000 / u64::from(rate.max(1)));
            std::thread::sleep(due.saturating_duration_since(Instant::now()));
            let time = IoTime::new(at, began.elapsed().as_nanos() as u64, 0);
            runner.run(period as usize, &mut [], &input, time);
            at = end;
        }
    };
    let thread = std::thread::Builder::new()
        .name("made-up input".into())
        .spawn(play)
        .map_err(|e| OpenError::Backend {
            code: 0,
            text: e.to_string(),
        })?;
    Ok(Stream::new(
        granted,
        counters,
        stopped,
        poisoned,
        move || {
            quit.store(true, Ordering::Release);
            let _ = thread.join();
        },
    ))
}
