//! The self-test: the whole player, run with no audio device, and proof of what it rendered.
//!
//! 1. **The song's own speed** changes nothing, bit for bit. Half the speed is twice as long at the same pitch, and another
//!    pitch is just as long.
//! 2. **Faster each time**, which is what this blueprint proves and no other does: the speed changes across the end of a
//!    part that repeats. The part is cut where the tone is opposite to itself, the worst place there is. Every round has its
//!    length, its pitch, and no seam. The deliberate break cuts the part off at its end instead of joining it.
//! 3. **Drums**: every hit of a round is heard once, slowed down too.
//! 4. **Hands**: no click at a jump, a pause or a moved part.

use aethergate::Offline;
use blueprint_testkit::{
    AllocWatch, Outcome, Report, check_fingerprint, check_identical, check_noticed, check_silent,
    check_zero, first_sound, largest_step,
};

use crate::demo;
use crate::engine::{self, Control, FADE_MS, Join, Now, Training, ratio};
use crate::song::Song;

const RATE: u32 = 48_000;
const BLOCK: usize = 256;
/// The tone's wave is 120 frames long: 400 hertz.
const WAVE: usize = 120;
const TONE: f64 = RATE as f64 / WAVE as f64;
/// Play's fade, in frames, and a step of the engine.
const FADE: usize = (RATE as f32 * FADE_MS / 1000.0) as usize + engine::STEP;
/// A change of speed is heard after at most two overlaps, as `cantrips` says.
const SOON: f64 = 0.035 * RATE as f64;

type Scenario = fn(&mut Report) -> Result<(), String>;

/// Run every scenario and return the report.
pub fn run() -> Report {
    let scenarios: [(&str, Scenario); 9] = [
        ("speed", speed),
        ("pitch", pitch),
        ("faster each time", faster_each_time),
        ("drums", drums),
        ("hands", hands),
        ("the end", the_end),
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

/// The engine with no device, and everything it has rendered and reported so far.
struct Rig {
    renderer: Offline,
    control: Control,
    left: Vec<f32>,
    reports: Vec<engine::Report>,
}

impl Rig {
    fn new(song: Song, join: Join) -> Result<Rig, String> {
        let (renderer, mut control) = engine::offline(song.hertz(), BLOCK as u32, join)?;
        control.set_song(song)?;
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

    /// The frames on which a round began.
    fn rounds(&self) -> Vec<u64> {
        let changes = self.reports.windows(2);
        changes
            .filter(|pair| pair[1].round > pair[0].round)
            .map(|pair| pair[1].frame)
            .collect()
    }
}

/// A tone of 400 hertz: the same wave again and again.
fn tone(frames: usize) -> Song {
    let one: Vec<f32> = (0..WAVE)
        .map(|n| (0.5 * (std::f64::consts::TAU * n as f64 / WAVE as f64).sin()) as f32)
        .collect();
    let samples: Vec<f32> = (0..frames).map(|n| one[n % WAVE]).collect();
    let mut song = Song::with_room(RATE, 1, frames);
    song.push([&samples, &samples]);
    song
}

fn noise(frames: usize) -> Song {
    let mut state = 5u32;
    let samples: Vec<f32> = (0..frames)
        .map(|_| {
            state = state.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            (f64::from(state >> 16) / 65_536.0 - 0.5) as f32
        })
        .collect();
    let mut song = Song::with_room(RATE, 1, frames);
    song.push([&samples, &samples]);
    song
}

/// How far the tone is from this frequency at most, in percent, over all these stretches. Between two samples the place
/// where the wave goes up through zero is reckoned on a straight line.
fn check_pitch<'a>(stretches: impl IntoIterator<Item = &'a [f32]>, hertz: f64) -> Outcome {
    let (mut most, mut waves) = (0.0f64, 0);
    for x in stretches {
        let ups: Vec<f64> = x
            .windows(2)
            .enumerate()
            .filter(|(_, pair)| pair[0] < 0.0 && pair[1] >= 0.0)
            .map(|(n, pair)| n as f64 + f64::from(pair[0] / (pair[0] - pair[1])))
            .collect();
        let (Some(first), Some(last)) = (ups.first(), ups.last()) else {
            return Err("no tone".into());
        };
        let found = (ups.len() - 1) as f64 * f64::from(RATE) / (last - first);
        most = most.max((found / hertz - 1.0).abs());
        waves += ups.len() - 1;
    }
    let text = format!(
        "{:.3} % off {hertz:.1} Hz at most, over {waves} waves",
        100.0 * most
    );
    if waves > 100 && most < 0.001 {
        Ok(text)
    } else {
        Err(text)
    }
}

/// No step more than one percent larger than the steepest one of the tone itself, at this frequency.
fn check_smooth(x: &[f32], hertz: f64) -> Outcome {
    let own = (std::f64::consts::PI * hertz / f64::from(RATE)).sin();
    let (step, at) = largest_step(x);
    let more = 100.0 * (f64::from(step) / own - 1.0);
    let text = format!("the largest step is {more:.2} % over the tone's own, at frame {at}");
    if more <= 1.0 { Ok(text) } else { Err(text) }
}

fn speed(report: &mut Report) -> Result<(), String> {
    let song = noise(RATE as usize);
    let mut rig = Rig::new(song.clone(), Join::Smooth)?;
    rig.control.play()?;
    rig.render(48_000, &[BLOCK]);
    report.check(
        "speed: at its own speed the song is not changed",
        check_identical(&rig.left[FADE..], &song.samples()[0][FADE..]),
    );
    for speed in [0.5, 0.7, 0.95] {
        let mut rig = Rig::new(tone(RATE as usize), Join::Smooth)?;
        rig.control.set_speed(speed)?;
        rig.control.play()?;
        rig.render(2 * RATE as usize + 4_800, &[BLOCK]);
        let ended = rig.reports.iter().find(|r| r.now == Now::Ended);
        let frames = ended.ok_or("it did not end")?.frame as f64;
        let wanted = f64::from(RATE) / speed;
        report.check(
            format!(
                "speed: at {:.0} % it takes as long as it should",
                speed * 100.0
            ),
            // The end is told on a whole step.
            if (frames - wanted).abs() <= engine::STEP as f64 {
                Ok(format!("{:.3} s for one second", frames / f64::from(RATE)))
            } else {
                Err(format!("{frames} frames and not {wanted:.0}"))
            },
        );
        report.check(
            format!("speed: at {:.0} % it has its own pitch", speed * 100.0),
            // The tone is cut off at the end of the song, and `cantrips` says that it can slip in its last 35 ms.
            check_pitch([&rig.left[FADE..wanted as usize - 2_000]], TONE),
        );
    }
    Ok(())
}

/// Another pitch lasts as long as the song's own.
fn pitch(report: &mut Report) -> Result<(), String> {
    for (semitones, speed) in [(-12, 1.0), (-5, 0.7), (7, 0.7), (12, 0.5)] {
        let mut rig = Rig::new(tone(RATE as usize), Join::Smooth)?;
        rig.control.set_speed(speed)?;
        rig.control.set_pitch(semitones)?;
        rig.control.play()?;
        rig.render(2 * RATE as usize + 4_800, &[BLOCK]);
        let ended = rig.reports.iter().find(|r| r.now == Now::Ended);
        let frames = ended.ok_or("it did not end")?.frame as usize;
        let wanted = f64::from(RATE) / speed;
        let found = check_pitch(
            [&rig.left[2 * FADE..frames - 2_000]],
            TONE * ratio(semitones),
        );
        report.check(
            format!(
                "pitch: {semitones:+} semitones at {:.0} % are right, and it is as long as it was",
                speed * 100.0
            ),
            if (frames as f64 - wanted).abs() <= 2.0 * engine::STEP as f64 {
                found
            } else {
                Err(format!("{frames} frames and not {wanted:.0}"))
            },
        );
    }
    Ok(())
}

/// The part that is practised: a second of the tone and half a wave. So its end is opposite to its beginning.
const PART: (usize, usize) = (RATE as usize, 2 * RATE as usize + WAVE / 2);
const ROUNDS: usize = 12;

/// The speed of a round: from 50 % by 5 % up to 100 %.
fn speed_of(round: usize) -> f64 {
    (0.5 + 0.05 * round as f64).min(1.0)
}

/// Twelve rounds of the part, each faster than the one before.
fn practise(semitones: i32, join: Join, sizes: &[usize]) -> Result<Rig, String> {
    let mut rig = Rig::new(tone(4 * RATE as usize), join)?;
    rig.control.set_speed(speed_of(0))?;
    rig.control.set_pitch(semitones)?;
    rig.control.set_part(Some(PART))?;
    rig.control.set_training(Training {
        step: 0.05,
        goal: 1.0,
    })?;
    rig.control.seek(PART.0)?;
    rig.control.play()?;
    let frames: f64 = (0..ROUNDS)
        .map(|round| (PART.1 - PART.0) as f64 / speed_of(round))
        .sum();
    rig.render(frames as usize + 4_800, sizes);
    Ok(rig)
}

fn faster_each_time(report: &mut Report) -> Result<(), String> {
    for semitones in [0, 5, -7] {
        let rig = practise(semitones, Join::Smooth, &[BLOCK])?;
        let hertz = TONE * ratio(semitones);
        let mut at = |what: &str, outcome| {
            report.check(
                format!("faster each time, {semitones:+} semitones: {what}"),
                outcome,
            );
        };
        let mut edges = vec![0];
        edges.extend(rig.rounds().iter().map(|frame| *frame as usize));
        let lengths = edges.windows(2).map(|pair| pair[1] - pair[0]);
        let off = lengths.enumerate().fold(0.0f64, |most, (round, long)| {
            let wanted = (PART.1 - PART.0) as f64 / speed_of(round);
            most.max((long as f64 - wanted).abs())
        });
        let text = format!(
            "{} rounds; at most {:.1} ms from the length their speed gives",
            edges.len() - 1,
            off * 1000.0 / f64::from(RATE)
        );
        at(
            "twelve rounds from 50 to 100 %, each as long as it should be",
            if edges.len() == ROUNDS + 1 && off <= SOON {
                Ok(text)
            } else {
                Err(text)
            },
        );
        // Where the end is joined to the beginning the wave turns round. In between it must be the tone.
        let middles = edges
            .windows(2)
            .map(|pair| &rig.left[pair[0] + 2_400..pair[1] - 2_400]);
        at("every round has its pitch", check_pitch(middles, hertz));
        at(
            "no seam where a round begins",
            check_smooth(&rig.left[2 * FADE..], hertz),
        );
        let fast = rig.reports.last().map(|r| r.speed);
        at(
            "it ends at the goal exactly",
            if fast == Some(1.0) {
                Ok("speed 1".into())
            } else {
                Err(format!("{fast:?}"))
            },
        );
    }
    let broken = practise(0, Join::Cut, &[BLOCK])?;
    report.check(
        "faster each time: if the part is cut off at its end, that is noticed",
        check_noticed(check_smooth(&broken.left[2 * FADE..], TONE)),
    );
    Ok(())
}

/// Hits in the loop, and the frames from one to the next.
const HITS: usize = 32;
const HIT: usize = 6_000;

/// Two bars of drums at 120 beats a minute, a hit on every sixteenth, louder and softer in turn, over a low tone.
fn drum_loop() -> Song {
    let mut noise = 1u32;
    let samples: Vec<f32> = (0..HITS * HIT)
        .map(|n| {
            noise = noise.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            let hiss = f64::from(noise >> 16) / 32_768.0 - 1.0;
            let (hit, at) = (n / HIT, (n % HIT) as f64 / f64::from(RATE));
            let (loud, long) = [(0.5, 18.0), (0.25, 120.0), (0.5, 30.0), (0.25, 90.0)][hit % 4];
            let low = std::f64::consts::TAU * 55.0 * n as f64 / f64::from(RATE);
            // The first hit of four is a kick: a low thump with a little hiss at its start.
            let body = if hit % 4 == 0 {
                let turns = 50.0 * at + 6.0 * (1.0 - (-30.0 * at).exp());
                (std::f64::consts::TAU * turns).cos() + 0.4 * hiss * (-300.0 * at).exp()
            } else {
                hiss
            };
            (loud * body * (-long * at).exp() + 0.1 * low.sin()) as f32
        })
        .collect();
    let mut song = Song::with_room(RATE, 1, samples.len());
    song.push([&samples, &samples]);
    song
}

/// How often each hit of a round is heard: the attacks around its place that have at least a tenth of the loudest one's
/// steepness.
fn heard(round: &[f32]) -> Vec<usize> {
    const MS: usize = RATE as usize / 1000;
    let steep: Vec<f32> = round.chunks(MS).map(|x| largest_step(x).0).collect();
    let largest = |x: &[f32]| x.iter().fold(0.0f32, |most, x| most.max(*x));
    let long = round.len() as f64 / HITS as f64;
    (0..HITS)
        .map(|hit| {
            let place = (hit as f64 * long) as usize / MS;
            let around = place.saturating_sub(25)..(place + 40).min(steep.len());
            let most = largest(&steep[around.clone()]);
            let mut last = None;
            around
                .filter(|&n| {
                    let before = largest(&steep[n.saturating_sub(4)..n]);
                    let attack = steep[n] > 0.1 * most
                        && steep[n] > 1.7 * before
                        && last.is_none_or(|last| n > last + 4);
                    if attack {
                        last = Some(n);
                    }
                    attack
                })
                .count()
        })
        .collect()
}

fn drums(report: &mut Report) -> Result<(), String> {
    for speed in [1.0, 0.75, 0.5] {
        let mut rig = Rig::new(drum_loop(), Join::Smooth)?;
        rig.control.set_speed(speed)?;
        rig.control.set_part(Some((0, HITS * HIT)))?;
        rig.control.play()?;
        let long = ((HITS * HIT) as f64 / speed) as usize;
        rig.render(3 * long, &[BLOCK]);
        // The first round comes in with Play's fade. The second one and the third are looked at.
        let hits: Vec<usize> = [long, 2 * long]
            .iter()
            .flat_map(|from| heard(&rig.left[*from..from + long]))
            .collect();
        let of = |found: fn(usize) -> bool| hits.iter().filter(|n| found(**n)).count();
        let (lost, twice) = (of(|n| n == 0), of(|n| n > 1));
        let text = format!(
            "{} hits in two rounds: {lost} lost, {twice} doubled",
            hits.len()
        );
        report.check(
            format!("drums: at {:.0} % every hit is heard once", speed * 100.0),
            if lost + twice == 0 {
                Ok(text)
            } else {
                Err(text)
            },
        );
    }
    Ok(())
}

fn hands(report: &mut Report) -> Result<(), String> {
    let mut rig = Rig::new(tone(20 * RATE as usize), Join::Smooth)?;
    rig.control.set_speed(0.7)?;
    rig.control.play()?;
    for n in 0..40usize {
        rig.render(5_000, &[BLOCK]);
        match n % 5 {
            // Only lower: there the tone's own steps are smaller, so the limit is the same.
            4 => rig.control.set_pitch(-(n as i32 % 13))?,
            0 => rig.control.seek((n * 7_919 + 31) % 900_000)?,
            1 => rig.control.set_speed(0.5 + 0.0125 * n as f64)?,
            2 => rig
                .control
                .set_part(Some((n * 1_009, n * 1_009 + 65 * WAVE + 40)))?,
            _ => rig.control.set_part(None)?,
        }
    }
    report.check(
        "hands: jumps, speeds, pitches and parts make no click",
        check_smooth(&rig.left, TONE),
    );
    rig.control.pause()?;
    rig.render(9_600, &[BLOCK]);
    let at = rig.reports.last().map(|r| (r.now, r.at));
    report.check(
        "hands: Pause fades and then it is silent",
        check_smooth(&rig.left, TONE)
            .and_then(|_| check_silent(&rig.left, 200_000 + BLOCK + FADE..209_600)),
    );
    rig.control.play()?;
    rig.render(9_600, &[BLOCK]);
    let on = rig.reports.iter().rfind(|r| r.frame <= 209_600 + 256);
    report.check(
        "hands: and Play goes on from there",
        match (at, on) {
            (Some((Now::Paused, stood)), Some(on)) if (on.at - stood).abs() < 256.0 => {
                Ok(format!("at frame {stood:.0}"))
            }
            _ => Err(format!("{at:?}, then {on:?}")),
        },
    );
    Ok(())
}

fn the_end(report: &mut Report) -> Result<(), String> {
    let mut rig = Rig::new(tone(24_000), Join::Smooth)?;
    rig.control.play()?;
    rig.render(30_000, &[BLOCK]);
    let ended = rig.reports.last().is_some_and(|r| r.now == Now::Ended);
    rig.control.play()?;
    rig.render(10_000, &[BLOCK]);
    let again = rig
        .reports
        .last()
        .is_some_and(|r| r.now == Now::Playing && r.at < 12_000.0);
    let sounds = first_sound(&rig.left[30_000..]).is_some_and(|at| at < 2 * BLOCK);
    let text = format!("ended {ended}, plays again {again}, is heard {sounds}");
    report.check(
        "the end: Play begins the song again",
        if ended && again && sounds {
            Ok(text)
        } else {
            Err(text)
        },
    );
    let refused = rig.control.set_song({
        let mut other = Song::with_room(44_100, 1, 10);
        other.push([&[0.0; 10], &[0.0; 10]]);
        other
    });
    report.check(
        "the end: a song at another rate than the device's is refused in words",
        match refused {
            Err(text) if text.contains("44100 Hz") => Ok(text),
            other => Err(format!("{other:?}")),
        },
    );
    Ok(())
}

/// The demo's run, practised.
fn demo_run() -> Result<Rig, String> {
    let mut rig = Rig::new(demo::song(), Join::Smooth)?;
    let part = demo::run();
    rig.control.set_speed(0.5)?;
    rig.control.set_pitch(3)?;
    rig.control.set_part(Some(part))?;
    rig.control.set_training(Training {
        step: 0.1,
        goal: 1.0,
    })?;
    rig.control.seek(part.0)?;
    rig.control.play()?;
    Ok(rig)
}

fn block_sizes(report: &mut Report) -> Result<(), String> {
    let play = |sizes: &[usize]| {
        let mut rig = demo_run()?;
        rig.render(10 * RATE as usize, sizes);
        Ok::<_, String>(rig.left)
    };
    let even = play(&[BLOCK])?;
    for (label, sizes) in [("128", &[128][..]), ("ragged", &[1, 7, 255, 256, 31][..])] {
        report.check(
            format!("block sizes: {label} gives the same audio as 256"),
            check_identical(&play(sizes)?, &even),
        );
    }
    let even = practise(0, Join::Smooth, &[BLOCK])?.left;
    report.check(
        "block sizes: and the twelve rounds that get faster too",
        check_identical(&practise(0, Join::Smooth, &[64, 97, 13])?.left, &even),
    );
    Ok(())
}

fn the_demo(report: &mut Report) -> Result<(), String> {
    let mut rig = demo_run()?;
    rig.render(12 * RATE as usize, &[BLOCK]);
    report.check(
        "the demo: fingerprint",
        check_fingerprint(&rig.left, 0xf7e8_06c8_3541_7982),
    );
    report.check(
        "the demo: every report was read",
        check_zero("lost", rig.control.unread()),
    );
    Ok(())
}

/// Nothing allocates while it plays, also not while a hand is on every control.
fn allocations(report: &mut Report) -> Result<(), String> {
    let (mut renderer, mut control) = engine::offline(RATE, BLOCK as u32, Join::Smooth)?;
    let song = demo::song();
    let whole = song.samples()[0].len();
    control.set_song(song)?;
    control.play()?;
    let mut block = vec![0.0f32; 2 * BLOCK];
    let (mut rounds, mut loudest) = (0, 0.0f32);
    let mut run = |blocks: usize| {
        for n in 0..blocks {
            // An order cannot be refused here: the queue is emptied in every block.
            let from = n * 9_973 % (whole - 40_000);
            let _ = match n % 200 {
                20 => control.set_part(Some((from, from + 20_000))),
                40 => control.set_speed(0.5 + (n % 11) as f64 * 0.05),
                50 => control.set_pitch((n / 200 % 25) as i32 - 12),
                60 => control.set_training(Training {
                    step: 0.05,
                    goal: 1.0,
                }),
                90 => control.seek(from),
                120 => control.pause(),
                130 => control.play(),
                180 => control.set_part(None),
                _ => Ok(()),
            };
            renderer.render(&mut block);
            loudest = block.iter().fold(loudest, |most, x| most.max(x.abs()));
            while let Some(report) = control.report() {
                rounds += u32::from(report.round > 0);
            }
        }
        (rounds, loudest)
    };
    run(400);
    let watch = AllocWatch::start();
    let (rounds, loudest) = run(11_250);
    let outcome = watch.check_none();
    report.check(
        "allocations: none in a minute with a hand on every control",
        outcome,
    );
    let text = format!("{rounds} reports from later rounds, the loudest sample {loudest:.2}");
    report.check(
        "allocations: and it was playing",
        if rounds > 0 && loudest > 0.2 {
            Ok(text)
        } else {
            Err(text)
        },
    );
    Ok(())
}
