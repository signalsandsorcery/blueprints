//! The worklet's callback asks for no memory and frees none.
//!
//! `runecraft-rt`'s guarded allocator does not build for the browser, so this runs the same exported functions
//! natively, in the order `worklet.js` calls them, and counts there. No test harness: nothing else may be running.

use blueprint_testkit::{AllocWatch, Report, as_callback};
use music_theory_web as web;

#[global_allocator]
static GUARD: runecraft_rt::alloc_guard::GuardedAlloc = runecraft_rt::alloc_guard::GuardedAlloc;

fn main() {
    let mut report = Report::new();
    let ready = web::start(48_000);
    for bar in 0..8 {
        web::set_bar(bar, bar % 7, bar % 5);
    }
    web::set_key(6, 2, true);
    let ready = ready && web::apply(8, 180, true, true) && web::play();
    report.check(
        "the engine starts",
        ready.then(|| "ready".into()).ok_or("refused".into()),
    );

    let watch = AllocWatch::start();
    let mut lights = 0;
    for block in 0..22_500 {
        if block % 100 == 0 {
            web::press_key(60);
        }
        as_callback(|| {
            web::render(128);
            while web::next_light() {
                lights += 1;
            }
        });
    }
    report.check("a minute in blocks of 128 frames", watch.check_none());
    // The bars are 4/4, 3/4, 5/4, 6/8, 7/8, 4/4, 3/4 and 5/4: 37 beats, as long as 30.5 quarter notes. A minute has 180.
    let expected = 180.0 / 30.5 * 37.0;
    let text = format!("the light moved {lights} times");
    let moved = (f64::from(lights) - expected).abs() < 6.0;
    report.check("it was playing", if moved { Ok(text) } else { Err(text) });
    print!("{}", report.render());
    std::process::exit(report.exit_code());
}
