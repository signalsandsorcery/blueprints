//! What one call of the engine costs. Prints one line per case.
//!
//! Run it on a machine that does nothing else: `cargo run --release --example cost`. It opens no device: the
//! engine is called the way a device calls it. The figures in the README name the commit and the machine they
//! were taken on.
use std::sync::Arc;
use std::time::Instant;

use aethergate::runner::Runner;
use aethergate::{DeviceId, Direction, Granted, IoTime, SampleFormat};
use demo_tape::beat::{Beat, TEMPO, melody};
use demo_tape::player::{Clock, Duplex, Mix, parts};
use demo_tape::tape::{Lineup, Tape};

fn granted(direction: Direction, rate: u32, period: u32, channels: u16) -> Granted {
    Granted::new(
        DeviceId("cost".into()),
        direction,
        rate,
        period,
        channels,
        SampleFormat::F32,
    )
}

fn line(name: &str, mut ns: Vec<u64>, frames: usize, rate: u32) {
    ns.sort_unstable();
    let at = |part: f64| ns[((ns.len() - 1) as f64 * part) as usize];
    let real = frames as f64 / f64::from(rate) * 1e9;
    println!(
        "{name}: calls {} median_ns {} p99_ns {} max_ns {} median_percent {:.3} p99_percent {:.3}",
        ns.len(),
        at(0.5),
        at(0.99),
        at(1.0),
        100.0 * at(0.5) as f64 / real,
        100.0 * at(0.99) as f64 / real
    );
}

fn main() -> Result<(), String> {
    let rate = 48_000;
    let beat = Arc::new(Beat::new(rate, TEMPO)?);
    let tune = melody(rate, TEMPO)?;
    let frames = beat.round.frames();

    // As a browser calls it: 128 frames, input and output in one call, the control side after each.
    const Q: usize = 128;
    let (player, capture, ends) = parts(beat.clone(), None)?;
    let mut runner = Runner::new(
        Box::new(Duplex { player, capture }),
        &granted(Direction::Output, rate, Q as u32, 2),
        None,
    );
    let mut tape = Tape::new(beat.clone(), ends, Lineup::OneClock);
    tape.put(0, &tune)?;
    tape.put(1, &tune)?;
    tape.mix(Mix {
        chosen: Some(0),
        ..Mix::START
    })?;
    tape.play()?;
    let (mut out, mut input) = ([0.0f32; 2 * Q], [0.0f32; 2 * Q]);
    let mut now = 0u64;
    let mut call = |runner: &mut Runner, tape: &mut Tape, now: &mut u64, with_pump: bool| {
        for (i, pair) in input.as_chunks_mut::<2>().0.iter_mut().enumerate() {
            pair.fill(tune[(*now as usize + i) % frames]);
        }
        let begun = Instant::now();
        runner.run(Q, &mut out, &input, IoTime::new(*now, 0, 0));
        if with_pump {
            tape.pump();
        }
        let ns = begun.elapsed().as_nanos() as u64;
        *now += Q as u64;
        std::hint::black_box(&out);
        ns
    };
    // Warm.
    for _ in 0..2_000 {
        call(&mut runner, &mut tape, &mut now, true);
    }
    let plays: Vec<u64> = (0..2 * frames / Q)
        .map(|_| call(&mut runner, &mut tape, &mut now, true))
        .collect();
    line("browser, plays the beat and a take", plays, Q, rate);
    // Another take every 20 ms: two takes are in the mix all the time.
    let mut chosen = 0;
    let changes: Vec<u64> = (0..2 * frames / Q)
        .map(|n| {
            if n % 8 == 0 {
                chosen = 1 - chosen;
                let _ = tape.mix(Mix {
                    chosen: Some(chosen),
                    ..Mix::START
                });
            }
            call(&mut runner, &mut tape, &mut now, true)
        })
        .collect();
    line("browser, another take every 20 ms", changes, Q, rate);
    tape.record(2, 0, Some(now))?;
    let mut records = Vec::new();
    while tape.recording().is_some() {
        records.push(call(&mut runner, &mut tape, &mut now, true));
    }
    line(
        "browser, records over the beat and a take",
        records,
        Q,
        rate,
    );

    // As a sound card calls it: two streams of 480 frames, each call stamped with the clock.
    const P: usize = 480;
    let (mut player, mut capture, ends) = parts(beat.clone(), Some(Clock::Since(Instant::now())))?;
    let mut tape = Tape::new(beat.clone(), ends, Lineup::OneClock);
    tape.put(0, &tune)?;
    tape.mix(Mix {
        chosen: Some(0),
        ..Mix::START
    })?;
    tape.play()?;
    let mut speaker = Runner::new(
        Box::new(std::mem::replace(&mut player, parts(beat.clone(), None)?.0)),
        &granted(Direction::Output, rate, P as u32, 2),
        None,
    );
    let (mut out, input) = ([0.0f32; 2 * P], [0.25f32; P]);
    let (mut outs, mut ins) = (Vec::new(), Vec::new());
    for n in 0..(4 * frames / P) as u64 {
        let time = IoTime::new(n * P as u64, 0, 0);
        let begun = Instant::now();
        speaker.run(P, &mut out, &[], time);
        outs.push(begun.elapsed().as_nanos() as u64);
        let begun = Instant::now();
        capture.hear(&time, 1, &input);
        ins.push(begun.elapsed().as_nanos() as u64);
        tape.pump();
        std::hint::black_box(&out);
    }
    line(
        "sound card, the output's call",
        outs[1_000..].to_vec(),
        P,
        rate,
    );
    line(
        "sound card, the input's call",
        ins[1_000..].to_vec(),
        P,
        rate,
    );
    Ok(())
}
