//! The self-test: the tone, the counting and the verdict, with no audio device.

use aethergate::Offline;
use blueprint_testkit::{
    AllocWatch, Outcome, Report, check_noticed, check_same, check_silent, db, largest_step, peak,
};

use crate::result::{Measured, Verdict};
use crate::tone::{HERTZ, LEVEL_DB, Tone};
use crate::watch::{Groups, Watch};

/// Run every scenario and return the report.
pub fn run() -> Report {
    let mut report = Report::new();
    tone(&mut report);
    blocks(&mut report);
    calls(&mut report);
    allocations(&mut report);
    report
}

fn within(actual: f64, low: f64, high: f64, unit: &str) -> Outcome {
    let text = format!("{actual:.3} {unit}");
    if (low..=high).contains(&actual) {
        Ok(text)
    } else {
        Err(format!("{text}, not from {low} to {high}"))
    }
}

/// The tone is as soft as it says, on its note, and comes and goes with no click.
fn tone(report: &mut Report) {
    for rate in [44_100, 48_000, 96_000] {
        let (tone, switch) = Tone::new();
        let mut renderer = Offline::new(rate, 2, 512, Box::new(tone));
        let second = rate as usize;
        let mut left = Vec::new();
        let mut same = true;
        let mut block = [0.0f32; 2 * 500];
        while left.len() < 4 * second {
            // Off for a second, on for two, and off again.
            switch.set((second..3 * second).contains(&left.len()));
            renderer.render(&mut block);
            for frame in block.as_chunks::<2>().0 {
                left.push(frame[0]);
                same &= frame[0] == frame[1];
            }
        }
        let on = second.next_multiple_of(500);
        let steady = &left[on + second / 2..on + second * 3 / 2];
        report.check(
            format!("{rate} Hz: silence before the tone"),
            check_silent(&left, 0..on),
        );
        report.check(
            format!("{rate} Hz: its level"),
            within(
                db(f64::from(peak(steady))),
                f64::from(LEVEL_DB) - 0.05,
                f64::from(LEVEL_DB) + 0.01,
                "dB",
            ),
        );
        let turns = steady.windows(2).filter(|w| w[0] < 0.0 && w[1] >= 0.0);
        report.check(
            format!("{rate} Hz: its note"),
            within(
                turns.count() as f64,
                HERTZ - 1.0,
                HERTZ + 1.0,
                "turns a second",
            ),
        );
        // Nothing steps further than the wave itself does where it is steepest.
        let steepest = std::f64::consts::TAU * HERTZ / f64::from(rate) * 10f64.powf(-30.0 / 20.0);
        report.check(
            format!("{rate} Hz: no click when it comes and goes"),
            within(
                f64::from(largest_step(&left).0),
                steepest * 0.99,
                steepest * 1.01,
                "the largest step",
            ),
        );
        report.check(
            format!("{rate} Hz: silence after it, and both sides the same"),
            check_silent(&left, 7 * second / 2..4 * second)
                .and_then(|text| same.then_some(text).ok_or("the sides differ".into())),
        );
    }
}

const RATE: u32 = 48_000;
/// A device that takes 480 frames, 10 ms, at a time.
const PERIOD: u32 = 480;

/// Thirty seconds of calls for 128 frames, as a browser makes them for such a device: three or four in a row, then a rest.
/// `wait` says how many milliseconds later than it should the device's nth turn begins.
fn play(wait: impl Fn(u64) -> u64) -> Measured {
    let mut watch = Watch::new(RATE, PERIOD);
    let mut given = 0;
    for turn in 0..3_000u64 {
        let begins = 1_000_000 * (10 * turn + wait(turn));
        while given < u64::from(PERIOD) * (turn + 1) {
            watch.call(128, begins);
            given += 128;
        }
    }
    Measured {
        complete: true,
        rate: Some(RATE),
        block: Some(128),
        period: Some(PERIOD),
        calls: Some(watch.calls()),
        late: Some(watch.late()),
        gaps: Some(0),
        ..Measured::default()
    }
}

/// The device's block, learned from a second of calls.
fn blocks(report: &mut Report) {
    // Times in whole milliseconds, which is all that a browser gives.
    let learned = |period: u64| {
        let mut groups = Groups::new(RATE, 128);
        let mut given = 0;
        for turn in 0..u64::from(RATE) / period {
            let begins = turn * period * 1_000 / u64::from(RATE);
            while given < period * (turn + 1) {
                groups.call(begins * 1_000_000);
                given += 128;
            }
        }
        groups.period()
    };
    report.check(
        "the device's block is learned from the calls",
        check_same(
            "frames",
            &[128, 256, 480, 1_024, 4_096].map(learned),
            // 480 is not a whole number of calls: three groups of four, then one of three.
            &[128, 256, 512, 1_024, 4_096].map(Some),
        ),
    );
    report.check(
        "with no calls nothing is learned",
        check_same("frames", &[Groups::new(RATE, 128).period()], &[None]),
    );
}

/// `aethergate`'s count of late calls, fed with the times of a browser's calls.
fn calls(report: &mut Report) {
    let even = play(|_| 0);
    let steady = |measured: &Measured| {
        let text = measured.lines()[1].1.clone();
        match measured.verdict() {
            Verdict::Steady => Ok(text),
            _ => Err(text),
        }
    };
    report.check("calls in even groups are never late", steady(&even));
    // Every seventh turn comes 9 ms late, which is less than one period.
    report.check(
        "a little unevenness is not late",
        steady(&play(|turn| if turn % 7 == 3 { 9 } else { 0 })),
    );
    let slow = |turn: u64| if turn % 500 == 250 { 11 } else { 0 };
    report.check(
        "six turns that come more than two periods after the last are six late calls",
        check_same("late calls", &[play(slow).late], &[Some(6)]),
    );
    // The deliberate break.
    report.check(
        "one late turn in thirty seconds is noticed",
        check_noticed(steady(&play(|turn| if turn == 1_500 { 11 } else { 0 }))),
    );
}

fn allocations(report: &mut Report) {
    let (tone, switch) = Tone::new();
    let mut renderer = Offline::new(RATE, 2, 512, Box::new(tone));
    let mut watched = Watch::new(RATE, PERIOD);
    let mut block = [0.0f32; 2 * 512];
    let watch = AllocWatch::start();
    for n in 0..3_000u64 {
        switch.set(n % 700 < 500);
        watched.call(512, n * 10_666_667);
        renderer.render(&mut block);
    }
    report.check(
        "half a minute of playing and counting asks for no memory",
        watch.check_none(),
    );
}
