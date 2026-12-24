//! The worklet's callback asks for no memory and frees none.
//!
//! `runecraft-rt`'s guarded allocator does not build for the browser, so this runs the same exported functions
//! natively, in the order `worklet.js` calls them, and counts there. No test harness: nothing else may be running.

use blueprint_testkit::{AllocWatch, Report, as_callback};
use pedalboard_web as web;

#[global_allocator]
static GUARD: runecraft_rt::alloc_guard::GuardedAlloc = runecraft_rt::alloc_guard::GuardedAlloc;

fn main() {
    let mut report = Report::new();
    web::demo_sound(0);
    let mut ready = web::start(48_000);
    web::expect(web::rate(), web::channels(), web::frames());
    // The samples stay zero: this crate has no `unsafe` to write through a pointer as JavaScript does. The pedals work on
    // silence as on a sound.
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

    let (mut counted, mut changes, mut refused) = (0, 0, 0);
    for block in 0..22_500u32 {
        // A new order allocates, and so do its second step and a message from the page: between two callbacks.
        let turn = (block / 90) as i32;
        let done = match block % 90 {
            0 => web::arrange(turn % 4, (turn + 1) % 4, (turn + 2) % 4, (turn + 3) % 4),
            30 => web::set(turn % 4, 0, (turn % 3).min(1) as f32),
            60 => web::set(turn % 4, 1, (block % 700) as f32),
            _ => {
                web::tend();
                true
            }
        };
        refused += u32::from(!done);
        let watch = AllocWatch::start();
        as_callback(|| {
            web::render(128);
            while web::next_light() {
                changes += u32::from(web::light_step() >= 0);
            }
        });
        counted += watch.allocations();
    }
    let text = format!("{counted} allocations");
    report.check(
        "a minute in blocks of 128 frames",
        if AllocWatch::installed() && counted == 0 {
            Ok(text)
        } else {
            Err(text)
        },
    );
    let text = format!(
        "{changes} parts of the sound, {refused} orders refused, {} cables cut",
        web::cut()
    );
    report.check(
        "it was playing",
        if changes > 90 && refused == 0 && web::cut() == 0 {
            Ok(text)
        } else {
            Err(text)
        },
    );
    print!("{}", report.render());
    std::process::exit(report.exit_code());
}
