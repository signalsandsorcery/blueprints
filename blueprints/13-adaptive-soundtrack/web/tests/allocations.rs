//! The worklet's callback asks for no memory and frees none.
//!
//! `runecraft-rt`'s guarded allocator does not build for the browser, so this runs the same exported functions
//! natively, in the order `worklet.js` calls them, and counts there. No test harness: nothing else may be running.

use adaptive_soundtrack_web as web;
use blueprint_testkit::{AllocWatch, Report, as_callback};

#[global_allocator]
static GUARD: runecraft_rt::alloc_guard::GuardedAlloc = runecraft_rt::alloc_guard::GuardedAlloc;

fn main() {
    let mut report = Report::new();
    let mut ready = web::start(48_000);
    web::compose(0);
    for number in 0..web::sounds() {
        let mut left = web::compose(number);
        web::expect(web::made_channels(), left);
        // The samples stay silent: this crate has no `unsafe` to write through a pointer as JavaScript does.
        while left > 0 {
            let piece = left.min(web::piece_frames());
            web::arrived(piece);
            left -= piece;
        }
        ready &= web::complete();
    }
    ready &= web::play() && web::danger(0.5);
    for _ in 0..100 {
        as_callback(|| {
            web::render(128);
        });
    }
    report.check(
        "the song is composed and handed over",
        ready.then(|| "ready".into()).ok_or("refused".into()),
    );

    // Two minutes on the audio thread: wishes and the dial between callbacks, as messages bring them.
    let watch = AllocWatch::start();
    let mut reports = 0;
    let mut heard = [0u32; 4];
    for block in 0..45_000 {
        if block % 1_500 == 0 {
            web::go(block / 1_500 % 4);
        }
        if block % 20 == 0 {
            web::danger((block / 20 % 100) as f32 / 100.0);
        }
        as_callback(|| {
            web::render(128);
            while web::next_light() {
                reports += 1;
                if let Some(place) = heard.get_mut(web::light_step() as usize) {
                    *place += 1;
                }
            }
        });
    }
    report.check("two minutes in blocks of 128 frames", watch.check_none());
    let text = format!(
        "{reports} reports, by place {heard:?}, {} late",
        web::trouble()
    );
    report.check(
        "all four places were heard",
        if heard.iter().all(|count| *count > 2) && web::trouble() == 0.0 {
            Ok(text)
        } else {
            Err(text)
        },
    );
    print!("{}", report.render());
    std::process::exit(report.exit_code());
}
