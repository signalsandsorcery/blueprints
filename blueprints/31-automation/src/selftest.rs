//! The self-test: the engine run with no audio device, and proof of where every curve was on every frame.
//!
//! The engine writes down the four values it gave the chain on each frame. The test works the same values out again
//! here, from the points, with `orrery-time` for the frame of a tick and plain arithmetic for the lines.
//!
//! 1. **The points.** On the frame where a point lies, the value is the point's, to the bit. Between two points it is
//!    the line, at any tempo and with a change of tempo on the way. The deliberate break reads the curve once in a
//!    block of 64 frames, as an engine does that moves its controls between blocks.
//! 2. **The null test.** A second chain is called here by hand, frame by frame, with the values from plain
//!    arithmetic. The engine's output minus that must be 90 dB down or more.
//! 3. **A jump** makes no step: the loop's end, a hand that takes over and lets go, a point moved under the playhead.
//! 4. **The block has no say:** blocks of 1, 64, 128 and of mixed sizes give the same samples, to the bit.

use aethergate::Offline;
use blueprint_testkit::{
    AllocWatch, Outcome, Report, check_fingerprint, check_identical, check_noticed, check_null,
    deinterleave, peak,
};
use orrery_time::TempoMap;
use procession::{PPQ, Ticks};

use crate::curves::{
    CUTOFF, Curve, ECHO, LENGTH, LEVEL, MOST_POINTS, PAN, PARAMETERS, Point, Song, TABLE,
};
use crate::engine::{self, Applied, Control, JUMP_MS};
use crate::sound::{self, Chain};

const RATE: u32 = 48_000;
const BLOCK: usize = 256;
const NULL_DB: f64 = -90.0;
/// How many frames the remainder of a jump lasts.
const JUMP: usize = (RATE as f32 * JUMP_MS / 1000.0) as usize;
/// How near the engine's value must be to plain arithmetic's, as a part of the parameter's whole range. The engine
/// counts in 32 bits and the test in 64, so they differ in the last places.
const NEAR: f64 = 1e-5;
/// What the three curves without a gain must add up to: the cutoff, the pan and the echo of [`lines`] for two rounds.
/// They are made with whole numbers and `+ − × ÷` alone, so every system must give these numbers.
const CURVES_FINGERPRINT: u64 = 0x4657_2185_cd03_b234;

type Scenario = fn(&mut Report) -> Result<(), String>;

/// Run every scenario and return the report.
pub fn run() -> Report {
    let scenarios: [(&str, Scenario); 10] = [
        ("the points", the_points),
        ("another tempo", another_tempo),
        ("the loop's end", the_loops_end),
        ("before the first point", before_the_first_point),
        ("a hand", a_hand),
        ("changed while it plays", changed),
        ("stop and play", stop_and_play),
        ("block sizes", block_sizes),
        ("as a device calls it", as_a_device),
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

/// The engine with no device, and everything it rendered and wrote down.
struct Rig {
    renderer: Offline,
    control: Control,
    /// The output, left and right in turn.
    sound: Vec<f32>,
    log: Vec<Applied>,
    /// The sizes of the blocks, in turn.
    sizes: Vec<usize>,
    /// The control side is awake for every block with this number.
    wake: usize,
    blocks: usize,
}

impl Rig {
    fn new(song: &Song) -> Result<Rig, String> {
        Rig::with(song, &[BLOCK], 1)
    }

    fn with(song: &Song, sizes: &[usize], wake: usize) -> Result<Rig, String> {
        let (renderer, mut control) = engine::offline(true, RATE, BLOCK as u32)?;
        control.apply(song)?;
        Ok(Rig {
            renderer,
            control,
            sound: Vec::new(),
            log: Vec::new(),
            sizes: sizes.to_vec(),
            wake,
            blocks: 0,
        })
    }

    fn frames(&self) -> u64 {
        self.sound.len() as u64 / 2
    }

    /// Render up to an output frame, exactly: the last block is as short as it must be.
    fn render_to(&mut self, frame: u64) -> Result<(), String> {
        while self.frames() < frame {
            let size = self.sizes[self.blocks % self.sizes.len()];
            let size = size.min((frame - self.frames()) as usize);
            if self.blocks.is_multiple_of(self.wake) {
                self.control.pump()?;
            }
            self.blocks += 1;
            let from = self.sound.len();
            self.sound.resize(from + 2 * size, 0.0);
            self.renderer.render(&mut self.sound[from..]);
            self.control.take_log(&mut self.log);
        }
        Ok(())
    }

    /// What the chain was given for one parameter, frame by frame.
    fn values(&self, parameter: usize) -> Vec<f32> {
        self.log
            .iter()
            .map(|applied| applied.values[parameter])
            .collect()
    }

    /// The log has every frame once, in order, and nothing went wrong on the audio side.
    fn check_whole(&self) -> Outcome {
        let stats = self.control.stats();
        let in_order = self
            .log
            .iter()
            .enumerate()
            .all(|(place, applied)| applied.frame == place as u64);
        if in_order && self.log.len() as u64 == self.frames() && stats.trouble == 0 {
            Ok(format!("{} frames", self.log.len()))
        } else {
            Err(format!(
                "{} frames in the log of {}, {stats:?}",
                self.log.len(),
                self.frames()
            ))
        }
    }
}

/// Curves that begin where the parameters rest and end there. Nothing jumps, so every frame can be held against
/// plain arithmetic. The points lie on odd ticks, between two frames.
fn lines() -> Song {
    let beat = |beats: f64| (beats * PPQ as f64) as Ticks + 7;
    let mut song = Song::flat();
    let points = [
        (LEVEL, 0, 0.0, Curve::Linear),
        (LEVEL, beat(3.5), -12.0, Curve::Linear),
        (LEVEL, beat(9.0), -3.0, Curve::Linear),
        (LEVEL, LENGTH, 0.0, Curve::Hold),
        (CUTOFF, 0, 16_000.0, Curve::Exponential),
        (CUTOFF, beat(5.0), 400.0, Curve::Linear),
        (CUTOFF, beat(10.25), 3_000.0, Curve::Exponential),
        (CUTOFF, LENGTH, 16_000.0, Curve::Hold),
        (PAN, 0, 0.0, Curve::Linear),
        (PAN, beat(4.0), -0.8, Curve::Linear),
        (PAN, beat(11.0), 0.8, Curve::Linear),
        (PAN, LENGTH, 0.0, Curve::Hold),
        (ECHO, 0, 0.0, Curve::Linear),
        (ECHO, beat(6.0), 0.6, Curve::Linear),
        (ECHO, beat(13.0), 0.2, Curve::Linear),
        (ECHO, LENGTH, 0.0, Curve::Hold),
    ];
    for (parameter, at, value, curve) in points {
        song.set_point(parameter, at, value, curve)
            .expect("the test's points are sound");
    }
    song
}

/// A parameter's word.
fn id(parameter: usize) -> &'static str {
    TABLE[parameter].id
}

/// A line by plain arithmetic: from `a` to `b`, `part` of the way.
fn line(curve: Curve, a: f64, b: f64, part: f64) -> f64 {
    match curve {
        Curve::Hold => a,
        Curve::Linear => a + (b - a) * part,
        Curve::Exponential => a * (b / a).powf(part),
    }
}

/// The curve on a tick by plain arithmetic, and the line that leads on from there. With `arriving`, the value that
/// the curve has just before the tick: it is another one where a step ends.
fn on_tick(song: &Song, parameter: usize, tick: Ticks, arriving: bool) -> (f64, Curve) {
    let points = song.points(parameter);
    let passed = |point: &Point| point.at < tick || (point.at == tick && !arriving);
    let after = points.partition_point(passed);
    let Some(from) = after.checked_sub(1).map(|before| points[before]) else {
        let first = points
            .first()
            .map_or(song.rest(parameter), |point| point.value);
        return (f64::from(first), Curve::Hold);
    };
    let Some(to) = points.get(after) else {
        return (f64::from(from.value), Curve::Hold);
    };
    let part = (tick - from.at) as f64 / (to.at - from.at) as f64;
    let value = line(from.curve, f64::from(from.value), f64::from(to.value), part);
    (value, from.curve)
}

/// From the curve's value to what the chain is given: the gain of a level in dB, and the other three as they are.
fn given(parameter: usize, value: f64) -> f32 {
    if parameter == LEVEL {
        10f64.powf(value / 20.0) as f32
    } else {
        value as f32
    }
}

/// One round of the loop worked out here: for each parameter what the chain is given on each frame.
struct Plain {
    map: TempoMap,
    rounds: [Vec<f32>; PARAMETERS],
}

impl Plain {
    fn of(song: &Song) -> Result<Plain, String> {
        let map = song.tempo_map(RATE)?;
        let rounds = std::array::from_fn(|parameter| {
            // A line is straight in musical time. Where the tempo changes it has a bend in frames, so the tempos'
            // ticks divide it as the points do.
            let mut ticks: Vec<Ticks> = song
                .points(parameter)
                .iter()
                .map(|point| point.at)
                .collect();
            ticks.extend(song.tempos().iter().map(|tempo| tempo.at));
            ticks.extend([0, LENGTH]);
            ticks.sort_unstable();
            ticks.dedup();
            let mut round = Vec::new();
            for pair in ticks.windows(2) {
                let (first, last) = (map.frame_at(pair[0]), map.frame_at(pair[1]));
                let (from, curve) = on_tick(song, parameter, pair[0], false);
                let (to, _) = on_tick(song, parameter, pair[1], true);
                for frame in first..last {
                    let part = (frame - first) as f64 / (last - first) as f64;
                    round.push(given(parameter, line(curve, from, to, part)));
                }
            }
            round
        });
        Ok(Plain { map, rounds })
    }

    /// Frames in one round of the loop.
    fn frames(&self) -> u64 {
        self.map.frame_at(LENGTH)
    }

    /// What the chain is given on an output frame, when tick 0 sounded on frame `start`.
    fn at(&self, parameter: usize, start: u64, frame: u64) -> f32 {
        self.rounds[parameter][((frame - start) % self.frames()) as usize]
    }

    /// The same for a run of frames. With `every` above 1 the curve is read once in that many frames and held.
    fn run(
        &self,
        parameter: usize,
        start: u64,
        frames: std::ops::Range<u64>,
        every: u64,
    ) -> Vec<f32> {
        frames
            .map(|frame| self.at(parameter, start, frame - (frame - start) % every))
            .collect()
    }
}

/// `actual` is `expected` on every frame, as near as two ways of counting can be.
fn check_near(parameter: usize, actual: &[f32], expected: &[f32]) -> Outcome {
    let row = &TABLE[parameter];
    let span = f64::from(if parameter == LEVEL {
        2.0
    } else {
        row.high - row.low
    });
    let mut worst = (0.0f64, 0);
    for (place, (a, e)) in actual.iter().zip(expected).enumerate() {
        let apart = (f64::from(*a) - f64::from(*e)).abs() / span;
        if apart > worst.0 || apart.is_nan() {
            worst = (if apart.is_nan() { f64::INFINITY } else { apart }, place);
        }
    }
    if actual.len() == expected.len() && worst.0 <= NEAR {
        Ok(format!(
            "{:.1e} of its range apart at most, in {} frames",
            worst.0,
            actual.len()
        ))
    } else {
        Err(format!(
            "the {} is {:.1e} of its range apart, {} frames in (limit {NEAR:.0e}; {} frames of {})",
            row.id,
            worst.0,
            worst.1,
            actual.len(),
            expected.len()
        ))
    }
}

/// All four parameters from frame `from` on: [`check_near`] for each, against the round worked out here.
fn check_curves(rig: &Rig, plain: &Plain, start: u64, from: u64, every: u64) -> Outcome {
    let mut said = String::new();
    for parameter in 0..PARAMETERS {
        let actual = &rig.values(parameter)[from as usize..];
        let expected = plain.run(parameter, start, from..rig.frames(), every);
        said += &format!(
            "{}{}: ",
            if parameter > 0 { ", " } else { "" },
            id(parameter)
        );
        said += &check_near(parameter, actual, &expected)?;
    }
    Ok(said)
}

/// On the frame of every point, the chain was given the point's value, to the bit.
fn check_points(rig: &Rig, song: &Song, plain: &Plain, start: u64) -> Outcome {
    let (mut points, mut frames) = (0, 0);
    for parameter in 0..PARAMETERS {
        let values = rig.values(parameter);
        for point in song
            .points(parameter)
            .iter()
            .filter(|point| point.at < LENGTH)
        {
            points += 1;
            let first = start + plain.map.frame_at(point.at);
            let want = if parameter == LEVEL {
                cantrips::gain::db_to_gain(point.value)
            } else {
                point.value
            };
            for frame in (first..rig.frames()).step_by(plain.frames() as usize) {
                frames += 1;
                let got = values[frame as usize];
                if got.to_bits() != want.to_bits() {
                    return Err(format!(
                        "the {} is {got} on frame {frame}, and the point there says {want}",
                        id(parameter)
                    ));
                }
            }
        }
    }
    Ok(format!("{points} points, {frames} times"))
}

/// A jump is spread over the frames after it. `to` is what the value goes to, from frame `at` on. The value is that
/// plus a remainder, and the remainder goes from the whole jump to nothing in a straight line.
fn check_spread(values: &[f32], at: u64, to: &[f32]) -> Outcome {
    let at = at as usize;
    let jump = to[0] - values[at - 1];
    let mut worst = 0.0f32;
    for place in 0..JUMP {
        let left = (JUMP - 1 - place) as f32 / JUMP as f32;
        let remainder = values[at + place] - to[place];
        worst = worst.max((remainder + jump * left).abs());
    }
    // A fiftieth of the jump, for the curve that went on by one frame meanwhile.
    let limit = jump.abs() / 50.0;
    if jump != 0.0 && worst <= limit {
        Ok(format!(
            "a jump of {jump:.4}, never more than {worst:.6} off the straight way"
        ))
    } else {
        Err(format!(
            "a jump of {jump:.4}, and {worst:.6} off the straight way (limit {limit:.6})"
        ))
    }
}

/// The song played from the beginning for some rounds and a little more, with the checks of every frame.
fn played(report: &mut Report, name: &str, song: &Song, rounds: u64) -> Result<(Rig, u64), String> {
    let plain = Plain::of(song)?;
    let mut rig = Rig::new(song)?;
    let start = rig.control.play(0)?;
    rig.render_to(start + rounds * plain.frames() + 10_000)?;
    report.check(
        format!("{name}: every frame was written down"),
        rig.check_whole(),
    );
    report.check(
        format!("{name}: on the frame of a point the value is the point's, to the bit"),
        check_points(&rig, song, &plain, start),
    );
    report.check(
        format!("{name}: between the points it is the line, by plain arithmetic"),
        check_curves(&rig, &plain, start, start, 1),
    );
    Ok((rig, start))
}

fn the_points(report: &mut Report) -> Result<(), String> {
    let name = "the points";
    let song = lines();
    let (rig, start) = played(report, name, &song, 2)?;
    let plain = Plain::of(&song)?;
    report.check(
        format!("{name}: a curve that is read once in 64 frames is noticed"),
        check_noticed(check_curves(&rig, &plain, start, start, 64)),
    );
    let numbers: Vec<f32> = [CUTOFF, PAN, ECHO]
        .iter()
        .flat_map(|parameter| rig.values(*parameter))
        .collect();
    report.check(
        format!("{name}: cutoff, pan and echo are the numbers written in the test"),
        check_fingerprint(&numbers, CURVES_FINGERPRINT),
    );
    Ok(())
}

/// The same chain, called here by hand with the values from plain arithmetic and the notes where `orrery-time` puts
/// them. With `every` above 1 the curves are read once in that many frames.
fn by_hand(song: &Song, start: u64, frames: u64, every: u64) -> Result<Vec<f32>, String> {
    let plain = Plain::of(song)?;
    let mut chain = Chain::new(RATE)?;
    // Where each note begins and ends in a round, and its key.
    let frame = |tick| plain.map.frame_at(tick);
    let notes: Vec<(u64, u64, u8)> = sound::pattern()
        .iter()
        .map(|note| (frame(note.start), frame(note.start + note.length), note.key))
        .collect();
    let mut out = Vec::with_capacity(2 * frames as usize);
    for frame in 0..frames {
        let mut values = [1.0, TABLE[CUTOFF].rest, TABLE[PAN].rest, TABLE[ECHO].rest];
        if frame >= start {
            let place = (frame - start) % plain.frames();
            for (begins, ends, key) in &notes {
                if *ends == place {
                    chain.note_off();
                }
                if *begins == place {
                    chain.note_on(*key);
                }
            }
            let read = frame - (frame - start) % every;
            values = std::array::from_fn(|parameter| plain.at(parameter, start, read));
        }
        let (left, right) = chain.tick(values);
        out.extend([left, right]);
    }
    Ok(out)
}

fn another_tempo(report: &mut Report) -> Result<(), String> {
    let mut slower = lines();
    slower.set_tempo(97.3)?;
    played(report, "at 97.3 beats a minute", &slower, 1)?;

    // The tempo changes inside a straight line and inside a bent one.
    let name = "with two changes of tempo";
    let mut song = lines();
    song.add_tempo(6 * PPQ + 13, 97.3)?;
    song.add_tempo(11 * PPQ, 150.0)?;
    let (rig, start) = played(report, name, &song, 1)?;

    let name = "the null test";
    let quiet = rig.control.stats().reduction_db == 0.0;
    report.check(
        format!("{name}: the limiter had nothing to do"),
        if quiet {
            Ok("0 dB".into())
        } else {
            Err(format!("{:?}", rig.control.stats()))
        },
    );
    let same = by_hand(&song, start, rig.frames(), 1)?;
    report.check(
        format!(
            "{name}: the engine's sound is a chain called by hand with plain arithmetic's values"
        ),
        check_null(&rig.sound, &same, NULL_DB),
    );
    report.check(
        format!("{name}: and it is sound"),
        if peak(&rig.sound) > 0.05 {
            Ok(format!("a peak of {:.3}", peak(&rig.sound)))
        } else {
            Err("silence".into())
        },
    );
    let stepped = by_hand(&song, start, rig.frames(), 64)?;
    report.check(
        format!("{name}: values that are read once in 64 frames are noticed"),
        check_noticed(check_null(&rig.sound, &stepped, NULL_DB)),
    );
    Ok(())
}

/// The demo's curves at twice the tempo: a round takes four seconds.
fn demo() -> Result<Song, String> {
    let mut song = Song::demo();
    song.set_tempo(240.0)?;
    Ok(song)
}

fn the_loops_end(report: &mut Report) -> Result<(), String> {
    let name = "the loop's end";
    let song = demo()?;
    let plain = Plain::of(&song)?;
    let mut rig = Rig::new(&song)?;
    let start = rig.control.play(0)?;
    let end = start + plain.frames();
    rig.render_to(end + plain.frames() / 2)?;
    // Three curves land on another value where the loop begins again, and the echo has a step before that.
    let step = start + plain.map.frame_at(3 * LENGTH / 4);
    for (parameter, at) in [(CUTOFF, end), (LEVEL, end), (ECHO, end), (ECHO, step)] {
        let id = id(parameter);
        let values = rig.values(parameter);
        let goes_to = plain.run(parameter, start, at..rig.frames(), 1);
        report.check(
            format!("{name}: the {id} jumps on frame {at} and is spread over {JUMP_MS} ms"),
            check_spread(&values, at, &goes_to),
        );
        let curve = plain.run(parameter, start, start..rig.frames(), 1);
        report.check(
            format!("{name}: the {id}'s curve alone, which jumps at once, is noticed"),
            check_noticed(check_spread(&curve, at - start, &goes_to)),
        );
    }
    // After the remainder of each jump, the value is the curve's again.
    for (from, to) in [
        (start + JUMP as u64, step),
        (step + JUMP as u64, end),
        (end + JUMP as u64, rig.frames()),
    ] {
        let mut said = String::new();
        for parameter in 0..PARAMETERS {
            let actual = &rig.values(parameter)[from as usize..to as usize];
            let expected = plain.run(parameter, start, from..to, 1);
            match check_near(parameter, actual, &expected) {
                Ok(text) => said = text,
                Err(text) => return Err(format!("frames {from} to {to}: {text}")),
            }
        }
        report.check(
            format!("{name}: from frame {from} to {to} every value is the curve's"),
            Ok(said),
        );
    }
    Ok(())
}

/// A curve need not begin at the loop's beginning or end at its end: the first point's value holds before it, and
/// the last one's to the end.
fn before_the_first_point(report: &mut Report) -> Result<(), String> {
    let name = "before the first point";
    let mut song = Song::flat();
    song.set_tempo(240.0)?;
    song.set_point(CUTOFF, 4 * PPQ + 1, 500.0, Curve::Exponential)?;
    song.set_point(CUTOFF, 8 * PPQ + 1, 2_000.0, Curve::Hold)?;
    song.set_point(PAN, 6 * PPQ + 1, 0.5, Curve::Hold)?;
    let plain = Plain::of(&song)?;
    let mut rig = Rig::new(&song)?;
    let start = rig.control.play(0)?;
    let end = start + plain.frames();
    rig.render_to(end + plain.frames() / 2)?;
    // The same curves, but each begins where its parameter rests and steps to its first point.
    let mut resting = song.clone();
    resting.set_point(CUTOFF, 0, song.rest(CUTOFF), Curve::Hold)?;
    resting.set_point(PAN, 0, song.rest(PAN), Curve::Hold)?;
    let resting = Plain::of(&resting)?;
    // Play takes each value to its place in 5 ms, and so does the loop's end.
    for (from, to) in [
        (start + JUMP as u64, end),
        (end + JUMP as u64, rig.frames()),
    ] {
        let near = |plain: &Plain| {
            let mut said = String::new();
            for parameter in 0..PARAMETERS {
                let actual = &rig.values(parameter)[from as usize..to as usize];
                said = check_near(parameter, actual, &plain.run(parameter, start, from..to, 1))?;
            }
            Ok(said)
        };
        report.check(
            format!("{name}: from frame {from} to {to} its value holds before it, and the last one's to the end"),
            near(&plain),
        );
        report.check(
            format!("{name}: a curve that rests until its first point is noticed"),
            check_noticed(near(&resting)),
        );
    }
    report.check(
        format!("{name}: on the frame of every point the value is the point's, to the bit"),
        check_points(&rig, &song, &plain, start),
    );
    Ok(())
}

fn a_hand(report: &mut Report) -> Result<(), String> {
    let name = "a hand";
    let song = lines();
    let until = 3 * u64::from(RATE);
    let mut alone = Rig::new(&song)?;
    alone.control.play(0)?;
    alone.render_to(until)?;

    let mut rig = Rig::new(&song)?;
    rig.control.play(0)?;
    rig.render_to(48_000)?;
    let took = rig.control.touch(CUTOFF, 500.0)?;
    rig.render_to(60_000)?;
    let moved = rig.control.touch(CUTOFF, 900.0)?;
    rig.render_to(96_000)?;
    let let_go = rig.control.release(CUTOFF)?;
    rig.render_to(until)?;

    let (with, without) = (rig.values(CUTOFF), alone.values(CUTOFF));
    let held = |from: u64, to: u64, value: f32| {
        let all = with[from as usize + JUMP..to as usize]
            .iter()
            .all(|v| *v == value);
        if all {
            Ok(format!("{value} Hz"))
        } else {
            Err(format!("not {value} Hz from frame {from} to {to}"))
        }
    };
    report.check(
        format!("{name}: it takes the cutoff, which stays where the hand is"),
        held(took, moved, 500.0),
    );
    report.check(
        format!("{name}: and goes where the hand goes"),
        held(moved, let_go, 900.0),
    );
    for (what, at, to) in [("taking", took, 500.0), ("moving", moved, 900.0)] {
        report.check(
            format!("{name}: {what} it makes no step"),
            check_spread(&with, at, &[to; JUMP]),
        );
    }
    report.check(
        format!("{name}: letting go makes no step"),
        check_spread(&with, let_go, &without[let_go as usize..]),
    );
    let after = let_go as usize + JUMP;
    report.check(
        format!("{name}: {JUMP_MS} ms after it lets go, the cutoff is where the curve has gone meanwhile, to the bit"),
        check_identical(&with[after..], &without[after..]),
    );
    for parameter in [LEVEL, PAN, ECHO] {
        report.check(
            format!("{name}: the {} never knew of it", id(parameter)),
            check_identical(&rig.values(parameter), &alone.values(parameter)),
        );
    }

    // A parameter that has no curve goes back to where it rests.
    let mut song = lines();
    while !song.points(ECHO).is_empty() {
        song.remove_point(ECHO, 0)?;
    }
    let mut rig = Rig::new(&song)?;
    rig.control.play(0)?;
    rig.render_to(48_000)?;
    let took = rig.control.touch(ECHO, 0.4)?;
    rig.render_to(72_000)?;
    let let_go = rig.control.release(ECHO)?;
    rig.render_to(120_000)?;
    let echo = rig.values(ECHO);
    let held = echo[took as usize + JUMP..let_go as usize]
        .iter()
        .all(|v| *v == 0.4);
    let back = echo[let_go as usize + JUMP..]
        .iter()
        .all(|v| *v == song.rest(ECHO));
    report.check(
        format!("{name}: an echo with no curve is where the hand holds it, and then where it rests again"),
        if held && back {
            Ok(format!("0.4, then {}", song.rest(ECHO)))
        } else {
            Err(format!("held: {held}, back: {back}"))
        },
    );
    report.check(
        format!("{name}: letting go of it makes no step"),
        check_spread(
            &echo,
            let_go,
            &vec![song.rest(ECHO); echo.len() - let_go as usize],
        ),
    );

    // A hand that cannot be.
    let no_number = rig.control.touch(CUTOFF, f32::NAN);
    let far = rig.control.touch(CUTOFF, 1e9)?;
    rig.render_to(far + 4_800)?;
    let top = TABLE[CUTOFF].high;
    let at_the_top = rig.values(CUTOFF)[far as usize + JUMP..]
        .iter()
        .all(|v| *v == top);
    report.check(
        format!("{name}: one that is no number is refused, and one beyond the range holds the range's end"),
        match no_number {
            Err(why) if at_the_top => Ok(format!("\"{why}\"; {top} Hz")),
            Err(_) => Err(format!("the cutoff is not {top} Hz")),
            Ok(_) => Err("a value that is no number was taken".into()),
        },
    );
    Ok(())
}

fn changed(report: &mut Report) -> Result<(), String> {
    let name = "changed while it plays";
    let old = lines();
    let until = 6 * u64::from(RATE);
    let mut alone = Rig::new(&old)?;
    alone.control.play(0)?;
    alone.render_to(until)?;

    // The level is on its way down to −12 dB. The point it goes to is moved to −24 dB.
    let mut song = old.clone();
    let mut rig = Rig::new(&song)?;
    let start = rig.control.play(0)?;
    rig.render_to(60_000)?;
    let target = song.points(LEVEL)[1];
    song.move_point(LEVEL, 1, target.at, -24.0)?;
    let moved = rig.control.apply(&song)?;
    let first = song.clone();
    // The pan gets a step: a point that holds its value until the next one.
    rig.render_to(120_000)?;
    let next = song.points(PAN)[2];
    song.set_point(PAN, next.at - 4 * PPQ, 0.3, Curve::Hold)?;
    let drawn = rig.control.apply(&song)?;
    rig.render_to(until)?;

    let (before, between, after) = (Plain::of(&old)?, Plain::of(&first)?, Plain::of(&song)?);
    let level = rig.values(LEVEL);
    let goes_to = between.run(LEVEL, start, moved..until, 1);
    report.check(
        format!("{name}: a point moved under the playhead makes no step"),
        check_spread(&level, moved, &goes_to),
    );
    let stretches = [
        (LEVEL, &before, start, moved),
        (LEVEL, &between, moved + JUMP as u64, until),
        (PAN, &before, start, drawn),
    ];
    for (parameter, plain, from, to) in stretches {
        let actual = &rig.values(parameter)[from as usize..to as usize];
        let expected = plain.run(parameter, start, from..to, 1);
        let id = id(parameter);
        report.check(
            format!("{name}: from frame {from} to {to} the {id} is the curve of that time"),
            check_near(parameter, actual, &expected),
        );
    }
    // The new step of the pan: it arrives on a line, holds, and jumps to the next point.
    let step = start + after.map.frame_at(next.at);
    let pan = rig.values(PAN);
    let goes_to = after.run(PAN, start, step..until, 1);
    report.check(
        format!("{name}: a step that was drawn in makes no step in the sound"),
        check_spread(&pan, step, &goes_to),
    );
    let from = drawn + JUMP as u64;
    let expected = after.run(PAN, start, from..step, 1);
    report.check(
        format!("{name}: and up to it the pan is the new curve"),
        check_near(PAN, &pan[from as usize..step as usize], &expected),
    );
    for parameter in [CUTOFF, ECHO] {
        report.check(
            format!("{name}: the {} goes on as it was", id(parameter)),
            check_near(parameter, &rig.values(parameter), &alone.values(parameter)),
        );
    }

    // Another tempo while it plays: the points that follow fall on the frames of the new tempo.
    let mut song = lines();
    let mut rig = Rig::new(&song)?;
    rig.control.play(0)?;
    rig.render_to(48_000)?;
    song.set_tempo(90.0)?;
    let from = rig.control.apply(&song)?;
    let tick = rig.control.tick_at(from).ok_or("it does not play")?;
    rig.render_to(4 * u64::from(RATE))?;
    let map = song.tempo_map(RATE)?;
    let mut said = String::new();
    for parameter in 0..PARAMETERS {
        let point = song.points(parameter)[1];
        let frame = from + map.frame_at(point.at) - map.frame_at(tick);
        let want = if parameter == LEVEL {
            cantrips::gain::db_to_gain(point.value)
        } else {
            point.value
        };
        let got = rig.values(parameter)[frame as usize];
        if got.to_bits() != want.to_bits() {
            return Err(format!(
                "the {} is {got} on frame {frame}, not {want}",
                id(parameter)
            ));
        }
        said = format!("the {}'s on frame {frame}", id(parameter));
    }
    report.check(
        format!("{name}: at a new tempo the next points are on their new frames, to the bit"),
        Ok(said),
    );
    Ok(())
}

fn stop_and_play(report: &mut Report) -> Result<(), String> {
    let name = "stop and play";
    let song = lines();
    let plain = Plain::of(&song)?;
    let mut rig = Rig::new(&song)?;
    let outside = [rig.control.play(LENGTH), rig.control.play(-1)];
    report.check(
        format!("{name}: it does not play from a place outside the loop"),
        match &outside {
            [Err(why), Err(_)] => Ok(format!("\"{why}\"")),
            _ => Err("it was taken".into()),
        },
    );
    rig.control.play(0)?;
    rig.render_to(72_000)?;
    let stopped = rig.control.stop()?;
    rig.render_to(72_000 + 7 * u64::from(RATE))?;
    let stay = (0..PARAMETERS).all(|parameter| {
        let values = &rig.values(parameter)[stopped as usize..];
        values.iter().all(|value| *value == values[0])
    });
    report.check(
        format!("{name}: the curves stop with the song, each where it is"),
        if stay {
            Ok(format!("from frame {stopped}"))
        } else {
            Err("a value went on".into())
        },
    );
    let tail = peak(&rig.sound[2 * (stopped as usize + 6 * RATE as usize)..]);
    report.check(
        format!("{name}: the sound dies away"),
        if tail < 1e-5 {
            Ok(format!("{tail:.1e} after six seconds"))
        } else {
            Err(format!("{tail:.1e} after six seconds"))
        },
    );
    // Play from the third bar: every value goes to its curve there, and is on it after the remainder.
    let from = 8 * PPQ;
    let again = rig.control.play(from)?;
    rig.render_to(again + u64::from(RATE))?;
    let start = again - plain.map.frame_at(from);
    for parameter in 0..PARAMETERS {
        let values = rig.values(parameter);
        let goes_to = plain.run(parameter, start, again..rig.frames(), 1);
        report.check(
            format!(
                "{name}: the {} goes to its curve without a step",
                id(parameter)
            ),
            check_spread(&values, again, &goes_to),
        );
        let first = again + JUMP as u64;
        let expected = plain.run(parameter, start, first..rig.frames(), 1);
        report.check(
            format!("{name}: and is on it {JUMP_MS} ms later"),
            check_near(parameter, &values[first as usize..], &expected),
        );
    }
    Ok(())
}

/// Three seconds with everything in them: a jump at the loop's end is still to come, a hand takes the pan and lets
/// it go, and a point is moved. Each thing is done after the same frame, whatever the blocks are.
fn performance(sizes: &[usize], wake: usize) -> Result<Vec<f32>, String> {
    let mut song = demo()?;
    let mut rig = Rig::with(&song, sizes, wake)?;
    rig.control.play(0)?;
    rig.render_to(24_000)?;
    rig.control.touch(PAN, 0.6)?;
    rig.render_to(48_000)?;
    rig.control.release(PAN)?;
    rig.render_to(72_000)?;
    song.move_point(CUTOFF, 0, PPQ, 900.0)?;
    rig.control.apply(&song)?;
    rig.render_to(5 * u64::from(RATE))?;
    match rig.control.stats().trouble {
        0 => Ok(rig.sound),
        trouble => Err(format!("{trouble} events came late")),
    }
}

fn block_sizes(report: &mut Report) -> Result<(), String> {
    let even = performance(&[BLOCK], 1)?;
    let sizes = [
        ("1", &[1][..]),
        ("64", &[64][..]),
        ("128", &[128][..]),
        ("mixed sizes", &[1, 7, 255, 256, 31][..]),
    ];
    for (label, sizes) in sizes {
        report.check(
            format!("block sizes: {label} gives the same sound as 256, to the bit"),
            check_identical(&performance(sizes, 1)?, &even),
        );
    }
    let sides = deinterleave(&even, 2);
    let differ = sides[0] != sides[1] && peak(&even) > 0.05;
    report.check(
        "block sizes: and it is sound, with a left and a right",
        if differ {
            Ok(format!("a peak of {:.3}", peak(&even)))
        } else {
            Err("nothing to compare".into())
        },
    );
    Ok(())
}

/// A device asks for blocks of its own size, and the control side wakes when the system lets it. Here: blocks of 128
/// frames, and a control side that is awake for every eighth of them, which is every 21 ms.
fn as_a_device(report: &mut Report) -> Result<(), String> {
    let offline = performance(&[BLOCK], 1)?;
    report.check(
        "as a device calls it: blocks of 128 and a control side awake every 21 ms give the offline render, to the bit",
        check_identical(&performance(&[128], 8)?, &offline),
    );
    Ok(())
}

/// Once it plays, nothing allocates: not the callback, and not the control side unless the curves are changed.
fn allocations(report: &mut Report) -> Result<(), String> {
    let (mut renderer, mut control) = engine::offline(false, RATE, BLOCK as u32)?;
    // As many points as there can be, each a step away from its neighbours.
    let mut song = Song::flat();
    song.set_tempo(240.0)?;
    for (parameter, row) in TABLE.iter().enumerate() {
        for place in 0..MOST_POINTS {
            let at = LENGTH * place as Ticks / MOST_POINTS as Ticks;
            let value = if place % 2 == 0 { row.low } else { row.high };
            let curve = [Curve::Linear, Curve::Hold][place / 2 % 2];
            song.set_point(parameter, at, value, curve)?;
        }
    }
    control.apply(&song)?;
    control.play(0)?;
    let mut block = vec![0.0f32; 2 * BLOCK];
    let mut run = |blocks: usize| -> Result<(), String> {
        for number in 0..blocks {
            match number % 100 {
                10 => drop(control.touch(number / 100 % PARAMETERS, 0.3)?),
                60 => drop(control.release(number / 100 % PARAMETERS)?),
                _ => {}
            }
            control.pump()?;
            renderer.render(&mut block);
        }
        Ok(())
    };
    run(1_000)?;
    let watch = AllocWatch::start();
    run(4_000)?;
    let outcome = watch.check_none();
    report.check(
        "allocations: none in 21 s of the fullest curves and a hand on each",
        outcome,
    );
    let stats = control.stats();
    report.check(
        "allocations: and it was playing",
        if stats.frames == 5_000 * BLOCK as u64 && stats.trouble == 0 {
            Ok(format!("{} frames", stats.frames))
        } else {
            Err(format!("{stats:?}"))
        },
    );
    Ok(())
}
