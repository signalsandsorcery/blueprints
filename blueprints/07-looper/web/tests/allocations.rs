//! The worklet's callback asks for no memory and frees none.
//!
//! `runecraft-rt`'s guarded allocator does not build for the browser, so this runs the same exported functions
//! natively, in the order `worklet.js` calls them, and counts there. No test harness: nothing else may be running.

use std::time::Instant;

use blueprint_testkit::{AllocWatch, Report, as_callback, check_zero};
use looper_web as web;

#[global_allocator]
static GUARD: runecraft_rt::alloc_guard::GuardedAlloc = runecraft_rt::alloc_guard::GuardedAlloc;

fn main() {
    let mut report = Report::new();
    let ready = web::start(48_000) && web::tempo(120.0) && web::press(2, 1);
    report.check(
        "the engine starts and Record is pressed",
        ready.then(|| "ready".into()).ok_or("refused".into()),
    );
    let (mut asked, mut layers, mut rounds, mut refused, mut drawn) = (0, 0, 0, 0u64, 0);
    for block in 0..22_500u32 {
        // The page's messages come between two callbacks, and may ask for memory: the tapes are made there.
        if block % 60 == 0 {
            refused += u64::from(!web::down(
                block as usize / 60 % 4,
                block,
                block as usize / 60 % 8,
                0.8,
            ));
        }
        if block % 60 == 40 {
            refused += u64::from(!web::up(block as usize / 60 % 4, block - 40));
        }
        if block % 1_000 == 999 {
            let kinds = [2, 2, 2, 3, 4, 2, 2, 3, 5];
            refused += u64::from(!web::press(
                kinds[block as usize / 1_000 % 9],
                1 << (block / 1_000 % 3),
            ));
            refused += u64::from(!web::level(0, 0.5) || !web::mute(1, block % 2_000 == 999));
        }
        let watch = AllocWatch::start();
        as_callback(|| {
            web::render(128);
            while web::next_light() {
                layers += i32::from(web::what() == 4);
                rounds += i32::from(web::what() == 5);
            }
            if web::layer() < 0 && !web::picture(0).is_null() {
                drawn += 1;
            }
        });
        asked += watch.allocations();
    }
    let watched = AllocWatch::installed()
        .then_some(())
        .ok_or("not watched".to_owned());
    report.check(
        "a minute in blocks of 128 frames",
        watched.and_then(|()| check_zero("allocations", asked)),
    );
    let text = format!(
        "{layers} layers, {rounds} rounds, {drawn} pictures, {refused} refused, {} lost",
        web::lost()
    );
    let good = layers >= 8 && rounds > 30 && refused == 0 && web::lost() == 0.0;
    report.check("it was playing", if good { Ok(text) } else { Err(text) });
    if let Err(error) = a_copy(&mut report) {
        report.check("copying the longest layer", Err(error));
    }
    print!("{}", report.render());
    std::process::exit(report.exit_code());
}

/// The slowest tempo of the page, which makes the longest layer.
const SLOWEST: f64 = 60.0;
/// The time in which a browser wants 128 frames at 48 000 Hz, in microseconds.
const BLOCK_US: f64 = 128e6 / 48_000.0;

/// The page copies a layer for a file: a piece between two callbacks, as its messages come. Here is the longest layer that
/// there can be, over three others that play. The callback must not ask for memory meanwhile, and not take longer.
fn a_copy(report: &mut Report) -> Result<(), String> {
    let good = |taken: bool| taken.then_some(()).ok_or("refused".to_owned());
    good(web::start(48_000) && web::tempo(SLOWEST))?;
    let block = || {
        let watch = AllocWatch::start();
        let from = Instant::now();
        as_callback(|| web::render(128));
        let us = from.elapsed().as_secs_f64() * 1e6;
        while web::next_light() {}
        (watch.allocations(), us)
    };
    // Four layers of four bars, each with a note on it.
    let bar = (4.0 * 60.0 / SLOWEST * 48_000.0 / 128.0) as usize;
    for layer in 0..4 {
        good(web::press(2, 4))?;
        for n in 0..6 * bar {
            if n % bar == bar / 2 {
                good(web::down(layer, n as u32, layer, 0.8))?;
            }
            if n % bar == bar / 2 + 100 {
                good(web::up(layer, (n - 100) as u32))?;
            }
            block();
        }
    }
    let frames = web::tape_frames(3);
    report.check(
        "four layers of four bars at the slowest tempo go round",
        if frames > 16 * 48_000 && web::lost() == 0.0 {
            Ok(format!("{frames} frames each"))
        } else {
            Err(format!("{frames} frames, {} lost", web::lost()))
        },
    );

    // As many blocks with nothing between them as with a piece before every second one: more often than the page asks.
    let pieces = frames.div_ceil(16_384);
    let (mut asked, mut alone, mut with, mut copies) = (0, Vec::new(), Vec::new(), Vec::new());
    for _ in 0..8 * pieces {
        let (memory, us) = block();
        asked += memory;
        alone.push(us);
    }
    for layer in 0..4 {
        let (tape, mut from) = (web::tape(layer), 0);
        while from < frames {
            let watch = AllocWatch::start();
            let began = Instant::now();
            let count = web::tape_piece(layer, from);
            let us = began.elapsed().as_secs_f64() * 1e6;
            asked += watch.allocations(); // before the list of times grows, which asks for memory itself
            copies.push(us);
            if count == 0 || web::tape(layer) != tape {
                return Err(format!("layer {layer} has no piece from frame {from} on"));
            }
            from += count;
            for _ in 0..2 {
                let (memory, us) = block();
                asked += memory;
                with.push(us);
            }
        }
    }
    report.check(
        format!("copying them in {} pieces while they play", copies.len()),
        check_zero("allocations", asked),
    );
    // The middle one of many and one of the slow ones: the slowest of all is the system's, which stops any program now and then.
    let at = |times: &mut Vec<f64>, part: f64| {
        times.sort_by(f64::total_cmp);
        times[((times.len() - 1) as f64 * part) as usize]
    };
    let [alone, with, copies] =
        [&mut alone, &mut with, &mut copies].map(|times| (at(times, 0.5), at(times, 0.95)));
    let text = format!(
        "a block takes {:.0} µs and {:.0} at the 95th of 100, with copying {:.0} and {:.0}; a piece {:.0} and {:.0}; there are {BLOCK_US:.0}",
        alone.0, alone.1, with.0, with.1, copies.0, copies.1
    );
    // A piece and the block behind it together stay far inside the time of one block.
    let calm = with.0 < 1.5 * alone.0 + 10.0 && copies.0 + with.0 < BLOCK_US / 4.0;
    report.check(
        "the callback's time does not jump, and a piece is short beside it",
        if calm { Ok(text) } else { Err(text) },
    );
    Ok(())
}
