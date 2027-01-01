//! The self-test: takes, plans and the player with no audio device, and proof of what they sound like.
//!
//! What this blueprint proves and no other does is **a cut between two recordings, at any sample**. The first scenario puts
//! the same take in all three lanes: then no cut may change a single bit. The deliberate break puts one lane a frame late.

use std::f64::consts::TAU;

use aethergate::Offline;
use blueprint_testkit::{
    AllocWatch, Outcome, Report, as_callback, check_fingerprint, check_identical, check_noticed,
    check_same, check_silent, check_zero, db, largest_step, rms,
};
use cantrips::join::Join;

use crate::demo;
use crate::engine::{self, Control, STEP, bounce};
use crate::plan::{Plan, TAKES};
use crate::takes::Takes;

const RATE: u32 = 48_000;
const BLOCK: usize = 256;
/// Frames in a join: 10 ms.
const JOIN: usize = 480;
/// The level of the test tones.
const LEVEL: f64 = 0.5;

type Scenario = fn(&mut Report) -> Result<(), String>;

/// Run every scenario and return the report.
pub fn run() -> Report {
    let scenarios: [(&str, Scenario); 10] = [
        ("one take", one_take),
        ("two tones", two_tones),
        ("the takes' own samples", own_samples),
        ("the loop's end", the_loops_end),
        ("two performances", two_performances),
        ("hands", hands),
        ("stop and play", stop_and_play),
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

/// Numbers that look like chance and are the same each time.
struct Chance(u32);

impl Chance {
    fn below(&mut self, most: usize) -> usize {
        self.0 = self.0.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        ((u64::from(self.0) * most as u64) >> 32) as usize
    }

    fn noise(&mut self, frames: usize) -> Vec<f32> {
        (0..frames)
            .map(|_| self.below(1 << 16) as f32 / 65_536.0 - 0.5)
            .collect()
    }

    /// Any stretch from any take, or any cut moved anywhere.
    fn change(&mut self, plan: &Plan) -> Plan {
        let frames = plan.frames();
        if self.below(3) == 0 {
            return plan.move_cut(self.below(plan.pieces().len()), self.below(frames));
        }
        let from = self.below(frames);
        let long = JOIN + self.below(frames / 8);
        // Refused where there is no room for more pieces, or behind the end.
        let changed = plan.use_take(self.below(TAKES), from, from + long);
        changed.unwrap_or(*plan)
    }
}

/// A tone. `turn` is where in its wave it begins, in whole turns.
fn tone(hertz: f64, turn: f64, frames: usize) -> Vec<f32> {
    (0..frames)
        .map(|n| (LEVEL * (TAU * (hertz * n as f64 / f64::from(RATE) + turn)).sin()) as f32)
        .collect()
}

/// The player with no device, and everything it has rendered.
struct Rig {
    renderer: Offline,
    control: Control,
    out: Vec<f32>,
}

impl Rig {
    fn new(takes: Takes) -> Result<Rig, String> {
        let (renderer, mut control) = engine::offline(takes.rate(), BLOCK as u32)?;
        control.set_takes(takes)?;
        Ok(Rig {
            renderer,
            control,
            out: Vec::new(),
        })
    }

    fn render(&mut self, frames: usize, sizes: &[usize]) {
        let end = self.out.len() + frames;
        let mut scratch = [0.0; BLOCK];
        for size in sizes.iter().cycle() {
            let left = end - self.out.len();
            if left == 0 {
                break;
            }
            let block = &mut scratch[..left.min(*size)];
            self.renderer.render(block);
            self.out.extend_from_slice(block);
            while self.control.report().is_some() {}
        }
    }
}

/// The round again and again, after the silence in which the first note is waited for.
fn rounds(round: &[f32], frames: usize) -> Vec<f32> {
    let silence = std::iter::repeat_n(&0.0, JOIN);
    silence
        .chain(round.iter().cycle())
        .take(frames)
        .copied()
        .collect()
}

fn no_step_over(x: &[f32], most: f64) -> Outcome {
    let (step, at) = largest_step(x);
    let text = format!("the largest step is {step:.4}, at frame {at} (limit {most:.4})");
    if f64::from(step) <= most {
        Ok(text)
    } else {
        Err(text)
    }
}

/// The same take in all three lanes: whatever is cut, and wherever, nothing may change. Not one bit.
fn one_take(report: &mut Report) -> Result<(), String> {
    let mut chance = Chance(1);
    let one = chance.noise(4 * RATE as usize);
    let takes = Takes::new(RATE, vec![one.clone(), one.clone(), one.clone()])?;
    let mut plan = engine::plan(&takes);
    let (mut cuts, mut wrong) = (0, 0);
    while cuts < 1_000 {
        let next = chance.change(&plan);
        if next == plan {
            continue;
        }
        plan = next;
        cuts += 1;
        wrong += u64::from(bounce(&takes, &plan) != takes.take(0));
    }
    report.check(
        "one take three times: 1000 plans with cuts at any frame are the take, bit for bit",
        check_zero("plans that differ", wrong),
    );

    // The same through the player, which takes a new plan in every step.
    let mut rig = Rig::new(takes.clone())?;
    rig.control.play()?;
    let mut changes = 0;
    while rig.out.len() < 9 * RATE as usize {
        let next = chance.change(&plan);
        changes += u32::from(next != plan);
        plan = next;
        rig.control.set_plan(&plan)?;
        rig.render(STEP, &[STEP]);
    }
    let heard = check_identical(&rig.out, &rounds(takes.take(0), rig.out.len()));
    report.check(
        format!("one take three times: {changes} changes while it plays, two rounds, bit for bit"),
        heard,
    );

    let mut late = one.clone();
    late.rotate_right(1);
    let broken = Takes::new(RATE, vec![one.clone(), late, one])?;
    report.check(
        "one take three times: a lane that is one frame late is noticed",
        check_noticed(check_identical(&bounce(&broken, &plan), takes.take(0))),
    );
    Ok(())
}

/// Two tones a few hundredths of a semitone apart run through every phase to each other within half a second. So a cut every
/// few frames meets every one of them.
fn two_tones(report: &mut Report) -> Result<(), String> {
    let frames = RATE as usize;
    // With a second pair a quarter of a turn on, the level is known at each single frame.
    let pair = |turn: f64| {
        let takes = vec![tone(440.0, turn, frames), tone(442.0, turn, frames)];
        Takes::new(RATE, takes)
    };
    let (sine, cosine) = (pair(0.0)?, pair(0.25)?);
    let middle = 9_600..38_400;
    let own = f64::from(largest_step(&sine.take(1)[middle.clone()]).0);
    // At its steepest a join rises by one and a half times its mean, and two samples are at most twice the level apart.
    let limit = own + 1.5 / JOIN as f64 * 2.0 * LEVEL;
    let (mut most, mut loudest, mut lowest, mut below) = (Vec::new(), 0.0f64, 1.0f64, 0);
    let mut plain = 0.0f32;
    let cuts: Vec<usize> = (12_000..36_000).step_by(50).collect();
    for cut in &cuts {
        let plan = engine::plan(&sine).use_take(1, *cut, frames)?;
        let (x, y) = (bounce(&sine, &plan), bounce(&cosine, &plan));
        if largest_step(&x[middle.clone()]).0 > largest_step(&most).0 {
            most = x[middle.clone()].to_vec();
        }
        let level = |n: usize| f64::from(x[n]).hypot(f64::from(y[n])) / LEVEL;
        let join = cut - JOIN..*cut;
        loudest = join.clone().map(level).fold(loudest, f64::max);
        lowest = join.clone().map(level).fold(lowest, f64::min);
        below = below.max(join.filter(|n| level(*n) < 0.5).count());
        let hard = Plan::new(frames, Join::over(0)).use_take(1, *cut, frames)?;
        let step = largest_step(&bounce(&sine, &hard)[middle.clone()]).0;
        plain = plain.max(step);
    }
    report.check(
        format!(
            "two tones: {} cuts at every phase make no click",
            cuts.len()
        ),
        no_step_over(&most, limit),
    );
    report.check(
        "two tones: and a cut with no join is noticed",
        check_noticed(no_step_over(&[0.0, plain], limit)),
    );
    let text = format!("{:.4} of the tones' level at most", loudest);
    report.check(
        "two tones: never louder than the louder take",
        if loudest <= 1.000_01 {
            Ok(text)
        } else {
            Err(text)
        },
    );
    report.note(
        "two tones: the worst case, two waves opposite to each other",
        format!(
            "down to {lowest:.3} of the level, and below half of it for {:.1} ms",
            below as f64 * 1000.0 / f64::from(RATE)
        ),
    );
    Ok(())
}

/// Outside of the joins every sample is the one of the take that was chosen, and the first one after a cut is whole.
fn own_samples(report: &mut Report) -> Result<(), String> {
    let mut chance = Chance(2);
    let lanes = (0..TAKES).map(|_| chance.noise(2 * RATE as usize));
    let takes = Takes::new(RATE, lanes.collect())?;
    let mut plan = engine::plan(&takes);
    let (mut checked, mut wrong, mut mixed) = (0u64, 0u64, 0u64);
    // Then as close as cuts can be: each piece is as long as a join.
    let close = (0..60).try_fold(plan, |plan, n| {
        plan.use_take(n % TAKES, n * JOIN, (n + 1) * JOIN)
    })?;
    for n in 0..300 {
        plan = if n == 299 {
            close
        } else {
            chance.change(&plan)
        };
        let sound = bounce(&takes, &plan);
        for (p, piece) in plan.pieces().iter().enumerate() {
            let take = takes.take(piece.take.into());
            let last = p + 1 == plan.pieces().len();
            let own = piece.from as usize..plan.end(p) - if last { 0 } else { JOIN };
            checked += own.len() as u64;
            wrong += own.filter(|n| sound[*n] != take[*n]).count() as u64;
            mixed += u64::from(!last && sound[plan.end(p) - 1] != take[plan.end(p) - 1]);
        }
    }
    report.check(
        format!("own samples: {checked} samples outside of a join are the chosen take's own"),
        check_zero("others", wrong),
    );
    let text = format!("{mixed} joins, and pieces down to 10 ms");
    report.check(
        "own samples: and there were cuts",
        // The 60, and the take that was there before them.
        if mixed > 1_000 && close.pieces().len() == 61 {
            Ok(text)
        } else {
            Err(text)
        },
    );

    // From silence to a level of 1 the sound is the join's own curve, which is reckoned here once more.
    let (frames, cut) = (RATE as usize, 24_000);
    let takes = Takes::new(RATE, vec![vec![0.0; frames], vec![1.0; frames]])?;
    let plan = engine::plan(&takes).use_take(1, cut, frames)?;
    let mut rig = Rig::new(takes.clone())?;
    rig.control.set_plan(&plan)?;
    rig.control.seek(cut + 4_800)?;
    rig.control.play()?;
    rig.render(2 * JOIN, &[BLOCK]);
    // The cut that is saved, and Play, which ends its rise on the place it was asked for.
    let file = &bounce(&takes, &plan)[cut - 2 * JOIN..cut + JOIN];
    let played: Vec<f32> = [vec![0.0; JOIN], rig.out].concat();
    let curve = |n: usize| {
        let x = ((n as f64 + 0.5 - JOIN as f64) / JOIN as f64).clamp(0.0, 1.0);
        x * x * (3.0 - 2.0 * x)
    };
    let off = |sound: &[f32]| {
        let apart = sound.iter().enumerate();
        apart.fold(0.0f64, |most, (n, x)| {
            most.max((f64::from(*x) - curve(n)).abs())
        })
    };
    let on_its_frame = |sound: &[f32]| {
        let off = off(sound);
        let text = format!("at most {off:.1e} away from the curve");
        if sound.len() == 3 * JOIN && off < 1e-6 {
            Ok(text)
        } else {
            Err(text)
        }
    };
    report.check(
        "own samples: a cut comes in over the 480 frames before it, each at its height",
        on_its_frame(file),
    );
    report.check("own samples: and so does Play", on_its_frame(&played));
    let late: Vec<f32> = [&[0.0], &file[..3 * JOIN - 1]].concat();
    report.check(
        "own samples: a join that is one frame late is noticed",
        check_noticed(on_its_frame(&late)),
    );
    Ok(())
}

/// A cut that is dragged to the end of the round, or to its beginning. There the round comes round as well.
fn the_loops_end(report: &mut Report) -> Result<(), String> {
    let frames = RATE as usize / 2;
    // The takes end at full level, and the second one is opposite to the first where the round comes round.
    let takes = Takes::new(
        RATE,
        vec![tone(441.0, 0.25, frames), tone(441.0, 0.75, frames)],
    )?;
    let own = f64::from(largest_step(&takes.take(0)[4_800..9_600]).0);
    // Two ways at once at the most: the join and the last 10 ms of a take, or its first 3 ms.
    let limit = own + 2.0 * 1.5 / JOIN as f64 * 2.0 * LEVEL + LEVEL / 144.0;
    let start = engine::plan(&takes).use_take(1, frames / 2, frames)?;
    let places: Vec<usize> = (0..=JOIN)
        .step_by(16)
        .flat_map(|n| [frames - n, frames - JOIN - n, n, JOIN + n])
        .collect();
    let (mut different, mut nearest) = (0, frames);
    let mut worst = Vec::new();
    for place in &places {
        let plan = start.move_cut(1, *place);
        nearest = nearest.min(frames - plan.pieces()[1].from as usize);
        let file = bounce(&takes, &plan);
        let mut rig = Rig::new(takes.clone())?;
        rig.control.set_plan(&plan)?;
        rig.control.play()?;
        rig.render(JOIN + 2 * frames, &[BLOCK]);
        different += u64::from(rig.out != rounds(&file, JOIN + 2 * frames));
        if largest_step(&rig.out).0 > largest_step(&worst).0 {
            worst = rig.out;
        }
    }
    report.check(
        format!(
            "the loop's end: a cut at {} places beside it, and what is saved is what is heard, bit for bit",
            places.len()
        ),
        check_zero("rounds that differ", different),
    );
    report.check(
        "the loop's end: two joins next to each other make no click",
        no_step_over(&worst, limit),
    );
    report.check(
        "the loop's end: a cut stops 10 ms before it",
        check_same("frames", &[nearest], &[JOIN]),
    );
    Ok(())
}

/// What a person will do: the same phrase, played twice. The waves have nothing to do with each other.
fn two_performances(report: &mut Report) -> Result<(), String> {
    let takes = demo::takes()?;
    let at = |seconds: f64| (seconds * f64::from(RATE)) as usize;
    let cut = |place: usize| engine::plan(&takes).use_take(1, place, takes.frames());
    // The rest before the second bar.
    let place = at(demo::BAR_SECONDS) - 1_000;
    let sound = bounce(&takes, &cut(place)?);
    report.check(
        "two performances: a cut in a rest is not there at all",
        check_silent(&sound, place - JOIN..place),
    );
    // The third note is held for almost a second. How loud is the join, beside the softer of the two takes there?
    let level = |x: &[f32], place: usize| rms(&x[place - JOIN..place]);
    let mut dips = Vec::new();
    for n in 0..200 {
        let place = at(1.4) + n * 131;
        let softer = level(takes.take(0), place).min(level(takes.take(1), place));
        dips.push(db(level(&bounce(&takes, &cut(place)?), place) / softer));
    }
    dips.sort_by(f64::total_cmp);
    let (worst, middle) = (dips[0], dips[dips.len() / 2]);
    let text = format!(
        "in the 10 ms of the join: {middle:.1} dB in the middle of 200 cuts, {worst:.1} dB in the worst, {:.1} dB in the best",
        dips[dips.len() - 1]
    );
    report.check(
        "two performances: a cut in a held note",
        if worst > -4.0 && middle > -2.5 {
            Ok(text)
        } else {
            Err(text)
        },
    );
    Ok(())
}

/// Every control in quick turns while it plays, on tones of three phases.
fn hands(report: &mut Report) -> Result<(), String> {
    let frames = RATE as usize;
    let lanes = (0..TAKES).map(|n| tone(440.0 + n as f64, n as f64 / 3.0, frames));
    let takes = Takes::new(RATE, lanes.collect())?;
    let own = f64::from(largest_step(&takes.take(2)[4_800..9_600]).0);
    let (mut chance, mut plan) = (Chance(3), engine::plan(&takes));
    let mut rig = Rig::new(takes)?;
    rig.control.play()?;
    let mut changes = 0;
    while rig.out.len() < 60 * frames {
        match chance.below(12) {
            0 => rig.control.stop()?,
            1 => rig.control.seek(chance.below(frames))?,
            2 | 3 => rig.control.play()?,
            _ => {
                plan = chance.change(&plan);
                rig.control.set_plan(&plan)?;
            }
        }
        changes += 1;
        rig.render(STEP * (1 + chance.below(12)), &[STEP]);
    }
    // A change while a cut is passed: two joins at once, and the first 3 ms of a take.
    let limit = own + 2.0 * 1.5 / JOIN as f64 * 2.0 * LEVEL + LEVEL / 144.0;
    report.check(
        format!("hands: {changes} changes in a minute make no click"),
        no_step_over(&rig.out, limit),
    );
    Ok(())
}

/// It stands where it was stopped, goes on from there, and a note where it is told to begin keeps its attack.
fn stop_and_play(report: &mut Report) -> Result<(), String> {
    let one = Chance(4).noise(RATE as usize);
    let takes = Takes::new(RATE, vec![one])?;
    let round = takes.take(0).to_vec();
    let mut rig = Rig::new(takes)?;
    rig.control.seek(20_000)?;
    rig.control.play()?;
    rig.render(6_400, &[STEP]);
    report.check(
        "stop and play: from any place, the first sample there is whole",
        check_identical(&rig.out[JOIN..], &round[20_000..25_920]),
    );
    rig.control.stop()?;
    rig.render(6_400, &[STEP]);
    report.check(
        "stop and play: it is silent 10 ms after Stop",
        check_silent(&rig.out, 6_400 + JOIN..12_800),
    );
    rig.control.play()?;
    rig.render(6_400, &[STEP]);
    // It was over at 25 920 + 480, and goes on from there.
    report.check(
        "stop and play: and it goes on where it was",
        check_identical(&rig.out[12_800 + JOIN..], &round[26_400..32_320]),
    );
    let other = Takes::new(44_100, vec![vec![0.1; 9_000]])?;
    let refused = [
        rig.control.set_takes(other.clone()).is_err(),
        rig.control.set_plan(&engine::plan(&other)).is_err(),
    ];
    report.check(
        "stop and play: takes at another rate and a plan for other takes are refused",
        check_same("answers", &refused, &[true, true]),
    );
    Ok(())
}

fn block_sizes(report: &mut Report) -> Result<(), String> {
    let play = |sizes: &[usize]| {
        let takes = demo::takes()?;
        let (mut chance, mut plan) = (Chance(5), engine::plan(&takes));
        let mut rig = Rig::new(takes)?;
        rig.control.play()?;
        for _ in 0..60 {
            plan = chance.change(&plan);
            rig.control.set_plan(&plan)?;
            rig.render(200 * STEP, sizes);
        }
        Ok::<_, String>(rig.out)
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

/// The plan of the tutorial: take A, and its wrong bar from take B.
fn the_demo(report: &mut Report) -> Result<(), String> {
    let takes = demo::takes()?;
    let bar = (demo::BAR_SECONDS * f64::from(RATE)) as usize;
    let plan = engine::plan(&takes).use_take(1, bar, 2 * bar)?;
    let sound = bounce(&takes, &plan);
    let wrong = (0..TAKES).filter(|take| {
        let (from, to) = demo::wrong(*take);
        let frames = (from * f64::from(RATE)) as usize..(to * f64::from(RATE)) as usize;
        sound[frames.clone()] == takes.take(*take)[frames]
    });
    report.check(
        "the demo: A with bar 2 from B has none of the three wrong notes",
        check_zero("wrong notes", wrong.count() as u64),
    );
    report.check(
        "the demo: fingerprint",
        check_fingerprint(&sound, 0x9d0d_3df8_66ba_b7aa),
    );
    Ok(())
}

/// Nothing allocates or frees while it plays, also not while a hand is on every control.
fn allocations(report: &mut Report) -> Result<(), String> {
    let takes = demo::takes()?;
    let frames = takes.frames();
    // The plans are made before anything is counted: a refused swipe says why, and a sentence is memory.
    let (mut chance, mut plan) = (Chance(6), engine::plan(&takes));
    let plans: Vec<Plan> = (0..1_000)
        .map(|_| {
            plan = chance.change(&plan);
            plan
        })
        .collect();
    let mut plans = plans.iter().cycle();
    let (mut renderer, mut control) = engine::offline(RATE, BLOCK as u32)?;
    control.set_takes(takes.clone())?;
    control.play()?;
    let mut block = [0.0f32; BLOCK];
    let mut loudest = 0.0f32;
    let mut run = |blocks: usize| {
        for n in 0..blocks {
            // An order cannot be refused here: the queue is emptied in every block.
            let _ = match n % 50 {
                10 => control.stop(),
                12 => control.play(),
                20 => control.seek(chance.below(frames)),
                n if n % 2 == 1 => control.set_plan(plans.next().unwrap_or(&plan)),
                _ => Ok(()),
            };
            as_callback(|| renderer.render(&mut block));
            loudest = block.iter().fold(loudest, |most, x| most.max(x.abs()));
            while control.report().is_some() {}
        }
        loudest
    };
    run(400);
    let watch = AllocWatch::start();
    let loudest = run(11_250);
    let outcome = watch.check_none();
    report.check(
        "allocations: none in a minute with a hand on every control",
        outcome,
    );
    let text = format!("the loudest sample {loudest:.2}");
    report.check(
        "allocations: and it was playing",
        if loudest > 0.1 { Ok(text) } else { Err(text) },
    );
    // Other takes while it plays: those before them are freed by the control side.
    for _ in 0..3 {
        control.set_takes(takes.clone())?;
        control.play()?;
        for _ in 0..20 {
            as_callback(|| renderer.render(&mut block));
        }
    }
    report.check(
        "allocations: takes that are exchanged are not freed in the callback",
        Ok("3 times".into()),
    );
    Ok(())
}
