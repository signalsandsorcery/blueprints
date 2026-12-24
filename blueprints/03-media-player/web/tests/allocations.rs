//! The worklet's callback asks for no memory and frees none.
//!
//! `runecraft-rt`'s guarded allocator does not build for the browser, so this runs the same exported functions
//! natively, in the order `worklet.js` calls them, and counts there. No test harness: nothing else may be running.

use blueprint_testkit::{AllocWatch, Report, as_callback};
use media_player_web as web;

#[global_allocator]
static GUARD: runecraft_rt::alloc_guard::GuardedAlloc = runecraft_rt::alloc_guard::GuardedAlloc;

fn main() {
    let mut report = Report::new();
    let mut ready = web::start(48_000);
    for id in 0..2 {
        web::demo_file(id as usize);
        ready &= web::open_file();
        web::expect(
            id,
            web::file_rate(),
            web::file_channels(),
            web::file_frames(),
        );
        // The samples stay silent: this crate has no `unsafe` to write through a pointer as JavaScript does.
        while let frames @ 1.. = web::decode_piece(true) {
            web::arrived(frames);
        }
        ready &= web::complete();
    }
    ready &= web::switch_to(0, 1.0, 0) && web::set_next(1, 1.0) && web::play();
    report.check(
        "two files are read and handed over",
        ready.then(|| "ready".into()).ok_or("refused".into()),
    );

    let watch = AllocWatch::start();
    let (mut reports, mut ended) = (0, false);
    for block in 0..22_500 {
        if block % 1_000 == 500 && block < 10_000 {
            web::seek(block * 80);
        }
        as_callback(|| {
            web::render(128);
            while web::next_light() {
                reports += 1;
                ended |= web::ended() && web::track() == 1;
            }
        });
    }
    report.check("a minute in blocks of 128 frames", watch.check_none());
    let text = format!("{reports} reports, the end of the second file reached: {ended}");
    report.check(
        "it was playing",
        if reports > 10 && ended {
            Ok(text)
        } else {
            Err(text)
        },
    );
    print!("{}", report.render());
    std::process::exit(report.exit_code());
}
