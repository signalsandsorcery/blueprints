//! The self-test: the whole mixer, run with no audio device, and proof of what it rendered.
//!
//! 1. **The sum.** What comes out must equal the eight tracks multiplied by their levels and added up here with plain
//!    arithmetic, to −90 dB.
//! 2. **Changed while it plays**, which is what this blueprint proves and no other does: another effect in a track's
//!    insert must not click, and must not cost the other tracks a single sample. The deliberate break leaves out the
//!    fade between the two effects.
//! 3. **Mute, solo and the faders** click nowhere, the two sends equal the same effects called by hand, and the meters
//!    show what is heard.

use std::f64::consts::FRAC_PI_4;
use std::sync::Arc;

use aethergate::Offline;
use blueprint_testkit::{
    AllocWatch, Report, check_ceiling, check_fingerprint, check_identical, check_noticed,
    check_null, check_silent, db, from_db, largest_step, peak,
};
use cantrips::compressor::Compressor;
use cantrips::delay::{DelayConfig, StereoDelay};
use cantrips::gain::{DEFAULT_GLIDE_MS, db_to_gain};
use cantrips::reverb::Reverb;

use crate::engine::{self, Control};
use crate::graph::{self, CEILING_DB, HALL, MAKE_UP_DB};
use crate::music;
use crate::settings::{Insert, OFF, Settings, Strip, TOP, TRACKS};

const RATE: u32 = 48_000;
const BLOCK: usize = 256;
const NULL_DB: f64 = -90.0;
/// The first frames are Play's fade.
const SETTLED: usize = 2_000;
/// How long an insert takes to give way to another, in frames.
const FADE_FRAMES: f32 = (RATE / engine::FADE) as f32;
/// How long a fader or a pan takes to its new place, in frames.
const GLIDE_FRAMES: f32 = RATE as f32 * DEFAULT_GLIDE_MS / 1_000.0;

type Scenario = fn(&mut Report, &Sounds) -> Result<(), String>;
type Sounds = [Arc<[f32]>];

/// Run every scenario and return the report.
pub fn run() -> Report {
    let scenarios: [(&str, Scenario); 9] = [
        ("the sum", the_sum),
        ("changed while it plays", exchanged),
        ("the sends", the_sends),
        ("the kick and the bass", ducked),
        ("solo and mute", solo_and_mute),
        ("a moving fader", moving),
        ("meters", meters),
        ("block sizes", block_sizes),
        ("allocations", allocations),
    ];
    let sounds: Vec<Arc<[f32]>> = (0..TRACKS)
        .map(|number| music::track(number, RATE).into())
        .collect();
    let mut report = Report::new();
    for (name, scenario) in scenarios {
        if let Err(error) = scenario(&mut report, &sounds) {
            report.check(name, Err(format!("could not run: {error}")));
        }
    }
    report
}

/// The mixer with no device, and everything it has rendered so far.
struct Rig {
    renderer: Offline,
    control: Control,
    left: Vec<f32>,
    right: Vec<f32>,
}

impl Rig {
    fn new(sounds: &Sounds, settings: &Settings, fades: bool) -> Result<Rig, String> {
        let (renderer, mut control) = engine::offline(fades, RATE, BLOCK as u32)?;
        control.set(settings);
        control.load(sounds)?;
        control.play();
        Ok(Rig {
            renderer,
            control,
            left: Vec::new(),
            right: Vec::new(),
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
            for frame in block.as_chunks::<2>().0 {
                self.left.push(frame[0]);
                self.right.push(frame[1]);
            }
        }
    }

    /// What was rendered, without what the mixer is late and without Play's fade.
    fn heard(&self) -> [&[f32]; 2] {
        let from = SETTLED + self.control.late() as usize;
        [&self.left[from..], &self.right[from..]]
    }
}

fn rendered(sounds: &Sounds, settings: &Settings, frames: usize) -> Result<Rig, String> {
    let mut rig = Rig::new(sounds, settings, true)?;
    rig.render(frames, &[BLOCK]);
    Ok(rig)
}

/// The gains left and right of a strip: at constant power, so the middle is 3 dB down on both sides.
fn sides(strip: &Strip, level_db: f32) -> [f64; 2] {
    if level_db <= OFF {
        return [0.0; 2];
    }
    let angle = (f64::from(strip.pan) + 1.0) * FRAC_PI_4;
    [angle.cos(), angle.sin()].map(|side| side * from_db(f64::from(level_db)))
}

/// The tracks added up, as they should be heard from the frame `SETTLED` on.
fn sum(sounds: &Sounds, settings: &Settings, frames: usize) -> [Vec<f32>; 2] {
    let master = from_db(f64::from(settings.master_db));
    let gains: Vec<[f64; 2]> = (0..TRACKS)
        .map(|n| sides(&settings.strips[n], settings.heard_db(n)))
        .collect();
    [0, 1].map(|side| {
        let one = |at: usize| {
            let tracks = sounds.iter().zip(&gains);
            let all = tracks.map(|(s, g)| f64::from(s[at % s.len()]) * g[side]);
            (all.sum::<f64>() * master) as f32
        };
        (SETTLED..SETTLED + frames).map(one).collect()
    })
}

/// Quiet enough that the limiter has nothing to do, with no sends and no inserts.
fn quiet() -> Settings {
    let mut settings = Settings::OURS;
    settings.master_db = -12.0;
    for strip in &mut settings.strips {
        (strip.echo_db, strip.room_db, strip.insert) = (OFF, OFF, Insert::Nothing);
    }
    settings
}

/// The eight tracks at 48 kHz, one after another.
const TRACKS_FINGERPRINT: u64 = 0xe6d4_0a3f_ab6e_29de;

fn the_sum(report: &mut Report, sounds: &Sounds) -> Result<(), String> {
    // The tracks are made with plain arithmetic, so every platform has the same samples. The effects use the system's
    // own maths, so the mix is not fingerprinted: it is compared with numbers, below.
    let tracks: Vec<f32> = sounds.iter().flat_map(|s| s.iter().copied()).collect();
    report.check(
        "the sum: the eight tracks are the same on every platform",
        check_fingerprint(&tracks, TRACKS_FINGERPRINT),
    );
    let settings = quiet();
    // Once round and on, so the seam is in it.
    let rig = rendered(sounds, &settings, music::frames(RATE) + 48_000)?;
    let [left, right] = rig.heard();
    let expected = sum(sounds, &settings, left.len());
    report.check("the sum: left", check_null(left, &expected[0], NULL_DB));
    report.check("the sum: right", check_null(right, &expected[1], NULL_DB));

    let rig = rendered(sounds, &Settings::OURS, music::frames(RATE))?;
    report.check(
        "the sum: our mix stays under the ceiling",
        check_ceiling(&rig.left, from_db(f64::from(CEILING_DB)) as f32 + 1e-6),
    );
    let mut loud = Settings::FLAT;
    loud.strips.iter_mut().for_each(|s| s.level_db = 6.0);
    loud.master_db = 6.0;
    let rig = rendered(sounds, &loud, music::frames(RATE))?;
    report.check(
        "the sum: and so does everything at full",
        check_ceiling(&rig.left, from_db(f64::from(CEILING_DB)) as f32 + 1e-6),
    );
    Ok(())
}

const BASS: usize = 3;
const EXCHANGES: usize = 60;
/// Blocks between two exchanges. The next one comes while the last still fades, now and then.
const APART: [usize; 5] = [16, 1, 23, 2, 37];

/// Play with the bass's insert changed again and again, and end with nothing in it.
fn play_exchanging(sounds: &Sounds, mut settings: Settings, fades: bool) -> Result<Rig, String> {
    let mut rig = Rig::new(sounds, &settings, fades)?;
    rig.render(RATE as usize / 2, &[BLOCK]);
    for n in 0..EXCHANGES {
        settings.strips[BASS].insert = Insert::ALL[(n + 1) % Insert::ALL.len()].0;
        rig.control.set(&settings);
        for _ in 0..APART[n % APART.len()] {
            rig.render(BLOCK, &[BLOCK]);
            rig.control.tick();
        }
    }
    if settings.strips[BASS].insert != Insert::Nothing || !rig.control.is_told() {
        return Err("the last exchange did not reach the graph".into());
    }
    rig.render(RATE as usize, &[BLOCK]);
    Ok(rig)
}

fn exchanged(report: &mut Report, sounds: &Sounds) -> Result<(), String> {
    let whole = quiet();
    let mut alone = whole;
    alone.strips[BASS].solo = true;
    let mut others = whole;
    others.strips[BASS].mute = true;

    let mix = play_exchanging(sounds, whole, true)?;
    let bass = play_exchanging(sounds, alone, true)?;
    let ([mixed, _], [solo, _]) = (mix.heard(), bass.heard());
    let rest: Vec<f32> = mixed.iter().zip(solo).map(|(a, b)| a - b).collect();
    let expected = &sum(sounds, &others, rest.len())[0];
    report.check(
        format!("changed while it plays: {EXCHANGES} new inserts, and the other seven tracks lose nothing"),
        check_null(&rest, expected, NULL_DB),
    );
    let after = solo.len() - RATE as usize / 2..;
    let expected = &sum(sounds, &alone, solo.len())[0];
    report.check(
        "changed while it plays: and at the end the bass is where it would have been",
        check_null(&solo[after.clone()], &expected[after], NULL_DB),
    );

    // No effect makes the bass steeper than the squeeze that is new: it has pulled nothing back yet and already adds
    // its make-up gain. On top comes the fade's steepest place, between two effects that are a whole peak apart each.
    let mut steepest = 0.0f32;
    let mut loudest = 0.0f32;
    for (insert, _) in Insert::ALL {
        let mut still = alone;
        still.strips[BASS].insert = insert;
        let rig = rendered(sounds, &still, music::frames(RATE))?;
        let [left, _] = rig.heard();
        if insert == Insert::Nothing {
            steepest = largest_step(left).0 * db_to_gain(MAKE_UP_DB);
        }
        loudest = loudest.max(peak(left));
    }
    let limit = steepest + loudest * std::f32::consts::PI / FADE_FRAMES;
    report.check("changed while it plays: no click", no_step(solo, limit));
    // An effect put in where another was is, after a second, what it is when it has been there from the start.
    let frames = 3 * RATE as usize;
    let each = Insert::ALL[1..]
        .iter()
        .zip(Insert::ALL[1..].iter().cycle().skip(1));
    let outcome: Result<Vec<String>, String> = each
        .map(|((before, _), (after, name))| {
            let mut settings = alone;
            settings.strips[BASS].insert = *before;
            let mut rig = Rig::new(sounds, &settings, true)?;
            rig.render(RATE as usize / 2, &[BLOCK]);
            settings.strips[BASS].insert = *after;
            rig.control.set(&settings);
            rig.render(frames - RATE as usize / 2, &[BLOCK]);
            let there = rendered(sounds, &settings, frames)?;
            let end = 2 * RATE as usize..;
            match check_null(&rig.left[end.clone()], &there.left[end], NULL_DB) {
                Ok(_) => Ok(name.to_string()),
                Err(error) => Err(format!("{name}: {error}")),
            }
        })
        .collect();
    report.check(
        "changed while it plays: each effect is itself where another was",
        outcome.map(|all| format!("{}, to {NULL_DB} dB", all.join(", "))),
    );
    let hard = play_exchanging(sounds, alone, false)?;
    report.check(
        "changed while it plays: without the fade it clicks, and that is noticed",
        check_noticed(no_step(hard.heard()[0], limit)),
    );
    Ok(())
}

/// No sample is further from the one before it than `limit`.
fn no_step(sound: &[f32], limit: f32) -> Result<String, String> {
    let (step, at) = largest_step(sound);
    if step <= limit {
        Ok(format!(
            "the largest step is {step:.5}, allowed are {limit:.5}"
        ))
    } else {
        Err(format!(
            "a step of {step:.5} at frame {at}, allowed are {limit:.5}"
        ))
    }
}

/// The snare alone with one send open, against the same effect called by hand.
fn the_sends(report: &mut Report, sounds: &Sounds) -> Result<(), String> {
    let mut echo = StereoDelay::new(
        22_500, // three quarters of a beat at 96 a minute
        DelayConfig {
            delay_samples: 22_500,
            feedback: 0.45,
            damping: 0.35,
            mix: 1.0,
        },
    );
    let mut room = Reverb::new(RATE, HALL).map_err(|e| e.to_string())?;
    let mut settings = quiet();
    settings.strips[1].solo = true;
    let gains = sides(&settings.strips[1], settings.strips[1].level_db);
    let (send, master) = (from_db(-6.0), from_db(f64::from(settings.master_db)));
    let frames = 5 * RATE as usize;
    for name in ["echo", "room"] {
        let mut open = settings;
        let strip = &mut open.strips[1];
        let knob = if name == "echo" {
            &mut strip.echo_db
        } else {
            &mut strip.room_db
        };
        *knob = -6.0;
        let rig = rendered(sounds, &open, frames)?;
        let [left, right] = rig.heard();
        let dry = gains.map(|gain| {
            let one = |at: usize| f64::from(sounds[1][at % sounds[1].len()]) * gain;
            (0..SETTLED + left.len()).map(one).collect::<Vec<f64>>()
        });
        let mut wet = [0, 1].map(|side| {
            let sent = dry[side].iter().map(|x| (x * send) as f32);
            sent.collect::<Vec<f32>>()
        });
        let [wet_left, wet_right] = &mut wet;
        if name == "echo" {
            echo.process_block(wet_left, wet_right);
        } else {
            room.process(wet_left, wet_right)
                .map_err(|e| e.to_string())?;
        }
        for (side, heard) in [left, right].into_iter().enumerate() {
            let both = dry[side].iter().zip(&wet[side]).skip(SETTLED);
            let expected: Vec<f32> = both
                .map(|(dry, wet)| ((dry + f64::from(*wet)) * master) as f32)
                .collect();
            report.check(
                format!("the sends: the {name}, {}", ["left", "right"][side]),
                check_null(heard, &expected, NULL_DB),
            );
        }
    }
    Ok(())
}

/// The bass alone with Duck in it, against the same compressor called by hand: it hears the kick, which nobody else does here.
fn ducked(report: &mut Report, sounds: &Sounds) -> Result<(), String> {
    let mut settings = quiet();
    settings.strips[BASS].solo = true;
    settings.strips[BASS].insert = Insert::Duck;
    let rig = rendered(sounds, &settings, music::frames(RATE))?;
    // The graph fades in as it begins, so the first kick is a little softer than by hand, and the compressor remembers it
    // for a while. After two seconds nothing is left of that.
    let from = 2 * RATE as usize;
    let heard = &rig.heard()[0][from..];
    let gain = sides(&settings.strips[BASS], settings.strips[BASS].level_db)[0]
        * from_db(f64::from(settings.master_db));
    let long = |track: usize| -> Vec<f32> {
        let sound = sounds[track].iter().cycle();
        sound.take(SETTLED + from + heard.len()).copied().collect()
    };
    let by_hand = |key: &[f32]| -> Result<Vec<f32>, String> {
        let mut bass = long(BASS);
        let mut duck = Compressor::new(RATE, 1, graph::duck()).map_err(|e| e.to_string())?;
        duck.process_with_sidechain(&mut [&mut bass], &[key])
            .map_err(|e| e.to_string())?;
        let bass = bass[SETTLED + from..].iter();
        Ok(bass.map(|x| (f64::from(*x) * gain) as f32).collect())
    };
    report.check(
        "the kick and the bass: a kick that nobody hears turns the bass down, as by hand",
        check_null(heard, &by_hand(&long(graph::KICK))?, NULL_DB),
    );
    report.check(
        "the kick and the bass: a bass that listens to itself is noticed",
        check_noticed(check_null(heard, &by_hand(&long(BASS))?, NULL_DB)),
    );

    // How far down: a steady 1 in place of the bass is the compressor's gain, frame by frame.
    let mut down = vec![1.0f32; sounds[graph::KICK].len()];
    let mut duck = Compressor::new(RATE, 1, graph::duck()).map_err(|e| e.to_string())?;
    duck.process_with_sidechain(&mut [&mut down], &[&sounds[graph::KICK][..]])
        .map_err(|e| e.to_string())?;
    // The first beat of the second bar has a kick that is alone for a beat and three quarters.
    let beat = RATE as usize * 60 / music::BEATS_A_MINUTE as usize;
    let kick = 4 * beat;
    let level = |at: usize| 20.0 * f64::from(down[at]).log10();
    let lowest = (kick..kick + beat).map(level).fold(0.0, f64::min);
    let back = level(kick + beat);
    let outcome = format!("{lowest:.1} dB at the lowest, and {back:.1} dB a beat later");
    report.check(
        "the kick and the bass: far enough down, and back before the next kick",
        if (-14.0..-9.0).contains(&lowest) && back > -0.5 {
            Ok(outcome)
        } else {
            Err(outcome)
        },
    );
    Ok(())
}

fn solo_and_mute(report: &mut Report, sounds: &Sounds) -> Result<(), String> {
    let settings = quiet();
    let frames = 2 * RATE as usize;
    let whole = rendered(sounds, &settings, frames)?;
    let mut added = vec![0.0f64; whole.left.len()];
    for number in 0..TRACKS {
        let mut alone = settings;
        alone.strips[number].solo = true;
        let rig = rendered(sounds, &alone, frames)?;
        for (x, y) in added.iter_mut().zip(&rig.left) {
            *x += f64::from(*y);
        }
    }
    let added: Vec<f32> = added.iter().map(|x| *x as f32).collect();
    report.check(
        "solo and mute: the eight solos add up to the whole",
        check_null(&whole.left, &added, NULL_DB),
    );
    let mut muted = Settings::OURS;
    muted.strips.iter_mut().for_each(|s| s.mute = true);
    let rig = rendered(sounds, &muted, frames)?;
    report.check(
        "solo and mute: with all muted it is silent",
        check_silent(&rig.left, 0..rig.left.len()),
    );
    Ok(())
}

/// The strings alone, their fader pulled down and up, their pan thrown over, and Mute pressed.
fn moving(report: &mut Report, sounds: &Sounds) -> Result<(), String> {
    let mut settings = quiet();
    settings.strips[5] = Strip {
        solo: true,
        ..Strip::FLAT
    };
    // Where it is loudest: at the top of its fader and all on one side.
    let mut loud = settings;
    (loud.strips[5].level_db, loud.strips[5].pan) = (TOP, -1.0);
    let mut still = Rig::new(sounds, &loud, true)?;
    still.render(3 * RATE as usize, &[BLOCK]);
    let mut rig = Rig::new(sounds, &settings, true)?;
    rig.render(RATE as usize, &[BLOCK]);
    for n in 0..20 {
        let strip = &mut settings.strips[5];
        match n % 4 {
            0 => strip.level_db = OFF,
            1 => strip.level_db = TOP,
            2 => strip.pan = if strip.pan > 0.0 { -1.0 } else { 1.0 },
            _ => strip.mute = !strip.mute,
        }
        rig.control.set(&settings);
        rig.render(4_096, &[BLOCK]);
    }
    // The steepest way the sound itself takes where it is loudest, and the fastest movement there is: the pan thrown
    // from that side to the other, a quarter of a circle in one glide. A fader from nothing to the top is slower.
    let (step, _) = largest_step(&still.left[SETTLED..]);
    let limit = step + peak(&still.left) * std::f32::consts::FRAC_PI_2 / GLIDE_FRAMES;
    let sound = &rig.left[SETTLED..];
    let outcome = if rig.control.is_told() {
        no_step(sound, limit)
    } else {
        Err("a knob did not reach the graph".into())
    };
    report.check("a moving fader: no click, however fast", outcome);
    Ok(())
}

fn meters(report: &mut Report, sounds: &Sounds) -> Result<(), String> {
    let settings = quiet();
    let rig = rendered(sounds, &settings, music::frames(RATE))?;
    let shown = rig.control.meters();
    let mut worst = 0.0f64;
    for (number, sound) in sounds.iter().enumerate() {
        let gains = sides(&settings.strips[number], settings.heard_db(number));
        for side in 0..2 {
            let expected = db(f64::from(peak(sound)) * gains[side]);
            worst = worst.max((db(f64::from(shown[number][side])) - expected).abs());
        }
    }
    let out = [&rig.left, &rig.right].map(|side| db(f64::from(peak(side))));
    for side in 0..2 {
        worst = worst.max((db(f64::from(shown[TRACKS][side])) - out[side]).abs());
    }
    report.check(
        "meters: they show the loudest sample of what is heard",
        if worst < 0.01 {
            Ok(format!(
                "at most {worst:.4} dB beside it; the master shows {:.1} dB",
                out[0]
            ))
        } else {
            Err(format!("{worst:.2} dB beside it"))
        },
    );
    let again = rig.control.meters();
    report.check(
        "meters: a reading starts afresh",
        (again.iter().all(|m| m[0] == 0.0 && m[1] == 0.0))
            .then(|| "nothing since".into())
            .ok_or("the old peak is still there".into()),
    );
    Ok(())
}

fn block_sizes(report: &mut Report, sounds: &Sounds) -> Result<(), String> {
    let play = |sizes: &[usize]| {
        let mut rig = Rig::new(sounds, &Settings::OURS, true)?;
        rig.render(3 * RATE as usize, sizes);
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

/// Nothing allocates while it plays, also not while knobs move and meters are read.
fn allocations(report: &mut Report, sounds: &Sounds) -> Result<(), String> {
    let (mut renderer, mut control) = engine::offline(true, RATE, BLOCK as u32)?;
    let mut settings = Settings::OURS;
    control.set(&settings);
    control.load(sounds)?;
    control.play();
    let mut block = vec![0.0f32; 2 * BLOCK];
    let mut loudest = 0.0f32;
    let mut run = |blocks: usize| {
        for n in 0..blocks {
            settings.strips[n % TRACKS].level_db = -((n % 30) as f32);
            settings.strips[n % TRACKS].pan = (n % 3) as f32 - 1.0;
            control.set(&settings);
            renderer.render(&mut block);
            loudest = loudest.max(control.meters()[TRACKS][0]);
            control.tick();
        }
        loudest
    };
    run(200);
    let watch = AllocWatch::start();
    let loudest = run(4_000);
    let outcome = watch.check_none();
    report.check(
        "allocations: none in 21 s with a knob moved every 5 ms",
        outcome,
    );
    report.check(
        "allocations: and it was playing",
        if loudest > 0.05 {
            Ok(format!(
                "the master went up to {:.1} dB",
                db(f64::from(loudest))
            ))
        } else {
            Err("it was silent".into())
        },
    );
    // A new insert asks for memory on the control side. If the callback did, the guard would end the program here.
    for n in 0..400 {
        settings.strips[n % TRACKS].insert = Insert::ALL[n % Insert::ALL.len()].0;
        control.set(&settings);
        for _ in 0..4 {
            renderer.render(&mut block);
            control.tick();
        }
    }
    report.check(
        "allocations: and none in the callback while 400 inserts are exchanged",
        control
            .is_told()
            .then(|| "all of them were heard".into())
            .ok_or("one is still waiting".into()),
    );
    Ok(())
}
