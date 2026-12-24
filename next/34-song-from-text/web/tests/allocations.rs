//! The worklet's callback asks for no memory and frees none.
//!
//! `runecraft-rt`'s guarded allocator does not build for the browser, so this runs the same exported functions
//! natively, in the order `worklet.js` calls them, and counts there. No test harness: nothing else may be running.

#![allow(
    unsafe_code,
    reason = "a page writes the song where the module says, and so does this"
)]

use blueprint_testkit::{AllocWatch, Report, as_callback};
use song_from_text_web as web;

#[global_allocator]
static GUARD: runecraft_rt::alloc_guard::GuardedAlloc = runecraft_rt::alloc_guard::GuardedAlloc;

const TUNE: &str = include_str!("../../tunes/night-drive.txt");

fn main() {
    let mut report = Report::new();
    let song = song_from_text::compose(TUNE, "song").unwrap_or_default();
    let room = web::room(song.len());
    if !room.is_null() {
        // SAFETY: `room` gave a place of just this length, and nothing else uses it before `load`.
        unsafe { std::ptr::copy_nonoverlapping(song.as_ptr(), room, song.len()) };
    }
    let ready = web::start(48_000) && web::load() && web::play();
    report.check(
        "the song is loaded",
        ready.then(|| "ready".into()).ok_or("refused".into()),
    );

    let mut asked = 0;
    let (mut begun, mut waited, mut rested, mut refused) = (0, 0, 0, 0);
    for block in 0..45_000 {
        if block % 1_501 == 1_500 {
            // The next scene; at times another one before it, a stop, or the beginning.
            let n = block / 1_501;
            refused += i32::from(!web::go(n % 4));
            match n % 7 {
                3 => web::stop(),
                5 => refused += i32::from(!web::play()),
                _ => refused += i32::from(!web::go(n % 3)),
            }
        }
        // Only the callback is counted: a press may ask for memory.
        let watch = AllocWatch::start();
        as_callback(|| {
            web::render(128);
            while web::next_light() {
                match web::what() {
                    0 => begun += 1,
                    1 => waited += 1,
                    _ => rested += 1,
                }
            }
        });
        asked += watch.allocations();
    }
    report.check(
        "two minutes in blocks of 128 frames",
        match (AllocWatch::installed(), asked) {
            (true, 0) => Ok("0 allocations in the callback".into()),
            (true, asked) => Err(format!("{asked} allocations in the callback")),
            (false, _) => Err("nothing was counted".into()),
        },
    );
    let text = format!("{begun} scenes began, {waited} waited, {rested} rests, {refused} refused");
    report.check(
        "it was playing",
        if begun > 10 && waited > 5 && rested > 1 {
            Ok(text)
        } else {
            Err(text)
        },
    );
    print!("{}", report.render());
    std::process::exit(report.exit_code());
}
