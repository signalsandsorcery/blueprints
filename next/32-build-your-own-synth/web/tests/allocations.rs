//! The worklet's callback allocates nothing.
//!
//! `runecraft-rt`'s guarded allocator does not build for the browser, so this runs the same exported functions
//! natively, in the order `worklet.js` calls them, and counts there. No test harness: nothing else may be running.

use blueprint_testkit::{AllocWatch, Report};
use my_synth_web as web;

#[global_allocator]
static GUARD: runecraft_rt::alloc_guard::GuardedAlloc = runecraft_rt::alloc_guard::GuardedAlloc;

fn main() {
    let mut report = Report::new();
    let ready = web::start(48_000) && web::play_tune();
    report.check(
        "the engine starts",
        ready.then(|| "ready".into()).ok_or("refused".into()),
    );

    let watch = AllocWatch::start();
    let (mut most, mut taken) = (0, true);
    for block in 0..22_500u32 {
        // A key every tenth of a second, held for half a second, and a knob turned as often.
        if block % 38 == 0 {
            taken &= web::note_on(block, 40.0 + (block % 40) as f32, 0.3);
            taken &= web::set(3, 200.0 + (block % 4_000) as f32);
        }
        if block % 38 == 19 && block > 200 {
            taken &= web::note_off(block - 19 - 190);
        }
        web::render(128);
        most = most.max(web::sounding());
    }
    report.check("a minute in blocks of 128 frames", watch.check_none());
    let text = format!("up to {most} voices sounded, trouble {}", web::trouble());
    let played = taken && most >= 5 && web::trouble() == 0.0;
    report.check("it was playing", if played { Ok(text) } else { Err(text) });
    print!("{}", report.render());
    std::process::exit(report.exit_code());
}
