//! The worklet's callback asks for no memory and frees none.
//!
//! `runecraft-rt`'s guarded allocator does not build for the browser, so this runs the same exported functions
//! natively, in the order `worklet.js` calls them, and counts there. No test harness: nothing else may be running.

use best_take_web as web;
use blueprint_testkit::{AllocWatch, Report, as_callback, check_zero};

#[global_allocator]
static GUARD: runecraft_rt::alloc_guard::GuardedAlloc = runecraft_rt::alloc_guard::GuardedAlloc;

/// The page's plan, told to the engine as `worklet.js` does.
fn tell_plan() -> bool {
    as_callback(|| {
        (0..web::pieces()).all(|n| web::plan_piece(web::piece_from(n), web::piece_take(n)))
            && web::plan_complete()
    })
}

fn main() {
    let mut report = Report::new();
    let mut ready = web::open_demo() && web::start(web::rate());
    web::expect(web::frames());
    // The samples stay silent: this crate has no `unsafe` to write through a pointer as JavaScript does.
    let mut left = web::frames();
    while left > 0 {
        let count = left.min(web::piece_frames());
        web::arrived(count);
        left -= count;
    }
    ready &= web::complete() && tell_plan() && web::seek(48_000) && web::play();
    report.check(
        "three takes are read and handed over",
        ready.then(|| "ready".into()).ok_or("refused".into()),
    );

    let watch = AllocWatch::start();
    let (mut reports, mut furthest, mut taken, mut page) = (0, 0.0f64, 0, 0);
    for block in 0..22_500 {
        if block % 5_000 == 4_000 {
            web::seek(60_000);
        }
        if block % 100 == 0 {
            // A swipe on the page, which keeps it for Undo on a thread of its own, and its plan on the way to the engine.
            let from = block * 37 % 400_000;
            let before = watch.allocations();
            web::use_take(block / 100 % 3, from, from + 9_000);
            page += watch.allocations() - before;
            taken += usize::from(tell_plan());
        }
        as_callback(|| {
            web::render(128);
            while web::next_light() {
                reports += 1;
                furthest = furthest.max(web::place());
            }
        });
    }
    let seen = watch.allocations() - page;
    report.check(
        "a minute in blocks of 128 frames",
        match AllocWatch::installed() {
            true => check_zero("allocations on the audio thread", seen),
            false => Err("the guarded allocator is not installed".into()),
        },
    );
    let text = format!("{reports} reports, {taken} plans, as far as frame {furthest}");
    report.check(
        "it was playing, and every plan was taken",
        if reports > 1_000 && taken == 225 && furthest > 470_000.0 {
            Ok(text)
        } else {
            Err(text)
        },
    );
    print!("{}", report.render());
    std::process::exit(report.exit_code());
}
