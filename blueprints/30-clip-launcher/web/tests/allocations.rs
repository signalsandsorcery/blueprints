//! The worklet's callback asks for no memory and frees none.
//!
//! `runecraft-rt`'s guarded allocator does not build for the browser, so this runs the same exported functions
//! natively, in the order `worklet.js` calls them, and counts there. No test harness: nothing else may be running.

use blueprint_testkit::{AllocWatch, Report, as_callback};
use clip_launcher_web as web;

#[global_allocator]
static GUARD: runecraft_rt::alloc_guard::GuardedAlloc = runecraft_rt::alloc_guard::GuardedAlloc;

fn main() {
    let mut report = Report::new();
    let ready = web::start(48_000) && web::tempo(112.0) && web::press(1, 0, 1);
    report.check(
        "the loops are made and a scene is pressed",
        ready.then(|| "ready".into()).ok_or("refused".into()),
    );

    let watch = AllocWatch::start();
    let (mut begun, mut round, mut beats, mut refused) = (0, 0, 0.0f64, 0);
    for block in 0..22_500 {
        if block % 1_500 == 1_499 {
            let n = block / 1_500;
            // The next scene, then a clip, then one is taken back. Some places are empty: that is refused.
            refused += i32::from(!web::press([1, 0, 4][n % 3], n % 5, n % 5));
        }
        as_callback(|| {
            web::render(128);
            while web::next_light() {
                begun += i32::from(web::what() == 3);
                round += i32::from(web::what() == 4);
                if web::what() == 6 {
                    beats = beats.max(web::number());
                }
            }
        });
    }
    report.check("a minute in blocks of 128 frames", watch.check_none());
    let text = format!(
        "{begun} clips began, {round} times one went round, {beats} beats, {refused} refused"
    );
    report.check(
        "it was playing",
        if begun > 20 && round > 20 && beats >= 110.0 && refused > 0 {
            Ok(text)
        } else {
            Err(text)
        },
    );
    print!("{}", report.render());
    std::process::exit(report.exit_code());
}
