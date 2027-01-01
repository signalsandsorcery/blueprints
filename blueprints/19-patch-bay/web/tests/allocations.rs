//! The worklet's callback asks for no memory and frees none, and a change loses nothing.
//!
//! `runecraft-rt`'s guarded allocator does not build for the browser, so this runs the same exported functions
//! natively, in the order `worklet.js` calls them, and counts there. No test harness: nothing else may be running.

use blueprint_testkit::{AllocWatch, Report, as_callback};
use patch_bay_web as web;

#[global_allocator]
static GUARD: runecraft_rt::alloc_guard::GuardedAlloc = runecraft_rt::alloc_guard::GuardedAlloc;

fn tell(line: &str) -> bool {
    web::write(line);
    web::tell()
}

fn main() {
    let mut report = Report::new();
    let ready = web::start(48_000) && web::turn();
    report.check(
        "the bay plays its first patch",
        ready.then(|| "ready".into()).ok_or("refused".into()),
    );

    // Each step is one that a hand makes on the page: told whole, then one turn before the next block.
    let steps: [&[&str]; 8] = [
        &["osc2 x echo1", "osc2 > filter1"],
        &["add echo", "osc1 > echo2", "echo2 > out"],
        &["filter1 x out", "echo1 > filter1", "filter1 > echo2"],
        &["echo1 x filter1", "osc1 pitch=61 level=0.2"],
        // The order of the two is turned round: the new cable waits for the old one.
        &["filter1 > echo1"],
        &["remove echo2", "filter1 > out"],
        &["add osc", "osc3 > filter1", "osc3 beat=5"],
        &["remove osc3"],
    ];
    let (mut told, mut turns, mut beats, mut refused) = (0, 0, 0, 0);
    let mut render = |blocks: usize| {
        for _ in 0..blocks {
            turns += usize::from(web::turn());
            let watch = AllocWatch::start();
            as_callback(|| {
                web::render(128);
                while web::next_light() {
                    beats += 1;
                }
            });
            watch.check_none()?;
        }
        Ok(())
    };
    let mut quiet = Ok(());
    for round in 0..40 {
        for (n, step) in steps.iter().enumerate() {
            for line in *step {
                if tell(line) {
                    told += 1;
                } else {
                    refused += 1;
                }
            }
            // Also while the cables of the step before still fade.
            quiet = quiet.and_then(|()| render(1 + (round * 7 + n * 3) % 70));
        }
        web::write(patch_bay::patch::DEMO);
        refused += usize::from(!web::take_over());
    }
    quiet = quiet.and_then(|()| render(100));
    report.check(
        "every callback, with changes between them, asks for no memory",
        quiet.map(|()| format!("{turns} blocks of 128 frames")),
    );
    let text = format!("{told} lines were told, {refused} refused, {beats} beats");
    report.check(
        "it was playing",
        if told == 40 * 17 && refused == 0 && beats == (turns * 128).div_ceil(24_000) {
            Ok(text)
        } else {
            Err(text)
        },
    );

    // The words for what cannot be, and nothing has changed.
    web::write("osc1 > out\nosc9 > out");
    let unread = !web::take_over() && web::refusal() > 0;
    web::write("echo1 > osc1");
    let held =
        !web::allows() && web::refusal() == "osc1 makes its own sound and has no input".len();
    let too_long = web::text_room(65_537).is_null();
    report.check(
        "a patch and a cable that cannot be are refused in words",
        if unread && held && too_long {
            Ok("both, and a text that is too long".into())
        } else {
            Err(format!("unread {unread}, held {held}, too long {too_long}"))
        },
    );
    print!("{}", report.render());
    std::process::exit(report.exit_code());
}
