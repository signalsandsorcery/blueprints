//! The worklet's callback asks for no memory and frees none.
//!
//! `runecraft-rt`'s guarded allocator does not build for the browser, so this runs the same exported functions
//! natively, in the order `worklet.js` calls them, and counts there. No test harness: nothing else may be running.

use blueprint_testkit::{AllocWatch, Report, as_callback, check_same};
use sound_check_web as web;

#[global_allocator]
static GUARD: runecraft_rt::alloc_guard::GuardedAlloc = runecraft_rt::alloc_guard::GuardedAlloc;

fn main() {
    let mut report = Report::new();
    let started = web::start(48_000);
    web::count(true);
    web::tone(true);
    let watch = AllocWatch::start();
    let mut reports = 0;
    let mut now = 0.0;
    for call in 0..11_250u64 {
        // Two calls for each turn of the device, and once a turn that comes 11 ms too late.
        if call % 2 == 0 {
            now += 256.0 / 48.0;
        }
        if call == 5_000 {
            now += 11.0;
        }
        as_callback(|| {
            web::called(now);
            web::render(128);
            while web::next_light() {
                reports += 1;
            }
        });
    }
    let none = watch.check_none();
    report.check("half a minute in blocks of 128 frames", none);
    report.check(
        "ten reports a second, and one late call",
        check_same(
            "numbers",
            &[
                f64::from(started),
                f64::from(reports),
                web::calls(),
                web::late(),
                f64::from(web::period()),
            ],
            // The first report comes at once. A second, 375 calls, goes by to learn the block of 256 frames.
            &[1.0, 301.0, 10_875.0, 1.0, 256.0],
        ),
    );
    print!("{}", report.render());
    std::process::exit(report.exit_code());
}
