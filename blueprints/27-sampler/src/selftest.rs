//! The self-test: the whole sampler, run with no audio device, and proof of what it rendered.
//!
//! 1. **The loop**, which is what this blueprint proves and no other does: a tone whose loop was found and faded goes on for
//!    ten seconds as if it had no loop. The deliberate break is the same loop a few frames longer and with no fade: its
//!    clicks have to be noticed.
//! 2. **The keys**: each has its pitch, at any sample rate of the sound.
//! 3. **Hands**: a key that is let go falls silent, and no change makes a click.

use std::sync::Arc;

use aethergate::Offline;
use blueprint_testkit::{
    AllocWatch, Outcome, Report, check_ceiling, check_fingerprint, check_identical, check_noticed,
    check_null, check_same, check_silent, check_zero, from_db, largest_step, rms,
};

use crate::demo::{self, RATE};
use crate::engine::{self, Control};
use crate::patch::Patch;
use crate::sound::Sound;
use crate::tune;

const BLOCK: usize = 256;
/// The level of the test tone.
const LEVEL: f64 = 0.25;
/// Its frequency: 100 frames a wave at 48 kHz.
const HERTZ: f64 = 480.0;

type Scenario = fn(&mut Report) -> Result<(), String>;

/// Run every scenario and return the report.
pub fn run() -> Report {
    let scenarios: [(&str, Scenario); 8] = [
        ("the loop", the_loop),
        ("the keys", the_keys),
        ("hands", hands),
        ("the tune", the_tune),
        ("many sounds", many_sounds),
        ("block sizes", block_sizes),
        ("the demo", the_demo),
        ("allocations", allocations),
    ];
    let mut report = Report::new();
    for (name, scenario) in scenarios {
        if let Err(error) = scenario(&mut report) {
            report.check(name, Err(format!("could not run: {error}")));
        }
    }
    report
}

fn wave(n: usize, hertz: f64, rate: u32) -> f32 {
    (LEVEL * (std::f64::consts::TAU * hertz * n as f64 / f64::from(rate)).sin()) as f32
}

fn tone(rate: u32, frames: usize) -> Arc<Sound> {
    let samples: Vec<f32> = (0..frames).map(|n| wave(n, HERTZ, rate)).collect();
    let mut sound = Sound::with_room(rate, 1, frames);
    sound.push([&samples, &samples]);
    Arc::new(sound)
}

/// The engine with no device, and everything it has rendered and reported so far.
struct Rig {
    renderer: Offline,
    control: Control,
    left: Vec<f32>,
    reports: Vec<engine::Report>,
}

impl Rig {
    fn new(sound: &Arc<Sound>, patch: Patch) -> Result<Rig, String> {
        let (renderer, mut control) = engine::offline(RATE, BLOCK as u32)?;
        control.set_sound(Arc::clone(sound), patch)?;
        Ok(Rig {
            renderer,
            control,
            left: Vec::new(),
            reports: Vec::new(),
        })
    }

    fn render(&mut self, frames: usize, sizes: &[usize]) {
        let end = self.left.len() + frames;
        let mut scratch = [0.0; 2 * BLOCK];
        for size in sizes.iter().cycle() {
            let left = end - self.left.len();
            if left == 0 {
                break;
            }
            let block = &mut scratch[..2 * left.min(*size)];
            self.renderer.render(block);
            self.left
                .extend(block.as_chunks::<2>().0.iter().map(|f| f[0]));
            while let Some(report) = self.control.report() {
                self.reports.push(report);
            }
        }
    }
}

/// The largest step between neighbours is at most this many times the test tone's own.
fn check_smooth(x: &[f32], times: f64) -> Outcome {
    let own = LEVEL * std::f64::consts::TAU * HERTZ / f64::from(RATE);
    let (step, at) = largest_step(x);
    let text = format!("the largest step is {step:.5}, the tone's own {own:.5}");
    if f64::from(step) <= own * times {
        Ok(text)
    } else {
        Err(format!("{text}, at frame {at}"))
    }
}

fn the_loop(report: &mut Report) -> Result<(), String> {
    let sound = tone(RATE, 30_000);
    // Set by hand, 37 frames beside a whole wave.
    let rough = Patch {
        looping: true,
        loop_start: 10_000,
        loop_end: 20_037,
        crossfade: 0,
        ..Patch::whole(&sound)
    }
    .settled(&sound);
    let held = |patch: Patch| {
        let mut rig = Rig::new(&sound, patch)?;
        rig.control.press(60, 1.0)?;
        rig.render(10 * RATE as usize, &[BLOCK]);
        Ok::<_, String>(rig.left)
    };
    let endless: Vec<f32> = (0..10 * RATE as usize)
        .map(|n| wave(n, HERTZ, RATE))
        .collect();
    let found = Patch {
        crossfade: 2_000,
        ..rough.find_loop(&sound)
    }
    .settled(&sound);
    report.check(
        "the loop: its end was moved to a whole wave",
        check_same("end", &[found.loop_end], &[20_000]),
    );
    let out = held(found)?;
    report.check(
        "the loop: ten seconds from a third of a second, as if it had no loop",
        check_null(&out, &endless, -80.0),
    );
    report.check(
        "the loop: 37 frames too long and with no fade it clicks, and that is noticed",
        check_noticed(check_smooth(&held(rough)?, 1.05)),
    );
    let faded = Patch {
        crossfade: 2_000,
        ..rough
    }
    .settled(&sound);
    report.check(
        "the loop: at the same wrong place, but with a fade, it does not click",
        check_smooth(&held(faded)?, 1.5),
    );

    // Something with no wave to look for: 9 000 frames that come again exactly.
    let mut seed = 1u32;
    let noise: Vec<f32> = (0..30_000)
        .map(|_| {
            seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            (f64::from(seed >> 16) / 131_072.0 - 0.25) as f32
        })
        .collect();
    let mut rough = Sound::with_room(RATE, 1, noise.len());
    rough.push([&noise, &noise]);
    let patch = Patch {
        looping: true,
        loop_start: 12_000,
        loop_end: 21_000,
        crossfade: 3_000,
        ..Patch::whole(&rough)
    };
    let mut rig = Rig::new(&Arc::new(rough), patch)?;
    rig.control.press(60, 1.0)?;
    rig.render(100_000, &[BLOCK]);
    let round = |n: usize| &rig.left[21_000 + 9_000 * n..30_000 + 9_000 * n];
    let rounds = (1..8).map(|n| check_identical(round(n), round(0)));
    report.check(
        "the loop: each round is as long as it says, to the sample",
        rounds
            .collect::<Result<Vec<_>, _>>()
            .map(|all| format!("{} rounds are the first one again", all.len())),
    );
    // Where two different noises fade into each other the loudness stays.
    let (fading, plain) = (&rig.left[18_000..21_000], &rig.left[12_000..15_000]);
    let ratio = rms(fading) / rms(plain);
    let text = format!("{ratio:.3} of the level beside it");
    report.check(
        "the loop: noise is not quieter where it fades into itself",
        if (0.93..1.07).contains(&ratio) {
            Ok(text)
        } else {
            Err(text)
        },
    );
    Ok(())
}

/// The frequency of a tone, from the places where it goes up through zero.
fn pitch(x: &[f32]) -> f64 {
    let ups: Vec<f64> = x
        .windows(2)
        .enumerate()
        .filter(|(_, w)| w[0] < 0.0 && w[1] >= 0.0)
        .map(|(n, w)| n as f64 + f64::from(w[0]) / f64::from(w[0] - w[1]))
        .collect();
    match ups[..] {
        [first, .., last] => f64::from(RATE) * (ups.len() - 1) as f64 / (last - first),
        _ => 0.0,
    }
}

fn the_keys(report: &mut Report) -> Result<(), String> {
    for rate in [48_000, 44_100, 22_050] {
        let sound = tone(rate, 3 * rate as usize);
        let mut worst = 0.0f64;
        for (key, root, cents) in [
            (60, 60.0, 0.0),
            (72, 60.0, 0.0),
            (53, 60.0, 0.0),
            (67, 72.0, 0.0),
            (60, 60.0, 50.0),
        ] {
            let patch = Patch {
                root,
                cents,
                ..Patch::whole(&sound)
            };
            let mut rig = Rig::new(&sound, patch)?;
            rig.control.press(key, 1.0)?;
            rig.render(RATE as usize, &[BLOCK]);
            let steps = f64::from(key) - root + cents / 100.0;
            let wanted = HERTZ * 2f64.powf(steps / 12.0);
            let off = 1200.0 * (pitch(&rig.left[4_000..]) / wanted).log2();
            worst = worst.max(off.abs());
        }
        let text = format!("at most {worst:.3} hundredths of a half step off");
        report.check(
            format!("the keys: five notes of a sound at {rate} Hz have their pitch"),
            if worst < 0.2 { Ok(text) } else { Err(text) },
        );
    }
    Ok(())
}

fn hands(report: &mut Report) -> Result<(), String> {
    let sound = tone(RATE, RATE as usize);
    let patch = Patch {
        looping: true,
        loop_start: 20_000,
        loop_end: 40_000,
        crossfade: 1_000,
        attack_ms: 5.0,
        release_ms: 60.0,
        ..Patch::whole(&sound)
    };
    let mut rig = Rig::new(&sound, patch)?;
    let mut presses = 0;
    for n in 0..300usize {
        // One key at a time, held for longer or shorter than its fades, and sometimes again while it is down.
        rig.control.press(60, 1.0)?;
        rig.render(500 + 371 * n % 3_000, &[BLOCK]);
        if n % 3 > 0 {
            rig.control.let_go(60)?;
            rig.render(100 + 97 * n % 1_500, &[BLOCK]);
        }
        rig.control.set_patch(
            Patch {
                loop_end: 40_000 - 100 * (n % 50),
                crossfade: 40 * (n % 30),
                ..patch
            }
            .settled(&sound),
        )?;
        presses += 1;
    }
    // Two tones at once while one is faded into the next, and a fade of 5 ms of one of them.
    report.check(
        format!("hands: {presses} presses and changes make no click"),
        check_smooth(&rig.left, 3.0),
    );
    rig.control.let_go(60)?;
    let end = rig.left.len();
    rig.render(RATE as usize, &[BLOCK]);
    report.check(
        "hands: let go, it is silent, and no note hangs",
        check_silent(&rig.left, end + 9_600..rig.left.len())
            .and_then(|_| check_zero("sounding", rig.control.stats().sounding.into())),
    );
    // A quick tap while the page is busy: down and up reach the engine together, before its next block.
    let from = rig.left.len();
    rig.control.press(60, 1.0)?;
    rig.control.let_go(60)?;
    rig.render(RATE as usize, &[BLOCK]);
    let heard = rig.left[from..].iter().rposition(|x| x.abs() > 1e-3);
    let text = format!("{} frames", heard.map_or(0, |last| last + 1));
    report.check(
        "hands: a key let go at once is heard for 20 ms and its fade",
        // The fade is 60 ms long.
        if heard.is_some_and(|last| (960..3_900).contains(&last)) {
            Ok(text)
        } else {
            Err(text)
        },
    );
    for key in 40..80 {
        rig.control.press(key, 1.0)?;
    }
    let from = rig.left.len();
    rig.render(RATE as usize, &[BLOCK]);
    report.check(
        "hands: forty keys at once stay below full level",
        check_ceiling(&rig.left[from..], from_db(-2.9) as f32),
    );
    report.check(
        "hands: every note could begin",
        check_zero("refused", rig.control.stats().trouble),
    );
    Ok(())
}

fn the_tune(report: &mut Report) -> Result<(), String> {
    let (sound, patch) = demo::sound(0);
    let (events, length) = tune::events(RATE);
    let mut rig = Rig::new(&Arc::new(sound), patch)?;
    rig.control.play()?;
    rig.render(2 * length + 100, &[BLOCK]);
    let mut frames: Vec<u64> = events.iter().map(|event| event.frame as u64).collect();
    frames.dedup();
    let once = frames.len();
    let last_up = frames.last() == Some(&(length as u64));
    let again: Vec<u64> = frames.iter().map(|frame| frame + length as u64).collect();
    frames.extend(again);
    let told: Vec<u64> = rig.reports.iter().map(|r| r.frame).collect();
    // The second round's last key goes up on its last frame, which is in what was rendered.
    report.check(
        format!("the tune: {once} changes a round, each on its frame"),
        check_same("frames", &told[..told.len() - 1], &frames),
    );
    let highest = events.iter().filter(|event| event.down).count() as u64;
    report.check(
        "the tune: every note of two rounds, and the first of the third, was begun",
        if last_up && rig.control.stats().trouble == 0 {
            let first = events.iter().filter(|e| e.down && e.frame == 0).count() as u64;
            check_same(
                "notes",
                &[rig.control.stats().notes],
                &[2 * highest + first],
            )
        } else {
            Err("the tune does not end with a key that goes up".into())
        },
    );
    rig.control.stop()?;
    let end = rig.left.len();
    rig.render(RATE as usize, &[BLOCK]);
    report.check(
        "the tune: Stop lets go of everything",
        check_silent(&rig.left, end + 24_000..rig.left.len()),
    );
    let last = rig.reports.last().map(|r| (r.step, r.keys));
    report.check(
        "the tune: and says so",
        check_same("step and keys", &[last], &[Some((-1, [0; tune::HAND]))]),
    );
    Ok(())
}

fn many_sounds(report: &mut Report) -> Result<(), String> {
    let sound = tone(RATE, 4_800);
    let mut rig = Rig::new(&sound, Patch::whole(&sound))?;
    let mut most = 0;
    for _ in 0..200 {
        let next = tone(RATE, 4_800);
        let patch = Patch::whole(&next);
        rig.control.set_sound(next, patch)?;
        rig.control.press(60, 1.0)?;
        rig.render(BLOCK, &[BLOCK]);
        most = most.max(rig.control.sounds_kept());
    }
    let text = format!("at most {most} of 200 were in memory at once");
    report.check(
        "many sounds: one that nobody hears any more is let go",
        if most < 30 { Ok(text) } else { Err(text) },
    );
    Ok(())
}

fn block_sizes(report: &mut Report) -> Result<(), String> {
    let play = |sizes: &[usize]| {
        let (sound, patch) = demo::sound(1);
        let mut rig = Rig::new(&Arc::new(sound), patch)?;
        rig.control.play()?;
        rig.render(12 * RATE as usize, sizes);
        Ok::<_, String>(rig.left)
    };
    let even = play(&[BLOCK])?;
    for (label, sizes) in [("128", &[128][..]), ("ragged", &[1, 7, 255, 256, 31][..])] {
        report.check(
            format!("block sizes: {label} gives the same audio as 256"),
            check_identical(&play(sizes)?, &even),
        );
    }
    Ok(())
}

fn the_demo(report: &mut Report) -> Result<(), String> {
    let mut all = Vec::new();
    for number in 0..demo::NAMES.len() {
        all.extend_from_slice(&demo::sound(number).0.samples()[0]);
    }
    report.check(
        "the demo: fingerprint of the three sounds",
        check_fingerprint(&all, 0xe3a7_4a81_7bd4_0181),
    );
    let (sound, patch) = demo::sound(0);
    let mut rig = Rig::new(&Arc::new(sound), patch)?;
    rig.control.press(60, 1.0)?;
    rig.render(6 * RATE as usize, &[BLOCK]);
    // The level of each tenth of a second while the reed is held through several rounds of its loop.
    let levels: Vec<f64> = rig.left[RATE as usize..].chunks(4_800).map(rms).collect();
    let (least, most) = levels
        .iter()
        .fold((f64::MAX, 0.0f64), |(a, b), x| (a.min(*x), b.max(*x)));
    let text = format!("between {least:.3} and {most:.3}");
    report.check(
        "the demo: held for six seconds the reed keeps its level",
        if least > 0.8 * most {
            Ok(text)
        } else {
            Err(text)
        },
    );
    Ok(())
}

fn allocations(report: &mut Report) -> Result<(), String> {
    let (sound, patch) = demo::sound(0);
    let sound = Arc::new(sound);
    let (mut renderer, mut control) = engine::offline(RATE, BLOCK as u32)?;
    control.set_sound(Arc::clone(&sound), patch)?;
    control.play()?;
    let mut block = vec![0.0f32; 2 * BLOCK];
    let mut run = |blocks: usize| {
        let (mut refused, mut loudest) = (0, 0.0f32);
        for n in 0..blocks {
            let key = 40 + (n * 7 % 40) as u8;
            let done = match n % 6 {
                0 => control.press(key, 0.5),
                3 => control.let_go(40 + ((n - 3) * 7 % 40) as u8),
                4 => control.set_patch(Patch {
                    release_ms: (n % 400) as f64,
                    ..patch
                }),
                _ => Ok(()),
            };
            refused += usize::from(done.is_err());
            renderer.render(&mut block);
            loudest = block.iter().fold(loudest, |most, x| most.max(x.abs()));
            while control.report().is_some() {}
        }
        (refused, loudest)
    };
    run(200);
    let watch = AllocWatch::start();
    let (refused, loudest) = run(11_250);
    report.check(
        "allocations: none in a minute with the tune and a hand on the keys",
        watch.check_none(),
    );
    let text = format!("{refused} refused, the loudest sample {loudest:.2}");
    report.check(
        "allocations: and it was playing",
        if refused == 0 && loudest > 0.2 {
            Ok(text)
        } else {
            Err(text)
        },
    );
    Ok(())
}
