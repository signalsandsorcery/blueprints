//! The worklet's callback asks for no memory and frees none.
//!
//! `runecraft-rt`'s guarded allocator does not build for the browser, so this runs the same exported functions
//! natively, in the order `worklet.js` calls them, and counts there. No test harness: nothing else may be running.

use arranger_web as web;
use blueprint_testkit::{AllocWatch, Report, as_callback};

#[global_allocator]
static GUARD: runecraft_rt::alloc_guard::GuardedAlloc = runecraft_rt::alloc_guard::GuardedAlloc;

fn main() {
    let mut report = Report::new();
    web::demo_song();
    let mut ready = web::start(48_000);
    for id in 1..=web::sounds() {
        web::expect(id, web::sound_channels(id), web::sound_frames(id));
        // The samples stay silent: this crate has no `unsafe` to write through a pointer as JavaScript does.
        let mut left = web::sound_frames(id);
        while left > 0 {
            let count = left.min(web::piece_frames());
            web::arrived(count);
            left -= count;
        }
        ready &= web::complete();
    }
    ready &= web::hand_over() && web::set_again(true) && web::play(0);
    report.check(
        "seven sounds and an arrangement are handed over",
        ready.then(|| "ready".into()).ok_or("refused".into()),
    );

    let watch = AllocWatch::start();
    let (mut begun, mut farthest) = (0, 0.0f64);
    for block in 0..22_500 {
        if block % 700 == 699 {
            web::play(64 * block);
        }
        as_callback(|| {
            web::render(128);
            while web::next_light() {
                begun += i32::from(web::light_step() > 0);
                farthest = farthest.max(web::place());
            }
        });
    }
    report.check("a minute in blocks of 128 frames", watch.check_none());
    let text = format!("it began {begun} times, the last at frame {farthest}");
    report.check(
        "it was playing",
        if begun > 30 && farthest > 1_000_000.0 {
            Ok(text)
        } else {
            Err(text)
        },
    );
    print!("{}", report.render());
    std::process::exit(report.exit_code());
}
