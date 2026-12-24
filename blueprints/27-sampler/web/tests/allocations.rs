//! The worklet's callback asks for no memory and frees none.
//!
//! `runecraft-rt`'s guarded allocator does not build for the browser, so this runs the same exported functions
//! natively, in the order `worklet.js` calls them, and counts there. No test harness: nothing else may be running.

use blueprint_testkit::{AllocWatch, Report, as_callback};
use sampler_web as web;

#[global_allocator]
static GUARD: runecraft_rt::alloc_guard::GuardedAlloc = runecraft_rt::alloc_guard::GuardedAlloc;

fn main() {
    let mut report = Report::new();
    web::demo_sound(0);
    let mut ready = web::start(48_000);
    web::expect(web::rate(), web::channels(), web::frames());
    // The samples and the numbers stay zero: this crate has no `unsafe` to write through a pointer as JavaScript does.
    // Zeros are brought into the sound: its first frames, without a loop.
    let mut left = web::frames();
    while left > 0 {
        let count = left.min(web::piece_frames());
        web::arrived(count);
        left -= count;
    }
    ready &= web::complete() && web::play();
    report.check(
        "a sound is handed over",
        ready.then(|| "ready".into()).ok_or("refused".into()),
    );

    let watch = AllocWatch::start();
    let (mut changes, mut keys, mut refused) = (0, 0, 0);
    for block in 0..22_500u32 {
        let done = match block % 60 {
            0 => web::press(40 + block / 60 % 40, 0.8),
            40 => web::let_go(40 + block / 60 % 40),
            _ => true,
        };
        refused += u32::from(!done);
        as_callback(|| {
            web::render(128);
            while web::next_light() {
                changes += 1;
                keys += u32::from(web::light_key(0) > 0);
            }
        });
    }
    report.check("a minute in blocks of 128 frames", watch.check_none());
    let text = format!("{changes} changes of the tune, {keys} with keys, {refused} orders refused");
    report.check(
        "it was playing",
        if changes > 80 && keys > 60 && refused == 0 {
            Ok(text)
        } else {
            Err(text)
        },
    );
    print!("{}", report.render());
    std::process::exit(report.exit_code());
}
