//! The worklet's callback asks for no memory and frees none.
//!
//! `runecraft-rt`'s guarded allocator does not build for the browser, so this runs the same exported functions
//! natively, in the order `worklet.js` calls them, and counts there. No test harness: nothing else may be running.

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
    print!("{}", report.render());
    std::process::exit(report.exit_code());
}
