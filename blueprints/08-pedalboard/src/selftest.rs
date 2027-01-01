//! The self-test: the whole pedalboard, run with no audio device, and proof of what it rendered.
//!
//! 1. **Moving**, which is what this blueprint proves and no other does: the pedals change places two hundred times while a
//!    tone sounds, and nothing clicks. The deliberate break changes all cables in one step: that has to be noticed.
//! 2. **What a pedal has heard goes along:** an echo that is moved between a note and its repeats still repeats it.
//! 3. **The order counts:** the graph sounds like the pedals called by hand, one after the other, bit for bit.

use std::sync::Arc;

use aethergate::Offline;
use blueprint_testkit::{
    AllocWatch, Outcome, Report, check_ceiling, check_fingerprint, check_identical, check_noticed,
    check_null, check_same, check_zero, from_db, largest_step, peak, residual, rms,
};
use cantrips::limiter::{Limiter, LimiterConfig};

use crate::demo::{self, RATE};
use crate::engine::{self, Control};
use crate::pedal::{Kind, Pedal};
use crate::sound::Sound;

const BLOCK: usize = 256;
/// Silence at the beginning, in which the first cables fade in.
const LEAD: usize = 4_800;

type Scenario = fn(&mut Report) -> Result<(), String>;

/// Run every scenario and return the report.
pub fn run() -> Report {
    let scenarios: [(&str, Scenario); 8] = [
        ("moving", moving),
        ("the echo", the_echo),
        ("the order", the_order),
        ("hands", hands),
        ("loud", loud),
        ("block sizes", block_sizes),
        ("the riffs", the_riffs),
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

fn sound(samples: &[f32]) -> Arc<Sound> {
    let mut sound = Sound::with_room(RATE, 1, samples.len());
    sound.push([samples, samples]);
    Arc::new(sound)
}

/// One second of a tone of 110 hertz, so that it goes on without a join.
fn tone(level: f64) -> Vec<f32> {
    let wave = |n: usize| std::f64::consts::TAU * 110.0 * n as f64 / f64::from(RATE);
    (0..RATE as usize)
        .map(|n| (level * wave(n).sin()) as f32)
        .collect()
}

/// Numbers that look like chance and are the same every time.
struct Dice(u32);

impl Dice {
    fn roll(&mut self, sides: usize) -> usize {
        self.0 = self.0.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        (self.0 >> 12) as usize % sides
    }

    /// Some of the pedals, at least one, in any order.
    fn order(&mut self) -> Vec<Kind> {
        let mut left = Kind::ALL.to_vec();
        let count = 1 + self.roll(4);
        (0..count)
            .map(|_| left.remove(self.roll(left.len())))
            .collect()
    }
}

/// The engine with no device, and everything it has rendered so far.
struct Rig {
    renderer: Offline,
    control: Control,
    left: Vec<f32>,
}

impl Rig {
    /// A board that has been silent for a tenth of a second.
    fn new(order: &[Kind]) -> Result<Rig, String> {
        let (renderer, mut control) = engine::offline(RATE, BLOCK as u32)?;
        control.arrange(order)?;
        let mut rig = Rig {
            renderer,
            control,
            left: Vec::new(),
        };
        rig.render(LEAD, &[BLOCK])?;
        rig.left.clear();
        Ok(rig)
    }

    fn play(order: &[Kind], sound: &Arc<Sound>) -> Result<Rig, String> {
        let mut rig = Rig::new(order)?;
        rig.control.set_sound(Arc::clone(sound))?;
        rig.control.play()?;
        Ok(rig)
    }

    fn render(&mut self, frames: usize, sizes: &[usize]) -> Result<(), String> {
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
            self.control.tend()?;
            while self.control.report().is_some() {}
        }
        Ok(())
    }
}

/// No step between neighbours is larger than `most`.
fn check_smooth(x: &[f32], most: f64) -> Outcome {
    let (step, at) = largest_step(x);
    let text = format!("the largest step is {step:.4}, the limit {most:.4}");
    if f64::from(step) <= most {
        Ok(text)
    } else {
        Err(format!("{text}, at frame {at}"))
    }
}

/// Half as much again as the largest step of the tone through boards that do not change.
///
/// Its beginning counts too. There the squeeze pedal has not found its level yet, so a drive behind it gets a louder tone
/// and draws steeper edges. The same happens when a pedal is put down, and it is no click: the edge is smooth, and comes
/// again with the next wave.
fn limit(tone: &Arc<Sound>) -> Result<f64, String> {
    let mut most = 0.0f64;
    let mut dice = Dice(3);
    for _ in 0..24 {
        let mut rig = Rig::play(&dice.order(), tone)?;
        rig.render(2 * RATE as usize, &[BLOCK])?;
        let (step, _) = largest_step(&rig.left);
        most = most.max(step.into());
    }
    Ok(1.5 * most)
}

fn moving(report: &mut Report) -> Result<(), String> {
    let tone = sound(&tone(0.15));
    let limit = limit(&tone)?;
    let mut dice = Dice(1);
    let mut rig = Rig::play(&Kind::ALL, &tone)?;
    rig.render(RATE as usize, &[BLOCK])?;
    let mut wanted = Vec::new();
    for _ in 0..200 {
        wanted = dice.order();
        rig.control.arrange(&wanted)?;
        // Often the next change comes while a pedal is still lifted.
        let pause = 256 + dice.roll(6_000);
        rig.render(pause, &[BLOCK])?;
    }
    rig.render(RATE as usize / 2, &[BLOCK])?;
    report.check(
        "moving: two hundred new orders while a tone sounds, and no click",
        check_smooth(&rig.left[RATE as usize - 1..], limit),
    );
    report.check(
        "moving: no cable was cut without a fade",
        check_zero("cut", rig.control.cut().into()),
    );
    report.check(
        "moving: the board is as it was wanted last",
        check_same("pedal", rig.control.order(), &wanted),
    );

    // The same with all cables at once.
    let mut dice = Dice(1);
    let mut rig = Rig::play(&Kind::ALL, &tone)?;
    rig.render(RATE as usize, &[BLOCK])?;
    let mut cut = 0;
    for _ in 0..200 {
        cut += rig.control.arrange_in_one_step(&dice.order())?;
        let pause = 256 + dice.roll(6_000);
        rig.render(pause, &[BLOCK])?;
    }
    report.check(
        format!("moving: in one step instead of two, {cut} cables are cut, and that is noticed"),
        check_noticed(check_smooth(&rig.left[RATE as usize - 1..], limit)),
    );
    Ok(())
}

fn the_echo(report: &mut Report) -> Result<(), String> {
    // A tenth of a second of tone and then nothing, for four seconds.
    let mut note = tone(0.2);
    note.truncate(4_800);
    let fades = note.len() as f32 / 2.0;
    for (n, x) in note.iter_mut().enumerate() {
        *x *= 1.0 - (n as f32 / fades - 1.0).abs();
    }
    note.resize(4 * RATE as usize, 0.0);
    let note = sound(&note);
    let last = Kind::ALL;
    let first = [Kind::Echo, Kind::Squeeze, Kind::Drive, Kind::Tone];
    let play = |order: &[Kind], moved: bool| {
        let mut rig = Rig::play(order, &note)?;
        // The others are switched off, so that the place of the echo makes no difference to its sound.
        for kind in [Kind::Squeeze, Kind::Drive, Kind::Tone] {
            rig.control.set(kind, 0, 0.0)?;
        }
        rig.render(9_600, &[BLOCK])?;
        if moved {
            rig.control.arrange(&first)?;
        }
        rig.render(2 * RATE as usize, &[BLOCK])?;
        Ok::<_, String>(rig.left)
    };
    let (still, moved) = (play(&last, false)?, play(&last, true)?);
    // The first repeat comes after 450 ms.
    let repeat = 21_600..RATE as usize * 2;
    let loudest = peak(&still[repeat.clone()]);
    report.check(
        "the echo: moved between a note and its repeats, it still repeats it",
        if loudest > 0.02 {
            check_null(&moved[repeat.clone()], &still[repeat], -80.0)
        } else {
            Err(format!("there was no repeat to compare: {loudest}"))
        },
    );
    Ok(())
}

/// The pedals called by hand, one after the other.
fn by_hand(order: &[Kind], input: &[f32]) -> Result<Vec<f32>, String> {
    let (mut left, mut right) = (input.to_vec(), input.to_vec());
    for kind in order {
        let mut pedal = Pedal::new(*kind, &kind.home(), RATE, BLOCK);
        for (l, r) in left.chunks_mut(BLOCK).zip(right.chunks_mut(BLOCK)) {
            pedal.pass(l, r);
        }
    }
    let mut limiter = Limiter::new(RATE, 2, LimiterConfig::SAFETY).map_err(|e| format!("{e:?}"))?;
    let done = limiter.process(&mut [&mut left, &mut right]);
    done.map_err(|e| format!("{e:?}"))?;
    Ok(left)
}

fn the_order(report: &mut Report) -> Result<(), String> {
    let riff = Arc::new(demo::riff(2));
    let samples = riff.samples()[0].clone();
    let after = Kind::ALL;
    let before = [Kind::Squeeze, Kind::Echo, Kind::Drive, Kind::Tone];
    let mut heard = Vec::new();
    for (label, order) in [
        ("in the first order", &after[..]),
        ("with the echo before the drive", &before[..]),
        ("with the drive alone", &[Kind::Drive][..]),
        ("empty", &[][..]),
    ] {
        let mut rig = Rig::play(order, &riff)?;
        rig.render(samples.len(), &[BLOCK])?;
        report.check(
            format!("the order: the board {label} is the pedals one after the other, bit for bit"),
            check_identical(&rig.left, &by_hand(order, &samples)?),
        );
        heard.push(rig.left);
    }
    let apart = rms(&residual(&heard[0], &heard[1])) / rms(&heard[0]);
    let text = format!("{:.0} % of the sound", 100.0 * apart);
    report.check(
        "the order: the echo before the drive or after it is another sound",
        if apart > 0.1 { Ok(text) } else { Err(text) },
    );
    Ok(())
}

fn hands(report: &mut Report) -> Result<(), String> {
    let samples = tone(0.15);
    let tone = sound(&samples);
    let limit = limit(&tone)?;
    let mut dice = Dice(8);
    let mut rig = Rig::play(&Kind::ALL, &tone)?;
    // The knobs that make it louder stay, because a louder tone has larger steps.
    let quiet = [
        (Kind::Squeeze, 1, 0.0, 100.0),
        (Kind::Drive, 1, 0.0, 28.0),
        (Kind::Drive, 2, 500.0, 3_500.0),
        (Kind::Tone, 1, -15.0, 0.0),
        (Kind::Tone, 3, -15.0, 3.0),
        (Kind::Echo, 1, 60.0, 800.0),
        (Kind::Echo, 2, 0.0, 40.0),
        (Kind::Echo, 3, 0.0, 35.0),
    ];
    rig.render(RATE as usize, &[BLOCK])?;
    for _ in 0..300 {
        let (kind, knob, least, most) = quiet[dice.roll(quiet.len())];
        let value = least + (most - least) * dice.roll(100) as f32 / 99.0;
        rig.control.set(kind, knob, value)?;
        if dice.roll(4) == 0 {
            let kind = Kind::ALL[dice.roll(4)];
            let on = rig.control.settings(kind)[0];
            rig.control.set(kind, 0, 1.0 - on)?;
        }
        rig.render(200 + dice.roll(2_000), &[BLOCK])?;
    }
    report.check(
        "hands: 300 turns of a knob, and switches, make no click",
        check_smooth(&rig.left[RATE as usize - 1..], limit),
    );
    for kind in Kind::ALL {
        rig.control.set(kind, 0, 0.0)?;
    }
    rig.render(RATE as usize, &[BLOCK])?;
    // From here on, whole rounds of the sound.
    let begins = rig.left.len().next_multiple_of(RATE as usize);
    rig.render(begins - rig.left.len() + RATE as usize, &[BLOCK])?;
    report.check(
        "hands: with every pedal switched off the sound goes through bit for bit",
        check_identical(&rig.left[begins..], &samples),
    );
    report.check(
        "hands: every note could begin and every report be read",
        check_zero("trouble", rig.control.trouble()),
    );
    Ok(())
}

fn loud(report: &mut Report) -> Result<(), String> {
    let mut rig = Rig::play(&Kind::ALL, &sound(&tone(1.0)))?;
    for kind in Kind::ALL {
        for (n, knob) in kind.knobs().iter().enumerate() {
            rig.control.set(kind, n + 1, knob.most)?;
        }
    }
    rig.render(5 * RATE as usize, &[BLOCK])?;
    report.check(
        "loud: with every knob at its end it stays below full level",
        check_ceiling(&rig.left, from_db(-2.9) as f32),
    );
    Ok(())
}

fn block_sizes(report: &mut Report) -> Result<(), String> {
    let riff = Arc::new(demo::riff(0));
    let play = |sizes: &[usize]| {
        let mut rig = Rig::play(&Kind::ALL, &riff)?;
        rig.render(6 * RATE as usize, sizes)?;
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

fn the_riffs(report: &mut Report) -> Result<(), String> {
    let mut all = Vec::new();
    for number in 0..demo::NAMES.len() {
        all.extend_from_slice(&demo::riff(number).samples()[0]);
    }
    report.check(
        "the riffs: fingerprint of the three",
        check_fingerprint(&all, 0x6d19_7a3c_dbeb_47b9),
    );
    Ok(())
}

fn allocations(report: &mut Report) -> Result<(), String> {
    let mut dice = Dice(5);
    let mut rig = Rig::play(&Kind::ALL, &Arc::new(demo::riff(1)))?;
    let mut block = vec![0.0f32; 2 * BLOCK];
    let (mut counted, mut loudest, mut orders) = (0, 0.0f32, 0);
    for n in 0..11_250 {
        // The control side may allocate: it is not the callback.
        if n % 9 == 0 {
            rig.control.arrange(&dice.order())?;
            orders += 1;
        }
        let kind = Kind::ALL[dice.roll(4)];
        let knob = 1 + dice.roll(kind.knobs().len());
        let range = kind.knobs()[knob - 1];
        let value = range.least + (range.most - range.least) * dice.roll(100) as f32 / 99.0;
        rig.control.set(kind, knob, value)?;
        rig.control.tend()?;
        while rig.control.report().is_some() {}
        let watch = AllocWatch::start();
        rig.renderer.render(&mut block);
        counted += watch.allocations();
        loudest = block.iter().fold(loudest, |most, x| most.max(x.abs()));
    }
    report.check(
        format!("allocations: none in a minute of blocks, with {orders} new orders"),
        if AllocWatch::installed() {
            check_zero("allocations", counted)
        } else {
            Err("this program did not install the guarded allocator".into())
        },
    );
    let text = format!("the loudest sample is {loudest:.2}");
    report.check(
        "allocations: and it was playing",
        if loudest > 0.2 { Ok(text) } else { Err(text) },
    );
    Ok(())
}
