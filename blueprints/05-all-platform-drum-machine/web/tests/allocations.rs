//! The worklet's callback asks for no memory and frees none.
//!
//! `runecraft-rt`'s guarded allocator does not build for the browser, so this runs the same exported functions
//! natively, in the order `worklet.js` calls them, and counts there. No test harness: nothing else may be running.

use blueprint_testkit::{AllocWatch, Report, as_callback};
use drum_machine_web as web;

#[global_allocator]
static GUARD: runecraft_rt::alloc_guard::GuardedAlloc = runecraft_rt::alloc_guard::GuardedAlloc;

fn main() {
    let mut report = Report::new();
    let ready = web::start(48_000);
    for pad in 0..8 {
        for step in 0..16 {
            web::set_step(pad, step, 1 + (step as u32 % 2));
        }
    }
    let ready = ready && web::apply(false, 173_000, 58) && web::play();
    report.check(
        "the engine starts",
        ready.then(|| "ready".into()).ok_or("refused".into()),
    );

    // A minute of the fullest pattern there is, with a pad struck and the kit changed every 100 blocks.
    let watch = AllocWatch::start();
    let mut lights = 0;
    for block in 0..22_500 {
        if block % 100 == 0 {
            web::tap(block / 100 % 8, 2);
            // Another sound for every pad, all different.
            web::choose([12_345_678, 87_654_321, 11_111_111, 0][block / 100 % 4]);
        }
        as_callback(|| {
            web::render(128);
            while web::next_light() {
                lights += 1;
            }
        });
    }
    report.check(
        "a minute in blocks of 128 frames, with 225 changes of the kit",
        watch.check_none(),
    );
    // 60 s at 173 beats a minute is 692 sixteenths, and the last 50 ms are announced early.
    let moved = (691..=693).contains(&lights);
    let text = format!("the light moved {lights} times");
    report.check("it was playing", if moved { Ok(text) } else { Err(text) });
    print!("{}", report.render());
    std::process::exit(report.exit_code());
}
