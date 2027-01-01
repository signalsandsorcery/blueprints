//! The worklet's callback asks for no memory and frees none.
//!
//! `runecraft-rt`'s guarded allocator does not build for the browser, so this runs the same exported functions
//! natively, in the order `worklet.js` calls them, and counts there. No test harness: nothing else may be running.

use blueprint_testkit::{AllocWatch, Report, as_callback};
use piano_roll_web as web;

#[global_allocator]
static GUARD: runecraft_rt::alloc_guard::GuardedAlloc = runecraft_rt::alloc_guard::GuardedAlloc;

fn main() {
    let mut report = Report::new();
    // The engine begins with four empty bars. Handing it a plan needs a pointer, which is the page's side: here it
    // plays keys pressed by hand. The self-test counts with the fullest clip.
    let ready = web::start(48_000) && web::play(0.0);
    report.check(
        "the engine starts",
        ready.then(|| "ready".into()).ok_or("refused".into()),
    );
    let warm = |blocks: u32| {
        let mut lights = 0;
        for block in 0..blocks {
            match block % 100 {
                0 => _ = web::press_key(60, 100),
                50 => _ = web::release_key(60),
                _ => {}
            }
            as_callback(|| {
                web::render(128);
                while web::next_light() {
                    lights += 1;
                }
            });
        }
        lights
    };
    warm(400);
    let watch = AllocWatch::start();
    let lights = warm(22_500);
    report.check("a minute in blocks of 128 frames", watch.check_none());
    // 100 quarter notes a minute, and two steps for each.
    let text = format!("the playhead was announced {lights} times");
    let moved = (195..=205).contains(&lights);
    report.check("it was playing", if moved { Ok(text) } else { Err(text) });
    print!("{}", report.render());
    std::process::exit(report.exit_code());
}
