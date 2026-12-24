//! What one call of the engine costs, and what the control side costs. Prints one line per case.
//!
//! Run it on a machine that does nothing else: `cargo run --release --example cost`. It opens no device: the
//! engine is called the way a device calls it. The figures in the README name the commit and the machine they
//! were taken on.
use std::time::Instant;

use aethergate::align::StreamFacts;
use aethergate::runner::Runner;
use aethergate::{DeviceId, Direction, Granted, IoTime, SampleFormat};
use orrery_time::PPQ;
use play_it_in::engine::{self, Control};
use play_it_in::phrase::{Document, Grid, ROUND};

const RATE: u32 = 48_000;

fn line(name: &str, mut ns: Vec<u64>, frames: usize) {
    ns.sort_unstable();
    let at = |part: f64| ns[((ns.len() - 1) as f64 * part) as usize];
    let real = frames as f64 / f64::from(RATE) * 1e9;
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

fn rig(period: usize) -> Result<(Runner, Control), String> {
    let mut granted = Granted::new(
        DeviceId("cost".into()),
        Direction::Output,
        RATE,
        period as u32,
        2,
        SampleFormat::F32,
    );
    granted.latency.output_queue_frames = Some(1_234);
    let (process, arrives) = engine::deferred(false);
    let runner = Runner::new(process, &granted, None);
    let mut control = arrives
        .try_recv()
        .map_err(|_| "the engine was not prepared".to_string())??;
    control.facts(StreamFacts::output(&granted));
    Ok((runner, control))
}

/// `count` notes spread over the round, `chord` keys at a time, each `length` ticks long.
fn phrase(count: usize, chord: usize, length: i64) -> Document {
    let mut document = Document::new();
    let steps = count / chord;
    for n in 0..count {
        let start = (n / chord) as i64 * ROUND / steps as i64 + 37 * (n % 7) as i64;
        let key = 40 + (n % chord) as u8 * 3;
        let _ = document.played(start.min(ROUND - 1), length, key, 100);
    }
    document
}

fn calls(name: &str, period: usize, document: &Document, hand: bool) -> Result<(), String> {
    let (mut runner, mut control) = rig(period)?;
    control.apply(&document.view())?;
    control.play()?;
    let mut out = vec![0.0f32; 2 * period];
    let ns_of = |frame: u64| 1_000_000_000 + frame * 62_500 / 3;
    let (mut now, mut audio, mut both) = (0u64, Vec::new(), Vec::new());
    let rounds = 2 * 16 * 28_800 / period; // two rounds at 100 beats a minute
    for n in 0..rounds + 400 {
        let begun = Instant::now();
        control.pump()?;
        if hand && n % 40 == 0 {
            let key = 90 + (n / 40 % 8) as u8;
            control.press(key, 100, ns_of(now));
        } else if hand && n % 40 == 20 {
            let key = 90 + (n / 40 % 8) as u8;
            let _ = control.let_go(key, ns_of(now));
        }
        let between = Instant::now();
        runner.run(period, &mut out, &[], IoTime::new(now, ns_of(now), 0));
        let done = Instant::now();
        std::hint::black_box(&out);
        now += period as u64;
        if n >= 400 {
            audio.push((done - between).as_nanos() as u64);
            both.push((done - begun).as_nanos() as u64);
        }
    }
    let stats = control.stats();
    line(&format!("{name}, the callback"), audio, period);
    line(&format!("{name}, with the control side"), both, period);
    println!(
        "{name}: notes begun {}, trouble {}",
        stats.notes, stats.trouble
    );
    Ok(())
}

fn main() -> Result<(), String> {
    // The beat alone, a phrase of 64 notes, and sixteen keys held all the time (every voice busy).
    calls("128 frames, the beat alone", 128, &Document::new(), false)?;
    calls(
        "128 frames, 64 notes and a hand",
        128,
        &phrase(64, 4, PPQ / 2),
        true,
    )?;
    calls(
        "128 frames, 16 voices all the time",
        128,
        &phrase(256, 16, PPQ),
        true,
    )?;
    calls(
        "480 frames, 16 voices all the time",
        480,
        &phrase(256, 16, PPQ),
        true,
    )?;

    // The control side: every turn of Tighten works the view out and gives the sequencer a new timeline.
    for count in [64usize, 1_024] {
        let (mut runner, mut control) = rig(128)?;
        let mut document = phrase(count, 4, PPQ / 8);
        document.grid(Grid::SIXTEENTHS);
        control.apply(&document.view())?;
        control.play()?;
        let mut out = vec![0.0f32; 256];
        let (mut views, mut applies, mut now) = (Vec::new(), Vec::new(), 0u64);
        for turn in 0..200u16 {
            document.tighten(turn * 5);
            let begun = Instant::now();
            let view = document.view();
            let between = Instant::now();
            control.apply(&view)?;
            let done = Instant::now();
            views.push((between - begun).as_nanos() as u64);
            applies.push((done - between).as_nanos() as u64);
            for _ in 0..4 {
                control.pump()?;
                runner.run(128, &mut out, &[], IoTime::new(now, now * 62_500 / 3, 0));
                now += 128;
            }
        }
        line(
            &format!("a turn of Tighten, {count} notes: the view"),
            views,
            128,
        );
        line(
            &format!("a turn of Tighten, {count} notes: to the sequencer"),
            applies,
            128,
        );
    }
    Ok(())
}
