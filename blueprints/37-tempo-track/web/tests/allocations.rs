//! The worklet's callback allocates nothing, and the calls of the audio thread do what they say.
//!
//! `runecraft-rt`'s guarded allocator does not build for the browser, so this runs the same exported functions
//! natively, in the order a worklet calls them, and counts there. No test harness: nothing else may be running.

use blueprint_testkit::{AllocWatch, Outcome, Report};
use tempo_track_web as web;

#[global_allocator]
static GUARD: runecraft_rt::alloc_guard::GuardedAlloc = runecraft_rt::alloc_guard::GuardedAlloc;

/// The engine's sample rate here, and a beat of a plan in its ticks.
const RATE: u32 = 48_000;
const BEAT: f64 = 480.0;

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
    let early = [web::play(), web::stop(), web::levels(1.0, 1.0)];
    report.check(
        "before the engine has started, the calls of the audio thread are refused in words",
        said(
            early == [false; 3] && web::said() == "the engine has not started",
            web::said(),
        ),
    );

    // One tempo, 120 beats a minute: a beat is 24,000 frames.
    let started = web::start(RATE) && web::give(&[0.0, 120.0, 0.0]) && web::play();
    render(1);
    let begun = (web::light_step(), web::place(), web::tempo());
    let first = web::light_frame();
    report.check(
        "the engine starts, takes a plan and plays from the beginning",
        said(
            started && begun == (0, 0.0, 120.0),
            format!("reading {} at place {}, {} bpm", begun.0, begun.1, begun.2),
        ),
    );
    render(200);
    // 201 blocks at 48 kHz and 120 beats a minute are 1.07 beats, less the moment before Play is heard, and the last
    // reading is up to a thirtieth of a second old.
    let beat = web::place() * 32.0;
    report.check(
        "the playhead is where the tempo puts it",
        said((0.98..1.07).contains(&beat), format!("beat {beat:.3}")),
    );
    let by_frames = (web::light_frame() - first) / 24_000.0;
    report.check(
        "the first reading is the frame on which the song begins",
        said(
            (beat - by_frames).abs() < 1e-4,
            format!("beat {beat:.5} by the place, {by_frames:.5} by the frames since"),
        ),
    );

    let ours = web::example_numbers();
    let given = web::give(&ours);
    render(1);
    let refused = !web::give(&[0.0, 150.0, 0.0]);
    let why = web::said();
    render(40);
    report.check(
        "a plan given while it plays is taken, and one that cannot be is refused and changes nothing",
        said(
            given && web::tempo() == 92.0 && refused && why == "a tempo is from 70 to 140 beats a minute",
            format!("{} bpm after it; \"{why}\"", web::tempo()),
        ),
    );

    // A loop of its own: two seconds of a tone, four beats at 120. One at another sample rate is refused.
    let tone: Vec<f32> = (0..2 * RATE)
        .map(|n| 0.25 * (n as f32 * 0.05).sin())
        .collect();
    let taken = web::give_loop(RATE, &[&tone]);
    let other = !web::give_loop(44_100, &[&tone[..88_200]]);
    let why = web::said();
    render(40);
    report.check(
        "a loop is taken while it plays, and one at another sample rate is refused in words",
        said(
            taken && other && why == "the loop is at 44100 Hz and the device at 48000 Hz",
            format!("\"{why}\""),
        ),
    );

    // A minute of a line with ramps and jumps, the levels moved now and then.
    let line = [
        [0.0, 76.0, 1.0],
        [8.0 * BEAT, 139.0, 0.0],
        [12.0 * BEAT, 88.0, 0.0],
        [16.0 * BEAT, 88.0, 1.0],
        [24.0 * BEAT, 132.0, 0.0],
    ];
    let lined = web::give(line.as_flattened()) && web::loop_own() && web::play();
    let run = |blocks: u32| {
        let mut readings = 0;
        for block in 0..blocks {
            match block % 400 {
                100 => drop(web::levels(0.5, 1.5)),
                300 => drop(web::levels(1.0, 1.0)),
                _ => {}
            }
            readings += render(1);
            std::hint::black_box((web::place(), web::tempo(), web::off(), web::light_frame()));
        }
        readings
    };
    run(400);
    let watch = AllocWatch::start();
    let readings = run(22_500);
    report.check("a minute in blocks of 128 frames", watch.check_none());
    // Thirty times a second at most, on a whole block.
    let text = format!(
        "the playhead was read {readings} times, {} events came late, and the loop is {:.3} ms from its place",
        web::trouble(),
        web::off()
    );
    report.check(
        "it was playing, and the loop kept its place",
        said(
            lined
                && (1_700..=1_810).contains(&readings)
                && web::trouble() == 0.0
                && web::off().abs() < 6.0,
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
    print!("{}", report.render());
    std::process::exit(report.exit_code());
}
