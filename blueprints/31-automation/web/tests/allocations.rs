//! The worklet's callback allocates nothing, and the calls of the audio thread do what they say.
//!
//! `runecraft-rt`'s guarded allocator does not build for the browser, so this runs the same exported functions
//! natively, in the order a worklet calls them, and counts there. No test harness: nothing else may be running.

use automation_web as web;
use blueprint_testkit::{AllocWatch, Outcome, Report};

#[global_allocator]
static GUARD: runecraft_rt::alloc_guard::GuardedAlloc = runecraft_rt::alloc_guard::GuardedAlloc;

const LEVEL: usize = 0;
const PAN: usize = 2;
const ECHO: usize = 3;
const PARAMETERS: usize = 4;

fn said(good: bool, text: String) -> Outcome {
    if good { Ok(text) } else { Err(text) }
}

/// Render blocks of 128 frames, as a worklet does. Returns how many readings of the playhead there were.
fn render(blocks: u32) -> u32 {
    let mut readings = 0;
    for _ in 0..blocks {
        web::render(128);
        // A block has one reading at most. Eight would be an engine that never stops telling.
        let most = readings + 8;
        while readings < most && web::next_light() {
            readings += 1;
        }
    }
    readings
}

fn main() {
    let mut report = Report::new();
    let early = [
        web::play(),
        web::stop(),
        web::hold(LEVEL, 0.0),
        web::let_go(LEVEL),
    ];
    report.check(
        "before the engine has started, the calls of the audio thread are refused in words",
        said(
            early == [false; 4] && web::said() == "the engine has not started",
            web::said(),
        ),
    );

    // The curves it comes with, but none for the echo.
    let ours = web::example_numbers();
    let mut plan = ours.clone();
    plan.truncate(plan.len() - 7);
    plan.push(0.0);
    let started = web::start(48_000) && web::give(&plan) && web::play();
    render(1);
    let begun = (web::light_step(), web::place());
    let first = web::light_frame();
    report.check(
        "the engine starts, takes a plan and plays from the beginning",
        said(
            started && begun == (0, 0.0),
            format!("reading {} at place {}", begun.0, begun.1),
        ),
    );

    let took = web::hold(ECHO, 0.4);
    render(100);
    let holding = (web::held(ECHO), web::value(ECHO), web::held(PAN));
    let let_go = web::let_go(ECHO);
    render(100);
    let after = (web::held(ECHO), web::value(ECHO));
    report.check(
        "a hand holds a parameter, and one with no curve is at its start again when the hand lets go",
        said(
            took && let_go && holding == (1, 0.4, 0) && after == (0, 0.0),
            format!("held {holding:?}, then {after:?}"),
        ),
    );
    // 201 blocks at 48 kHz and 120 beats a minute are 1.07 beats, less the hundredth of a second before Play is
    // heard, and the last reading is up to a thirtieth of a second old.
    let beat = web::place() * 16.0;
    report.check(
        "the playhead is where the tempo puts it",
        said((0.98..1.06).contains(&beat), format!("beat {beat:.3}")),
    );
    // A beat is 24,000 frames. The first reading was the loop's first frame, so every later one counts from it.
    let by_frames = (web::light_frame() - first) / 24_000.0;
    report.check(
        "the first reading is the frame on which the loop begins",
        said(
            (beat - by_frames).abs() < 1e-4,
            format!("beat {beat:.5} by the place, {by_frames:.5} by the frames since"),
        ),
    );

    let given = web::give(&ours);
    render(1);
    let follows = web::value(ECHO);
    let refused = !web::give(&[120.0, 1.0, 0.0, -6.0, 2.0, 0.0, 0.0, 0.0]);
    let why = web::said();
    render(1);
    report.check(
        "a plan given while it plays is taken, and one that cannot be is refused and changes nothing",
        said(
            given && follows == 0.0 && refused && why == "the level has straight lines and steps" && web::value(ECHO) == 0.0,
            format!("the echo follows its curve at {follows}; \"{why}\""),
        ),
    );

    // A minute of the curves it comes with, and a hand on each parameter in turn.
    let run = |blocks: u32| {
        let mut readings = 0;
        for block in 0..blocks {
            let parameter = (block / 400) as usize % PARAMETERS;
            match block % 400 {
                50 | 100 | 150 => drop(web::hold(parameter, 0.3)),
                250 => drop(web::let_go(parameter)),
                _ => {}
            }
            readings += render(1);
            std::hint::black_box((
                web::place(),
                web::value(parameter),
                web::held(parameter),
                web::light_frame(),
            ));
        }
        readings
    };
    run(400);
    let watch = AllocWatch::start();
    let readings = run(22_500);
    report.check("a minute in blocks of 128 frames", watch.check_none());
    // Thirty times a second at most, on a whole block.
    let text = format!(
        "the playhead was read {readings} times, and {} events came late",
        web::trouble()
    );
    report.check(
        "it was playing",
        said(
            (1_700..=1_810).contains(&readings) && web::trouble() == 0.0,
            text,
        ),
    );

    let stopped = web::stop();
    let last = render(40);
    let stands = (web::light_step(), web::place());
    report.check(
        "after Stop there is one more reading, and the playhead stays where it stopped",
        said(
            stopped && last == 1 && stands.0 == -1 && stands.1 > 0.0 && render(40) == 0,
            format!("{last} reading, step {} at place {:.3}", stands.0, stands.1),
        ),
    );
    let moved =
        web::hold(PAN, -1.0) && render(1) == 0 && web::held(PAN) == 1 && web::value(PAN) == -1.0;
    let back = web::let_go(PAN) && render(1) == 0 && web::held(PAN) == 0 && web::light_step() == -1;
    report.check(
        "a hand is taken while it stands still too",
        said(moved && back, format!("{moved}, {back}")),
    );
    print!("{}", report.render());
    std::process::exit(report.exit_code());
}
