//! Limits a tone that is far too loud, and proves it without listening: `cargo run --example check_a_sound`.

use std::error::Error;
use std::process::ExitCode;

use signals_and_sorcery::dsp::cantrips::limiter::{Limiter, LimiterConfig};
use signals_and_sorcery::testkit::{Report, check_ceiling, check_noticed, check_silent};

fn main() -> Result<ExitCode, Box<dyn Error>> {
    // A hundredth of a second of silence, then a tone at eight times full scale.
    let loud: Vec<f32> = (0..48_000)
        .map(|n| match n {
            0..480 => 0.0,
            _ => 8.0 * (n as f32 * 440.0 / 48_000.0 * std::f32::consts::TAU).sin(),
        })
        .collect();
    let (mut left, mut right) = (loud.clone(), loud.clone());

    let mut limiter = Limiter::new(48_000, 2, LimiterConfig::SAFETY)?;
    limiter.process(&mut [&mut left[..], &mut right[..]])?;

    let mut report = Report::new();
    report.check(
        "never above the ceiling",
        check_ceiling(&left, limiter.ceiling()),
    );
    report.check("silence stays silent", check_silent(&left, 0..480));
    // The same check on the tone as it was: a check that finds nothing there would prove nothing here.
    report.check(
        "the check can fail",
        check_noticed(check_ceiling(&loud, limiter.ceiling())),
    );
    print!("{}", report.render());
    Ok(if report.passed() {
        ExitCode::SUCCESS
    } else {
        ExitCode::FAILURE
    })
}
