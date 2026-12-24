//! The page's own functions, run natively as the browser runs them: the callback never asks for memory.
//!
//! No test harness (`harness = false`): nothing else runs while the count is watched.

use blueprint_testkit::{AllocWatch, Report, as_callback};
use wave_editor_web as web;

#[global_allocator]
static GUARD: runecraft_rt::alloc_guard::GuardedAlloc = runecraft_rt::alloc_guard::GuardedAlloc;

fn main() {
    let mut report = Report::new();
    // The page: open the demo and edit it.
    web::demo_file();
    let mut ready = web::open_file();
    while web::read_piece() {}
    ready &= web::run(3, 0.0, 288_000, 312_000) && web::run(9, 0.0, 60_000, 90_000);
    ready &= web::run(5, 0.0, 0, 50_000);
    // The worklet: the same sound under the same number, silent here because only the memory counts.
    ready &= web::start(48_000);
    let mut left = web::sound_frames(0);
    web::expect(web::sound_id(0), web::rate(), web::sound_channels(0), left);
    while left > 0 {
        let count = left.min(web::piece_frames());
        web::arrived(count);
        left -= count;
    }
    ready &= web::complete();
    report.check(
        "a sound is handed over",
        ready.then(|| "ready".into()).ok_or("refused".into()),
    );
    report.check(
        "an edit that is not complete is refused",
        (web::plan_room(4).is_aligned() && !web::show())
            .then(|| "refused".into())
            .ok_or("taken".into()),
    );

    // The numbers of an edit cannot be written here without unsafe code, so the engine has none and stays silent. The
    // library's self-test counts with edits.
    let watch = AllocWatch::start();
    for block in 0..22_500 {
        match block % 900 {
            0 => web::set_span(9_000, 20_000, true),
            300 => web::play(block),
            600 => web::stop(),
            _ => true,
        };
        as_callback(|| {
            web::render(128);
            while web::next_light() {}
        });
    }
    report.check("a minute in blocks of 128 frames", watch.check_none());
    print!("{}", report.render());
    std::process::exit(report.exit_code());
}
