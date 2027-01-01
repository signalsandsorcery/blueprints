//! The worklet's callback allocates nothing.
//!
//! `runecraft-rt`'s guarded allocator does not build for the browser, so this runs the same exported functions
//! natively, in the order `worklet.js` calls them, and counts there. No test harness: nothing else may be running.

use blueprint_testkit::{AllocWatch, Report};
use mixer_web as web;

#[global_allocator]
static GUARD: runecraft_rt::alloc_guard::GuardedAlloc = runecraft_rt::alloc_guard::GuardedAlloc;

fn main() {
    let mut report = Report::new();
    // Handing it the tracks needs a pointer, which is the page's side. Here they stay silent, and there are eight.
    let mut ready = web::start(48_000) && web::sound_frames() == 480_000;
    for _ in 0..8 {
        ready &= !web::sound_room().is_null() && web::arrived();
    }
    // A ninth has no room.
    ready &= web::sound_room().is_null();
    ready &= web::play();
    report.check(
        "the engine takes its eight tracks",
        ready.then(|| "ready".into()).ok_or("refused".into()),
    );
    let run = |blocks: u32| {
        let mut readings = 0;
        for block in 0..blocks {
            // A hand on a fader and a pan. The insert stays: a new one asks for memory between two callbacks.
            let turn = (block % 40) as f32;
            web::strip(4, -turn, turn / 20.0 - 1.0, -12.0, -12.0, 0, false, false);
            web::apply(-turn / 4.0);
            web::render(128);
            readings += u32::from(web::next_light());
            // What the message handler does between two callbacks.
            web::tend();
        }
        readings
    };
    // Our mix has an echo behind the lead and other effects. The first strip written puts them in.
    run(400);
    let watch = AllocWatch::start();
    let readings = run(22_500);
    report.check("a minute in blocks of 128 frames", watch.check_none());
    // Thirty times a second at most, on a whole block.
    let text = format!("the meters were read {readings} times");
    let read = (1_700..=1_810).contains(&readings);
    report.check("it was playing", if read { Ok(text) } else { Err(text) });
    print!("{}", report.render());
    std::process::exit(report.exit_code());
}
