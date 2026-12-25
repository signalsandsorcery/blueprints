//! The worklet's callback asks for no memory and frees none.
//!
//! `runecraft-rt`'s guarded allocator does not build for the browser, so this runs the same exported functions
//! natively, in the order `worklet.js` calls them, and counts there. No test harness: nothing else may be running.

#![expect(
    unsafe_code,
    reason = "bytes are written through a pointer, as JavaScript does"
)]

use blueprint_testkit::{AllocWatch, Report, as_callback, check_zero};
use tracks_from_disk_web as web;

#[global_allocator]
static GUARD: runecraft_rt::alloc_guard::GuardedAlloc = runecraft_rt::alloc_guard::GuardedAlloc;

const RATE: f64 = 48_000.0;

/// Bytes of a file of the demo to where the engine reads them: the page's part.
fn bring(track: usize, from: f64, count: usize) {
    assert!(count <= web::piece_bytes());
    let bytes = web::read_paper(track, from, count);
    // SAFETY: `read_paper` says where `count` bytes are, and `landing` where `piece_bytes` of them have room. They are two
    // different vectors, and neither changes meanwhile.
    unsafe { std::ptr::copy_nonoverlapping(bytes, web::landing(), count) };
}

fn main() {
    let mut report = Report::new();
    let mut ready = web::open_demo() == 24 && web::start(RATE as u32);
    // The most it will ever read at once, so that the page's own memory does not grow while the engine is watched.
    bring(0, 0.0, web::piece_bytes());
    for track in 0..24 {
        bring(track, 0.0, 65_536);
        ready &= web::track(web::paper_bytes(track), 65_536);
    }
    ready &= web::complete() && web::jump(600.0 * RATE) && web::play();
    report.check(
        "24 tracks are handed over",
        ready.then(|| "ready".into()).ok_or("refused".into()),
    );

    let watch = AllocWatch::start();
    let (mut reports, mut furthest, mut pieces) = (0, 0.0f64, 0);
    for block in 0..22_500usize {
        as_callback(|| {
            web::render(128);
            while web::next_light() {
                reports += 1;
                furthest = furthest.max(web::place());
            }
            // The page's answer comes between two callbacks.
            if web::next_want() {
                pieces += 1;
                bring(web::want_track(), web::want_from(), web::want_bytes());
                web::arrived(web::want_track(), web::want_from(), web::want_bytes());
            }
            if block % 3_000 == 2_000 {
                web::jump(block as f64 * 5_000.0);
                web::mute(block / 3_000, block % 6_000 == 2_000);
            }
        });
    }
    let seen = watch.allocations();
    report.check(
        "a minute in blocks of 128 frames",
        match AllocWatch::installed() {
            true => check_zero("allocations on the audio thread", seen),
            false => Err("the guarded allocator is not installed".into()),
        },
    );
    let late: f64 = (0..24).map(|track| web::late(track)).sum();
    let text = format!("{reports} reports, {pieces} pieces, {late} frames late");
    report.check(
        "it was playing, and the pieces came",
        if reports > 1_000 && pieces > 24 * 60 && late == 0.0 && furthest > 60.0 * RATE {
            Ok(text)
        } else {
            Err(text)
        },
    );
    print!("{}", report.render());
    std::process::exit(report.exit_code());
}
