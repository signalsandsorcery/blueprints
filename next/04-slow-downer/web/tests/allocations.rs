//! The worklet's callback asks for no memory and frees none.
//!
//! `runecraft-rt`'s guarded allocator does not build for the browser, so this runs the same exported functions
//! natively, in the order `worklet.js` calls them, and counts there. No test harness: nothing else may be running.

use blueprint_testkit::{AllocWatch, Report, as_callback};
use slow_downer_web as web;

#[global_allocator]
static GUARD: runecraft_rt::alloc_guard::GuardedAlloc = runecraft_rt::alloc_guard::GuardedAlloc;

fn main() {
    let mut report = Report::new();
    web::demo_file();
    let mut ready = web::open_file();
    while web::read_piece() {}
    ready &= web::start(web::rate());
    web::expect(web::channels(), web::frames());
    // The samples stay silent: this crate has no `unsafe` to write through a pointer as JavaScript does.
    let mut left = web::frames();
    while left > 0 {
        let count = left.min(web::piece_frames());
        web::arrived(count);
        left -= count;
    }
    ready &= web::complete();
    ready &= web::set_speed(0.6) && web::set_training(0.05, 1.0) && web::set_part(48_000, 144_000);
    ready &= web::seek(48_000) && web::play();
    report.check(
        "a song is read and handed over",
        ready.then(|| "ready".into()).ok_or("refused".into()),
    );

    let watch = AllocWatch::start();
    let (mut reports, mut rounds, mut fastest) = (0, 0, 0.0f64);
    for block in 0..22_500 {
        if block % 5_000 == 4_000 {
            web::seek(60_000);
        }
        if block % 500 == 0 {
            web::set_pitch(block / 500 % 25 - 12);
        }
        as_callback(|| {
            web::render(128);
            while web::next_light() {
                reports += 1;
                rounds = rounds.max(web::rounds());
                fastest = fastest.max(web::speed());
            }
        });
    }
    report.check("a minute in blocks of 128 frames", watch.check_none());
    let text = format!("{reports} reports, {rounds} rounds, up to {fastest:.2} of the speed");
    report.check(
        "it was playing, and got faster",
        if reports > 1_000 && rounds > 10 && fastest == 1.0 {
            Ok(text)
        } else {
            Err(text)
        },
    );
    print!("{}", report.render());
    std::process::exit(report.exit_code());
}
