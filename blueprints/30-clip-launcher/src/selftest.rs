//! The self-test: the whole launcher, run with no audio device, and proof of what it rendered.
//!
//! 1. **On its bar, to the frame**, which is what this blueprint proves and no other does: a clip that you start while
//!    others play begins on exactly the frame that the next bar begins on. At odd tempos and sample rates that frame is
//!    worked out here once more, with whole numbers and without Orrery. The deliberate break expects one frame more.
//! 2. **Loops of different lengths stay together**, round after round.
//! 3. **No click**, however late you press.
//! 4. **What is saved is what was heard.**

use std::sync::Arc;

use aethergate::Offline;
use blueprint_testkit::{
    AllocWatch, Outcome, Report, check_fingerprint, check_identical, check_noticed, check_same,
    check_silent, check_zero, largest_step, peak,
};

use crate::engine::{self, Act, Control, What};
use crate::loops::{self, RATE, TEMPO};
use crate::performance::{DEMO, Performance, Replay, SampleFormat, Saving};
use crate::set::{Clock, Loop, SCENES, Set, TRACKS};

const BLOCK: usize = 256;

type Scenario = fn(&mut Report) -> Result<(), String>;

/// Run every scenario and return the report.
pub fn run() -> Report {
    let scenarios: [(&str, Scenario); 9] = [
        ("on its bar", on_its_bar),
        ("round and round", round_and_round),
        ("a scene", a_scene),
        ("waiting", waiting),
        ("late hands", late_hands),
        ("saved", saved),
        ("block sizes", block_sizes),
        ("the loops", the_loops),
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

/// A clip in the grid.
fn clip(track: usize, scene: usize) -> Act {
    Act::Clip { track, scene }
}

/// Numbers that are the same every time, below `most`.
fn dice(seed: &mut u32, most: u64) -> u64 {
    *seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
    u64::from(*seed >> 8) % most
}

/// A set of noise, so that every frame of every clip is different from every other. The first track is silent: it keeps
/// the bars going. The clip of a scene lasts one bar more than that of the scene before.
fn noise(rate: u32, tempo: f64) -> Result<Set, String> {
    let clock = Clock::new(rate, tempo)?;
    let mut seed = 7;
    let cells = std::array::from_fn(|track| {
        std::array::from_fn(|scene| {
            let bars = scene as u32 + 1;
            let mut side = || {
                let level = if track == 0 { 0.0 } else { 0.1 };
                (0..clock.bar(u64::from(bars)))
                    .map(|_| level * (1.0 + dice(&mut seed, 1_000) as f32 / 1_000.0))
                    .collect()
            };
            Some(Loop {
                name: format!("{track} {scene}"),
                bars,
                sides: [side(), side()],
            })
        })
    });
    Set::new(clock, cells)
}

/// The engine with no device, and everything it has rendered and reported so far.
struct Rig {
    renderer: Offline,
    control: Control,
    set: Arc<Set>,
    left: Vec<f32>,
    right: Vec<f32>,
    reports: Vec<engine::Report>,
    performance: Performance,
}

impl Rig {
    fn new(set: Arc<Set>) -> Result<Rig, String> {
        let (renderer, mut control) = engine::offline(set.clock().rate(), BLOCK as u32)?;
        control.use_set(Arc::clone(&set))?;
        Ok(Rig {
            renderer,
            control,
            set,
            left: Vec::new(),
            right: Vec::new(),
            reports: Vec::new(),
            performance: Performance::default(),
        })
    }

    /// Render up to an output frame.
    fn to(&mut self, frame: u64, sizes: &[usize]) {
        let mut scratch = [0.0; 2 * BLOCK];
        for size in sizes.iter().cycle() {
            let left = (frame as usize).saturating_sub(self.left.len());
            if left == 0 {
                break;
            }
            let block = &mut scratch[..2 * left.min(*size)];
            self.renderer.render(block);
            for [l, r] in block.as_chunks::<2>().0 {
                self.left.push(*l);
                self.right.push(*r);
            }
            while let Some(report) = self.control.report() {
                self.performance.hear(&report);
                self.reports.push(report);
            }
        }
    }

    fn press(&mut self, act: Act) -> Result<(), String> {
        Ok(self.control.press(act)?)
    }

    /// The frames on which a track's clips began, started by hand or not.
    fn begun(&self, wanted: usize, by_hand: bool) -> Vec<u64> {
        let began = |report: &engine::Report| match report.what {
            What::Began { track, first, .. } => track == wanted && (first || !by_hand),
            _ => false,
        };
        let reports = self.reports.iter().filter(|report| began(report));
        reports.map(|report| report.frame).collect()
    }
}

/// The frame a bar begins on, with whole numbers only: 4 beats of 60 seconds, divided by the tempo, and rounded up.
fn bar_by_hand(bar: u64, rate: u32, tempo: f64) -> u64 {
    let thousandths = (tempo * 1_000.0).round() as u64;
    (bar * 240 * u64::from(rate) * 1_000).div_ceil(thousandths)
}

const TEMPOS: [f64; 6] = [61.7, 89.999, 97.3, 120.0, 133.333, 174.6];
const RATES: [u32; 5] = [22_050, 44_100, 48_000, 88_200, 96_000];

fn on_its_bar(report: &mut Report) -> Result<(), String> {
    let (mut told, mut wanted, mut wrong) = (Vec::new(), Vec::new(), Vec::new());
    let mut seed = 3;
    for tempo in TEMPOS {
        for rate in RATES {
            let set = Arc::new(noise(rate, tempo)?);
            let mut rig = Rig::new(Arc::clone(&set))?;
            // The bars are counted from the first clip, and that is at any time.
            let origin = 1 + dice(&mut seed, 9_999);
            rig.to(origin, &[BLOCK]);
            rig.press(clip(0, 0))?;
            let mut heard = 0..0;
            for bar in 1..=4 {
                // Somewhere in the bar before. The same clip again begins at its beginning.
                let before = origin + bar_by_hand(bar - 1, rate, tempo);
                let long = bar_by_hand(1, rate, tempo) - 2_000;
                rig.to(before + 1 + dice(&mut seed, long), &[BLOCK, 97, 31]);
                rig.press(clip(1, 1))?;
                let start = origin + bar_by_hand(bar, rate, tempo);
                wanted.push(start);
                heard = start as usize..start as usize + 2_000;
                rig.to(heard.end as u64, &[BLOCK, 97, 31]);
                let sound = set.cell(1, 1).map(|cell| &cell.sides[0][..2_000]);
                if Some(&rig.left[heard.clone()]) != sound {
                    wrong.push(format!("bar {bar} at {tempo} and {rate} Hz"));
                }
            }
            told.extend(rig.begun(1, true));
            let first = wanted[wanted.len() - 4] as usize;
            if rig.left[..first].iter().any(|x| *x != 0.0) || heard.is_empty() {
                wrong.push(format!("sound before bar 1 at {tempo} and {rate} Hz"));
            }
        }
    }
    let (tempos, rates) = (TEMPOS.len(), RATES.len());
    report.check(
        format!("on its bar: {tempos} tempos at {rates} sample rates, the frame it begins on is the bar's"),
        check_same("starts", &told, &wanted),
    );
    report.check(
        "on its bar: and from that frame on the samples are the clip's",
        if wrong.is_empty() {
            Ok(format!("{} starts", wanted.len()))
        } else {
            Err(wrong.join(", "))
        },
    );
    let late: Vec<u64> = wanted.iter().map(|frame| frame + 1).collect();
    report.check(
        "on its bar: if it were one frame late, that would be noticed",
        check_noticed(check_same("starts", &told, &late)),
    );
    Ok(())
}

fn round_and_round(report: &mut Report) -> Result<(), String> {
    const BARS: u64 = 120;
    let (rate, tempo) = (22_050, 174.6);
    let set = Arc::new(noise(rate, tempo)?);
    let mut rig = Rig::new(Arc::clone(&set))?;
    // Loops of one, two and three bars.
    for (track, scene) in [(1, 0), (2, 1), (3, 2)] {
        rig.press(clip(track, scene))?;
    }
    rig.to(bar_by_hand(BARS, rate, tempo) + 1_000, &[BLOCK, 100]);
    for (track, bars) in [(1, 1), (2, 2), (3, 3)] {
        let wanted: Vec<u64> = (0..=BARS / bars)
            .map(|round| bar_by_hand(round * bars, rate, tempo))
            .collect();
        report.check(
            format!("round and round: a loop of {bars} in {BARS} bars, every round on its bar"),
            check_same("rounds", &rig.begun(track, false), &wanted),
        );
    }
    let last = bar_by_hand(BARS, rate, tempo) as usize;
    let first = &rig.left[..1_000];
    report.check(
        "round and round: the last bar sounds like the first one",
        check_identical(&rig.left[last..last + 1_000], first),
    );
    Ok(())
}

fn a_scene(report: &mut Report) -> Result<(), String> {
    let set = Arc::new(loops::set(RATE, TEMPO)?);
    let bar = |bar: u64| set.clock().bar(bar);
    let mut rig = Rig::new(Arc::clone(&set))?;
    rig.press(Act::Scene(1))?;
    rig.to(bar(2) + 5_000, &[BLOCK]);
    rig.press(Act::Scene(3))?;
    rig.to(bar(4) + 1_000, &[BLOCK]);
    let has = |track: usize, scene: usize| set.cell(track, scene).is_some();
    let (now, wanted): (Vec<_>, Vec<_>) = (0..TRACKS)
        .filter(|track| has(*track, 3))
        .map(|track| {
            (
                rig.begun(track, true).last().copied(),
                Some(bar_of(&rig, 3)),
            )
        })
        .unzip();
    report.check(
        "a scene: all its clips begin on one frame",
        check_same("clips", &now, &wanted),
    );
    let ends = |rig: &Rig| -> Vec<(usize, u64)> {
        let ended = |r: &engine::Report| match r.what {
            What::Ended(track) => Some((track, r.frame)),
            _ => None,
        };
        rig.reports.iter().filter_map(ended).collect()
    };
    let wanted: Vec<(usize, u64)> = (0..TRACKS)
        .filter(|track| has(*track, 1) && !has(*track, 3))
        .map(|track| (track, bar_of(&rig, 3)))
        .collect();
    report.check(
        "a scene: a track that has nothing in it ends there",
        check_same("tracks", &ends(&rig), &wanted),
    );

    rig.press(Act::StopAll)?;
    rig.to(bar_of(&rig, 6), &[BLOCK]);
    let rest = rig.reports.last().map(|r| (r.what, r.frame));
    let end = bar_of(&rig, 5);
    report.check(
        "a scene: Stop is silence from the bar on, to the frame",
        if rest == Some((What::Rest, end)) && rig.left[end as usize - 2_000] != 0.0 {
            check_silent(&rig.left, end as usize..rig.left.len())
        } else {
            Err(format!("{rest:?}, the bar is at {end}"))
        },
    );

    // The next clip has no bar to wait for.
    let odd = rig.left.len() as u64 + 1_234;
    rig.to(odd, &[BLOCK]);
    rig.press(clip(0, 1))?;
    rig.to(odd + 10, &[BLOCK]);
    report.check(
        "a scene: after a rest the first clip begins at once",
        check_same("starts", &rig.begun(0, true)[2..], &[odd]),
    );
    Ok(())
}

fn bar_of(rig: &Rig, bar: u64) -> u64 {
    rig.set.clock().bar(bar)
}

fn waiting(report: &mut Report) -> Result<(), String> {
    let set = Arc::new(noise(44_100, 97.3)?);
    let play = |change_of_mind: bool| -> Result<Rig, String> {
        let mut rig = Rig::new(Arc::clone(&set))?;
        rig.press(clip(1, 1))?;
        rig.to(50_001, &[BLOCK]);
        if change_of_mind {
            rig.press(clip(1, 2))?;
            rig.press(Act::Stop(1))?;
            rig.press(clip(2, 0))?;
            rig.to(60_000, &[BLOCK]);
            rig.press(Act::Leave(1))?;
            // To end a track that only waits is the same.
            rig.press(Act::Stop(2))?;
            // And now there is nothing to end.
            rig.press(Act::Stop(2))?;
        }
        rig.to(bar_of(&rig, 3), &[BLOCK]);
        Ok(rig)
    };
    let rig = play(true)?;
    let at = bar_of(&rig, 1);
    let told: Vec<What> = rig.reports.iter().map(|r| r.what).collect();
    let waits = |track, scene| What::Waits { track, scene, at };
    let wanted = [
        What::Took(clip(1, 2)),
        waits(1, Some(2)),
        What::Took(Act::Stop(1)),
        waits(1, None),
        What::Took(clip(2, 0)),
        waits(2, Some(0)),
        What::Took(Act::Leave(1)),
        What::Left(1),
        What::Took(Act::Stop(2)),
        What::Left(2),
        What::Nothing,
    ];
    let from = told.iter().position(|what| *what == wanted[0]);
    let part: Vec<What> = told[from.unwrap_or(0)..]
        .iter()
        .filter(|what| !matches!(what, What::Beat(_)))
        .take(wanted.len())
        .copied()
        .collect();
    report.check(
        "waiting: a clip that waits says so, with the frame it will begin on",
        check_same("reports", &part, &wanted),
    );
    report.check(
        "waiting: taken back, nothing has happened",
        check_identical(&rig.left, &play(false)?.left),
    );
    let mut empty = Rig::new(Arc::new(loops::set(RATE, TEMPO)?))?;
    let refused = [
        clip(0, 0),
        clip(9, 0),
        clip(0, 9),
        Act::Scene(9),
        Act::Stop(9),
    ]
    .map(|act| empty.press(act).is_err());
    report.check(
        "waiting: a place with nothing in it is refused",
        check_same("presses", &refused, &[true; 5]),
    );
    Ok(())
}

/// A set of tones whose own steps are small, so that a click would stand out.
fn tones(rate: u32, tempo: f64, level: f32) -> Result<Set, String> {
    let clock = Clock::new(rate, tempo)?;
    let cells = std::array::from_fn(|_| {
        std::array::from_fn(|scene| {
            let frames = clock.bar(2);
            let turns = frames / (380 + 10 * scene as u64);
            let side: Vec<f32> = (0..frames)
                .map(|n| {
                    let turn = (n * turns) as f64 / frames as f64;
                    level * (std::f64::consts::TAU * turn).sin() as f32
                })
                .collect();
            Some(Loop {
                name: String::new(),
                bars: 2,
                sides: [side.clone(), side],
            })
        })
    });
    Set::new(clock, cells)
}

/// Any press at any time, many of them in the last milliseconds before a bar and on the bar itself.
fn late_hands(report: &mut Report) -> Result<(), String> {
    const LEVEL: f32 = 0.18;
    let set = Arc::new(tones(48_000, 160.0, LEVEL)?);
    let fade = set.clock().fade() as u64;
    let mut rig = Rig::new(Arc::clone(&set))?;
    let mut seed = 11;
    let (mut origin, mut bar, mut presses, mut late) = (0, 0, 0, 0);
    for n in 0..400 {
        let act = match dice(&mut seed, 12) {
            0 => Act::Scene(dice(&mut seed, SCENES as u64) as usize),
            1 => Act::StopAll,
            2 => Act::Leave(dice(&mut seed, TRACKS as u64) as usize),
            3 | 4 => Act::Stop(dice(&mut seed, TRACKS as u64) as usize),
            5 if n % 5 == 0 => Act::Halt,
            _ => clip(
                dice(&mut seed, TRACKS as u64) as usize,
                dice(&mut seed, SCENES as u64) as usize,
            ),
        };
        rig.press(act)?;
        presses += 1;
        // Where the bars are now.
        let here = rig.left.len() as u64;
        rig.to(here + 1, &[BLOCK]);
        let first = |r: &engine::Report| r.what == What::Beat(0);
        if let Some(start) = rig.reports.iter().rev().find(|r| first(r)) {
            origin = start.frame;
        }
        while origin + set.clock().bar(bar) <= here + 1 || set.clock().bar(bar) == 0 {
            bar += 1;
        }
        while bar > 1 && origin + set.clock().bar(bar - 1) > here + 1 {
            bar -= 1;
        }
        let next = origin + set.clock().bar(bar);
        let before = match n % 4 {
            0 => 0,
            1 => 1 + dice(&mut seed, fade + 5),
            2 => dice(&mut seed, 3 * fade),
            _ => dice(&mut seed, 50_000),
        };
        late += u32::from(before < fade);
        rig.to(next.saturating_sub(before), &[BLOCK, 13]);
    }
    let own = LEVEL * std::f32::consts::TAU / 380.0;
    // Every track, and as many on their way out.
    let limit = 2.0 * TRACKS as f32 * (own + LEVEL / fade as f32);
    let (step, at) = largest_step(&rig.left);
    let text = format!("the largest step is {step:.4}, allowed are {limit:.4}");
    report.check(
        format!(
            "late hands: {presses} presses, {late} of them less than 5 ms before the bar, no click"
        ),
        smooth(step <= limit, text, at),
    );
    report.check(
        "late hands: every report was read",
        check_zero("lost", rig.control.lost()),
    );

    // Halt does not wait for the bar.
    rig.press(Act::Scene(0))?;
    let here = rig.left.len() as u64 + 200_000;
    rig.to(here, &[BLOCK]);
    rig.press(Act::Halt)?;
    rig.to(here + 48_000, &[BLOCK]);
    report.check(
        "late hands: Halt is silence after 5 ms",
        check_silent(&rig.left, (here + fade) as usize..rig.left.len()),
    );
    Ok(())
}

fn smooth(good: bool, text: String, at: usize) -> Outcome {
    if good {
        Ok(text)
    } else {
        Err(format!("{text}, at frame {at}"))
    }
}

fn saved(report: &mut Report) -> Result<(), String> {
    let set = Arc::new(loops::set(44_100, 97.3)?);
    let mut rig = Rig::new(Arc::clone(&set))?;
    let mut seed = 5;
    // It begins at an odd time, and hands are never on a block's edge.
    rig.to(777, &[BLOCK]);
    for act in [
        Act::Scene(1),
        clip(3, 2),
        clip(0, 2),
        Act::Leave(0),
        Act::Scene(4),
        Act::Stop(1),
        clip(1, 0),
        clip(4, 3),
        Act::StopAll,
    ] {
        rig.press(act)?;
        let here = rig.left.len() as u64;
        rig.to(here + 40_000 + dice(&mut seed, 90_000), &[BLOCK, 101]);
    }
    let here = rig.left.len() as u64;
    rig.to(here + 200_000, &[BLOCK]);
    let long = rig.performance.frames(0);
    let mut saving = Saving::new(Arc::clone(&set), &rig.performance, 0, SampleFormat::F32)?;
    let mut sides = [Vec::new(), Vec::new()];
    while saving.step()? {
        for [a, b, c, d, e, f, g, h] in saving.bytes().as_chunks::<8>().0 {
            sides[0].push(f32::from_le_bytes([*a, *b, *c, *d]));
            sides[1].push(f32::from_le_bytes([*e, *f, *g, *h]));
        }
    }
    let heard = 777..777 + long as usize;
    report.check(
        "saved: the file is what was heard, from the first clip to the last",
        check_identical(&sides[0], &rig.left[heard.clone()])
            .and_then(|_| check_identical(&sides[1], &rig.right[heard.clone()])),
    );
    report.check(
        "saved: and behind its end nothing was heard",
        check_silent(&rig.left, heard.end..rig.left.len()),
    );
    Ok(())
}

fn block_sizes(report: &mut Report) -> Result<(), String> {
    let set = Arc::new(loops::set(44_100, 133.333)?);
    let steps = Performance::read("1:1 2:3 3:a5 3:c2 4:b- 5:4 7:-", set.clock())?;
    let play = |sizes: &[usize]| {
        let mut rig = Rig::new(Arc::clone(&set))?;
        for step in steps.steps() {
            rig.to(step.frame, sizes);
            rig.press(step.act)?;
        }
        rig.to(set.clock().bar(7), sizes);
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

fn the_loops(report: &mut Report) -> Result<(), String> {
    let set = Arc::new(loops::set(RATE, TEMPO)?);
    let loudest = |track: usize| {
        let cells = (0..SCENES).filter_map(|scene| set.cell(track, scene));
        let sides = cells.flat_map(|cell| &cell.sides);
        sides.map(|side| peak(side)).fold(0.0, f32::max)
    };
    let all: f32 = (0..TRACKS).map(loudest).sum();
    report.check(
        "the loops: the loudest of every track together stay below full level",
        if (0.8..0.98).contains(&all) {
            Ok(format!("{all:.3}"))
        } else {
            Err(format!("{all:.3}"))
        },
    );
    let performance = Performance::read(DEMO, set.clock())?;
    let mut demo = vec![0.0; 2 * performance.frames(0) as usize];
    Replay::new(set, &performance)?.render(&mut demo)?;
    report.check(
        "the loops: fingerprint of the demo",
        check_fingerprint(&demo, 0x3c86_b7e6_2124_0802),
    );
    Ok(())
}

/// Nothing allocates while it plays, also not while everything is pressed in every block.
fn allocations(report: &mut Report) -> Result<(), String> {
    let sets = [loops::set(RATE, TEMPO)?, loops::set(RATE, 97.3)?].map(Arc::new);
    let (mut renderer, mut control) = engine::offline(RATE, BLOCK as u32)?;
    control.use_set(Arc::clone(&sets[0]))?;
    let mut block = vec![0.0f32; 2 * BLOCK];
    let mut seed = 1;
    let mut run = |blocks: usize| {
        let (mut refused, mut loudest, mut begun) = (0, 0.0f32, 0);
        for n in 0..blocks {
            let act = match n % 6 {
                0 => Act::Scene(dice(&mut seed, SCENES as u64) as usize),
                1 => Act::Stop(dice(&mut seed, TRACKS as u64) as usize),
                2 => Act::Leave(dice(&mut seed, TRACKS as u64) as usize),
                _ => clip(2, dice(&mut seed, SCENES as u64) as usize),
            };
            refused += usize::from(control.press(act).is_err());
            if n % 1_500 == 1_499 {
                // Another set in the middle of the sound: the old one is let go by the audio side.
                let set = Arc::clone(&sets[n / 1_500 % 2]);
                refused += usize::from(control.use_set(set).is_err());
            }
            renderer.render(&mut block);
            loudest = block.iter().fold(loudest, |most, x| most.max(x.abs()));
            while let Some(report) = control.report() {
                begun += usize::from(matches!(report.what, What::Began { .. }));
            }
        }
        (refused, loudest, begun)
    };
    run(3_200);
    let watch = AllocWatch::start();
    let (refused, loudest, begun) = run(11_250);
    let outcome = watch.check_none();
    report.check(
        "allocations: none in a minute with a press in every block",
        outcome,
    );
    let text = format!("{refused} refused, {begun} rounds, the loudest sample {loudest:.2}");
    report.check(
        "allocations: and it was playing",
        if refused == 0 && begun > 100 && loudest > 0.3 {
            Ok(text)
        } else {
            Err(text)
        },
    );
    Ok(())
}
