//! The exported calls do what they say, in the order a page and its worklet make them, and ask for no memory.
//!
//! `runecraft-rt`'s guarded allocator does not build for the browser, so this runs the same exported functions
//! natively and counts there. No test harness: nothing else may be running. One instance stands for both the
//! worklet's and the page's.

use blueprint_testkit::{AllocWatch, Outcome, Report, check_identical};
use demo_tape_web as web;

#[global_allocator]
static GUARD: runecraft_rt::alloc_guard::GuardedAlloc = runecraft_rt::alloc_guard::GuardedAlloc;

const QUANTUM: usize = 128;

fn said(good: bool, text: String) -> Outcome {
    if good { Ok(text) } else { Err(text) }
}

/// A sound of which every sample is another whole step of a 24-bit file, and none is silent.
fn file(frames: usize, seed: u32) -> Vec<f32> {
    let mut state = seed;
    (0..frames)
        .map(|_| {
            state = state.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            let step = (state >> 10) as i32 - (1 << 21);
            (if step == 0 { 1 } else { step }) as f32 / 8_388_608.0
        })
        .collect()
}

/// The worklet: the frame of its next call, what comes in and from which frame, and the calls without an input.
struct Worklet {
    now: u64,
    sound: Vec<f32>,
    at: u64,
    absent: (u64, u64),
    /// Beats that were told: the step and the frame.
    lights: Vec<(i32, u64)>,
}

impl Worklet {
    fn start(rate: u32) -> Option<Worklet> {
        web::start(rate).then_some(Worklet {
            now: 0,
            sound: Vec::new(),
            at: 0,
            absent: (0, 0),
            lights: Vec::with_capacity(4096),
        })
    }

    fn call(&mut self) {
        if !(self.absent.0..self.absent.1).contains(&self.now) {
            let mut block = [0.0; QUANTUM];
            for (i, sample) in block.iter_mut().enumerate() {
                let frame = (self.now + i as u64).checked_sub(self.at);
                *sample = frame
                    .and_then(|f| self.sound.get(f as usize))
                    .copied()
                    .unwrap_or(0.0);
            }
            web::feed(&block);
        }
        web::render(QUANTUM);
        self.now += QUANTUM as u64;
        // A call has one beat at most. Eight would be an engine that never stops telling.
        let mut told = 0;
        while told < 8 && web::next_light() {
            told += 1;
            if self.lights.len() < self.lights.capacity() {
                self.lights
                    .push((web::light_step(), web::light_frame() as u64));
            }
        }
    }

    fn run_to(&mut self, frame: u64) {
        while self.now < frame {
            self.call();
        }
    }

    /// Record `sound` into `slot` so that it arrives `late` frames after the downbeat, and take the samples as they
    /// come, as a page does. Returns what the page has at the end.
    fn record(&mut self, slot: usize, late: u32, sound: Vec<f32>) -> Option<Vec<f32>> {
        if !web::record(slot, late) {
            return None;
        }
        (self.sound, self.at) = (sound, web::downbeat() as u64 + u64::from(late));
        let mut drawn = vec![0.0; web::frames()];
        let mut calls = 0;
        while web::slot() == slot as i32 && calls < 200_000 {
            self.call();
            calls += 1;
            if calls % 12 == 0 || web::state() == 3 {
                let (at, fresh) = web::fresh_samples();
                drawn.get_mut(at..at + fresh.len())?.copy_from_slice(&fresh);
            }
        }
        Some(drawn)
    }
}

/// Run to `frame` and say on which frame the first sound came out, if one did.
fn first_sound(worklet: &mut Worklet, frame: u64) -> Option<u64> {
    let mut first = None;
    while worklet.now < frame {
        worklet.call();
        let sounds = web::heard(0, QUANTUM).iter().position(|x| *x != 0.0);
        first = first.or(sounds.map(|at| worklet.now - QUANTUM as u64 + at as u64));
    }
    first
}

/// A new tempo makes the player and the tape anew, and they count their frames from there. The page's count goes on.
/// After `rendered` frames and two new tempos in a row: play, stop, another tempo, record. Every frame that the page
/// is told must be on the page's count.
fn after_a_new_tempo(rendered: u64) -> Outcome {
    // At 48 kHz these tempos have whole frames to a beat: 24 000 at 120, 19 200 at 150, 28 800 at 100.
    let mut worklet = Worklet::start(48_000).ok_or("the engine did not start")?;
    // The mix is kept from engine to engine, so the beat is heard after each new tempo too.
    if !web::mix(-1, 0.0, 0.0, 0.0) {
        return Err(web::said());
    }
    worklet.run_to(rendered);
    if !(web::tempo(120.0) && web::tempo(150.0) && web::frames() == 16 * 19_200) {
        return Err(format!("two tempos in a row: {}", web::said()));
    }
    worklet.run_to(rendered + 1_280);

    // Play: it begins with the next call, and the beats are told with the frames they begin on.
    let began = worklet.now;
    if !web::play() {
        return Err(format!("play: {}", web::said()));
    }
    let sound = first_sound(&mut worklet, began + 19_200 + 12_800);
    let playing = (web::state(), web::beat(), web::place());
    let into = (worklet.now - 1 - began) as f64 / (16.0 * 19_200.0);
    if worklet.lights != [(0, began), (1, began + 19_200)]
        || !sound.is_some_and(|at| at - began <= 48)
        || playing != (3, 1, into)
    {
        return Err(format!(
            "play at {began}: the beats told are {:?}, the first sound is at {sound:?}, and it says {playing:?}",
            worklet.lights
        ));
    }

    // Stop: it says so once, when the fade of ten milliseconds is over. Until then a new tempo is refused.
    let stopped = worklet.now;
    let refused = web::stop() && !web::tempo(100.0);
    worklet.run_to(stopped + 1_280);
    let rests = worklet.lights.last() == Some(&(-1, stopped + 511));
    if !(refused && rests && web::tempo(100.0)) {
        return Err(format!(
            "stop at {stopped} and a new tempo: {:?}, {}",
            worklet.lights.last(),
            web::said()
        ));
    }
    worklet.lights.clear();

    // Record: the count-in begins ten milliseconds after the call, and the downbeat is one bar later.
    let (called, bar) = (worklet.now, 4 * 28_800);
    let file = file(4 * bar as usize, 77);
    if !web::record(0, 0) {
        return Err(format!("record: {}", web::said()));
    }
    let downbeat = web::downbeat() as u64;
    (worklet.sound, worklet.at) = (file.clone(), downbeat);
    let before = (web::state(), web::slot());
    let sound = first_sound(&mut worklet, downbeat - 96);
    let counting = (web::state(), web::beat(), web::place());
    let into = (worklet.now - 1 - (downbeat - bar)) as f64 / bar as f64;
    worklet.run_to(downbeat + 2 * 28_800 + 32);
    let (at, fresh) = web::fresh_samples();
    let taken = (worklet.now - downbeat) as usize;
    let records = (web::state(), web::beat(), web::lost(), web::slot());
    let beats: Vec<(i32, u64)> = (0..4)
        .map(|k| (k as i32, downbeat - bar + k * 28_800))
        .chain((0..3).map(|k| (k as i32, downbeat + k * 28_800)))
        .collect();
    if downbeat != called + 480 + bar
        || !sound.is_some_and(|at| at >= downbeat - bar && at - (downbeat - bar) <= 48)
        || before != (1, 0)
        || counting != (1, 3, into)
        || records != (2, 2, 0.0, 0)
        || worklet.lights != beats
        || (at, fresh.len()) != (0, taken)
        || fresh[..] != file[..taken]
    {
        return Err(format!(
            "record at {called}: the downbeat is said at {downbeat}, the first sound is at {sound:?}; before it \
             {before:?}, in the count-in {counting:?}, then {records:?}; {} frames of the take from {at}; the beats \
             told are {:?}",
            fresh.len(),
            worklet.lights
        ));
    }
    Ok(format!(
        "after {rendered} frames: the count-in sounds {} frames after the call, the downbeat is on {downbeat}",
        sound.unwrap_or(0) - called
    ))
}

/// One side of the file that Save gives.
fn saved(bits: u32) -> Result<Vec<f32>, String> {
    let length = web::save(bits);
    let bytes = web::saved_file();
    if length == 0 || length != bytes.len() {
        return Err(format!("save gave {length} bytes: {}", web::said()));
    }
    let decoded = scriptorium_codec::decode(&bytes, 2).map_err(|error| format!("{error:?}"))?;
    let (left, right) = decoded.samples.split_at(decoded.frames);
    if decoded.channels != 2 || left != right {
        return Err("the two sides of the file differ".into());
    }
    Ok(left.to_vec())
}

fn main() {
    let mut report = Report::new();
    let early = [
        web::play(),
        web::stop(),
        web::record(0, 0),
        web::mix(-1, 0.0, 0.0, 0.0),
        web::take_clear(0),
    ];
    report.check(
        "before the engine has started, its calls are refused in words",
        said(
            early == [false; 5] && web::said() == "the engine has not started",
            web::said(),
        ),
    );
    let wild = [web::tempo(500.0), web::tempo(f32::NAN)];
    report.check(
        "before the engine has started, a tempo that cannot be is refused too",
        said(
            wild == [false; 2] && web::said() == "the tempo goes from 60 to 160 beats a minute",
            web::said(),
        ),
    );
    let about = "{\"bars\":4,\"beats\":4,\"countIn\":1,\"tempo\":[60,160,96],\"takes\":3,\
                 \"level\":[-48,6,0],\"pan\":[-1,1,0],\"beat\":[-48,6,0]}";
    report.check(
        "about says what the page was promised",
        said(web::about_text() == about, web::about_text()),
    );

    // The test that matters: a file goes in on the downbeat plus `late` and comes out of Save with the beat at its
    // lowest, at two sample rates.
    for rate in [44_100u32, 48_000] {
        let Some(mut worklet) = Worklet::start(rate) else {
            report.check(format!("{rate} Hz"), Err("the engine did not start".into()));
            continue;
        };
        let frames = web::frames();
        let (rise, fade) = (rate as usize * 3 / 1000, rate as usize / 100);
        report.check(
            format!("{rate} Hz: the four bars at 96 beats a minute"),
            said(frames == rate as usize * 10, format!("{frames} frames")),
        );
        for late in [0u32, 1, 127, 128, 5_000] {
            let name = format!("{rate} Hz, late by {late}");
            let file = file(frames, rate + late);
            let mixed = web::mix(0, 0.0, 0.0, -48.0);
            let before = worklet.now;
            let Some(drawn) = worklet.record(0, late, file.clone()) else {
                report.check(name, Err(format!("record was refused: {}", web::said())));
                continue;
            };
            let downbeat = web::downbeat() as u64;
            let bar = frames as u64 / 4;
            let outcome = check_identical(&drawn, &file).and_then(|same| {
                // The count-in begins ten milliseconds after the call, and the take is over with its last frame.
                let over = (downbeat + u64::from(late) + frames as u64).div_ceil(128) * 128;
                if !mixed
                    || downbeat != before + fade as u64 + bar
                    || worklet.now != over
                    || web::lost() != 0.0
                {
                    return Err(format!(
                        "the downbeat on {downbeat}, over on {}, {} lost",
                        worklet.now,
                        web::lost()
                    ));
                }
                Ok(format!(
                    "the samples the page took as they came are the file, {same}"
                ))
            });
            report.check(format!("{name}: the take"), outcome);
            let outcome = saved(24).and_then(|heard| {
                check_identical(&heard[rise..frames - fade], &file[rise..frames - fade])?;
                // In the fades a sample is less than the file's, and never more.
                let softer =
                    |at: usize| heard[at].abs() <= file[at].abs() && heard[at] * file[at] >= 0.0;
                if heard.len() != frames || !(0..rise).chain(frames - fade..frames).all(softer) {
                    return Err("the fades at the file's ends are not fades".into());
                }
                Ok("from 3 ms on and up to the last 10, Save gives the file frame by frame".into())
            });
            report.check(format!("{name}: saved with 24 bits"), outcome);
            if !web::take_clear(0) {
                report.check(format!("{name}: cleared"), Err(web::said()));
            }
        }
    }

    // Three calls without an input, at 120 beats a minute, where the downbeat is the first frame of a call.
    let mut worklet = Worklet::start(48_000).unwrap_or_else(|| std::process::exit(2));
    let slow = web::tempo(120.0);
    let frames = web::frames();
    let sound = file(frames, 9);
    // The fade before the count-in is 480 frames: begin where the downbeat falls on a call.
    worklet.run_to(32 * 128);
    let recording = web::record(1, 0);
    let downbeat = web::downbeat() as u64;
    (worklet.sound, worklet.at) = (sound.clone(), downbeat);
    let gone = (downbeat.div_ceil(128) + 1_000) * 128;
    worklet.absent = (gone, gone + 3 * 128);
    worklet.run_to(gone + 2 * 128);
    let meanwhile = web::lost();
    let Some(mut drawn) = (web::slot() == 1).then(|| vec![0.0; frames]) else {
        std::process::exit(2);
    };
    while web::slot() == 1 && worklet.now < downbeat + 2 * frames as u64 {
        worklet.call();
        let (at, fresh) = web::fresh_samples();
        drawn[at..at + fresh.len()].copy_from_slice(&fresh);
    }
    let hole = (gone - downbeat) as usize;
    let mut holed = sound.clone();
    holed[hole..hole + 384].fill(0.0);
    let outcome = check_identical(&drawn, &holed).and_then(|same| {
        if !slow || !recording || frames != 384_000 || (meanwhile, web::lost()) != (256.0, 384.0) {
            return Err(format!(
                "{meanwhile} lost meanwhile, {} at the end",
                web::lost()
            ));
        }
        Ok(format!(
            "exactly 384 frames of silence, everything after them in place, {same}"
        ))
    });
    report.check("three calls without an input", outcome);

    // The lights: every quarter note once, on the frame it begins on, and the reports between.
    worklet.lights.clear();
    let played = web::mix(1, 0.0, 0.0, 0.0) && web::play();
    // It was playing: what played fades out over 480 frames first.
    let from = worklet.now + 480;
    worklet.run_to(from + frames as u64 + 3 * 24_000 + 128);
    let places = (web::state(), web::beat(), web::place());
    // The last frame rendered is this far into the second round.
    let into = worklet.now - 1 - from - frames as u64;
    let expected: Vec<(i32, u64)> = (0..20)
        .map(|k| ((k % 16) as i32, from + k * 24_000))
        .collect();
    report.check(
        "play: every beat is told once, with the frame it begins on",
        said(
            played && worklet.lights == expected,
            format!(
                "{} beats, the last {:?}",
                worklet.lights.len(),
                worklet.lights.last()
            ),
        ),
    );
    report.check(
        "play: the reports say where it is",
        said(
            places.0 == 3 && places.1 == 3 && (places.2 - into as f64 / 384_000.0).abs() < 1e-9,
            format!("{places:?}"),
        ),
    );
    let refused = [
        web::tempo(100.0),
        web::record(1, 0),
        web::take_room(1, 10).is_null(),
    ];
    let words = web::said();
    report.check(
        "while it plays: a tempo, and a recording or a take into a full slot, are refused",
        said(
            refused == [false, false, true] && words == "that take is there: clear it first",
            words,
        ),
    );
    worklet.lights.clear();
    let stopped = web::stop();
    let still = (web::state(), web::tempo(100.0), web::said());
    worklet.run_to(worklet.now + 3 * 128);
    let fading = (web::state(), worklet.lights.len());
    worklet.run_to(worklet.now + 128);
    let rests = web::state() == 0;
    worklet.run_to(worklet.now + 128);
    let silent = web::heard(0, 128).iter().all(|x| *x == 0.0);
    report.check(
        "stop: it plays until the fade is over, then says once that it stands still",
        said(
            stopped
                && still.0 == 3
                && !still.1
                && fading == (3, 0)
                && rests
                && silent
                && worklet.lights.len() == 1
                && worklet.lights[0].0 == -1,
            format!("{still:?}, {fading:?}, then {:?}", worklet.lights),
        ),
    );
    let with_take = (web::tempo(100.0), web::said());
    report.check(
        "a tempo is refused while there is a take",
        said(
            !with_take.0 && with_take.1 == "there is a take: at another tempo it would not fit",
            with_take.1,
        ),
    );

    // The page's side: a take it kept goes back in, the melody, and a file of 16 bits.
    let cleared = web::take_clear(1) && web::tempo(100.0) && web::frames() == 460_800;
    let made = web::melody();
    let melody = web::melody_sound();
    let put = web::put(2, &melody) && web::mix(2, 0.0, 0.0, -48.0);
    let outcome = saved(16).and_then(|heard| {
        let near = heard
            .iter()
            .zip(&melody)
            .skip(144)
            .take(460_800 - 144 - 480);
        let worst = near.map(|(a, b)| (a - b).abs()).fold(0.0f32, f32::max);
        if !cleared || !put || made != 460_800 || worst > 1.0 / 32_768.0 {
            return Err(format!(
                "the melody has {made} frames, and the file is off by {worst}"
            ));
        }
        Ok(format!(
            "the melody comes out of a 16-bit file within one step ({worst:.6})"
        ))
    });
    report.check(
        "the page's side: a new tempo, the melody as a take, saved with 16 bits",
        outcome,
    );
    let bad = [
        web::save(8) == 0,
        web::take_room(0, 460_801).is_null(),
        !web::take_set(0),
        !web::mix(3, 0.0, 0.0, 0.0),
        web::take_room(3, 10).is_null(),
    ];
    report.check(
        "what cannot be is refused",
        said(bad == [true; 5], web::said()),
    );
    // Room asked for one take is not room for another. Both slots are free, so only that can refuse it.
    let free = web::take_clear(0) && !web::take_room(0, 10).is_null();
    let other = !web::take_room(1, 10).is_null() && !web::take_set(0);
    let words = web::said();
    // And nothing was set: the slot is still free.
    let still = !web::take_room(0, 10).is_null();
    report.check(
        "room that was asked for one take is not taken for another",
        said(
            free && other && still && words == "ask for the take's room first",
            words,
        ),
    );
    // A take set 20 ms later and one set 20 ms earlier, as a page does for a take that is there: it gives the
    // samples as they were recorded and says by how much. In the file each lies 960 frames from where it came in.
    let (sound, frames, by) = (file(460_800, 5), 460_800, 960);
    let (rise, fade) = (144, 480);
    let set = web::put_at(0, &sound, 960) && web::mix(0, 0.0, 0.0, -48.0);
    let outcome = saved(24).and_then(|heard| {
        let same = check_identical(
            &heard[by + rise..frames - fade],
            &sound[rise..frames - by - fade],
        )?;
        let softer = |at: usize| heard[by + at].abs() <= sound[at].abs();
        if !set || heard[..by].iter().any(|x| *x != 0.0) || !(0..rise).all(softer) {
            return Err(format!(
                "it was not set, or does not begin as said: {}",
                web::said()
            ));
        }
        Ok(format!("960 frames of silence, then the sound: {same}"))
    });
    report.check(
        "a take set 20 ms later lies 960 frames later in the file",
        outcome,
    );
    let set = web::put_at(1, &sound, -960) && web::mix(1, 0.0, 0.0, -48.0);
    let outcome = saved(24).and_then(|heard| {
        let same = check_identical(
            &heard[rise..frames - by - fade],
            &sound[by + rise..frames - fade],
        )?;
        if !set || heard[frames - by..].iter().any(|x| *x != 0.0) {
            return Err(format!(
                "it was not set, or its end is not silent: {}",
                web::said()
            ));
        }
        Ok(format!("the sound from frame 960 on, then silence: {same}"))
    });
    report.check(
        "a take set 20 ms earlier lies 960 frames earlier in the file",
        outcome,
    );
    let emptied = web::take_clear(0) && web::take_clear(1);
    report.check("and both are cleared again", said(emptied, web::said()));
    // Room asked for one take is not room for another, moved or not. Both slots are free, so only that refuses it.
    let asked = !web::take_room(0, 10).is_null();
    let refused = !web::take_set_at(1, 5);
    let words = web::said();
    let still = !web::take_room(1, 10).is_null();
    report.check(
        "a take set later needs room that was asked for it, like any other",
        said(
            asked && refused && still && words == "ask for the take's room first",
            words,
        ),
    );

    for rendered in [0, 12_800, 48_000, 240_000] {
        report.check(
            "a new tempo, then play, stop and record, all on the page's count of frames",
            after_a_new_tempo(rendered),
        );
    }

    // A session through the calls, with nothing asking for memory.
    let mut worklet = Worklet::start(48_000).unwrap_or_else(|| std::process::exit(2));
    web::tempo(160.0);
    let frames = web::frames();
    let sound = file(frames, 21);
    web::put(2, &sound[..frames / 2]);
    worklet.run_to(64 * 128);
    worklet.sound = sound;
    worklet.lights = Vec::new();
    let watch = AllocWatch::start();
    let mut good = true;
    for slot in [0, 1] {
        good &= web::record(slot, 300) && web::mix(slot as i32, -3.0, 0.5, -6.0);
        worklet.at = web::downbeat() as u64 + 300;
        let mut calls = 0u32;
        while web::slot() == slot as i32 && calls < 100_000 {
            worklet.call();
            calls += 1;
            if calls.is_multiple_of(12) {
                web::fresh();
                good &= web::fresh_frames() > 0 || web::state() == 1;
                let _ = (web::place(), web::beat(), web::peak(), web::lost());
                good &= web::mix(slot as i32, -(calls as f32 / 100.0 % 40.0), 0.0, -6.0);
            }
        }
        web::fresh();
    }
    good &= web::take_clear(2) && web::record(2, 0);
    worklet.run_to(worklet.now + frames as u64 / 2);
    good &= web::stop() && web::take_clear(0) && web::play();
    worklet.run_to(worklet.now + frames as u64 / 2);
    good &= web::stop();
    worklet.run_to(worklet.now + 20 * 128);
    let outcome = watch.check_none();
    report.check(
        "no memory is asked for in a session of three takes, on either side",
        outcome,
    );
    report.check(
        "and it was a session",
        said(
            good && web::state() == 0 && web::slot() == 2,
            format!("every call was taken: {good}"),
        ),
    );

    print!("{}", report.render());
    std::process::exit(report.exit_code());
}
