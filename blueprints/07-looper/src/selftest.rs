//! The self-test: the whole looper, run with no audio device, and proof of what it rendered.
//!
//! 1. **The seam**, which is what this blueprint proves and no other does: a loop is written and read in the same callback,
//!    and where its end meets its beginning nothing is heard. A sine is held over the seam for a thousand rounds. The first
//!    seam is looked at by itself, because then the end of the loop is still being recorded.
//! 2. **No drift**: after a thousand rounds a layer lies on the frame where it was played. The deliberate break rounds the
//!    length of a bar once and adds it up.
//! 3. **Layers are what was played**, added up, and nothing else: not the beat, and not the other layers.
//! 4. **Undo and Redo** while it sounds.
//! 5. **A file**: a second engine with copies of the tapes plays the same samples.

use std::sync::Arc;

use blueprint_testkit::{
    AllocWatch, Outcome, Report as Results, as_callback, check_identical, check_noticed,
    check_same, check_silent, check_zero, db, largest_step, peak, rms,
};
use runecraft_core::handoff::{Consumer, ring};

use crate::clock::{Clock, join};
use crate::demo::{DEMO, Do, RATE, Take};
use crate::engine::{self, Act, TEMPO};
use crate::looper::{LAYERS, Looper, Pictures, Report, Tape, What};
use crate::voice::Sound;

const BLOCK: usize = 256;
/// How loud each bar of the demo is, in decibels.
const DEMO_BARS: [f64; 17] = [
    -29.96, -21.48, -19.94, -21.02, -19.61, -20.09, -19.01, -20.01, -18.84, -19.77, -18.73, -19.91,
    -18.84, -19.87, -18.73, -19.71, -18.56,
];
/// How many rounds a long check goes on for.
const ROUNDS: usize = 1_000;
/// The biggest step at a seam, over the steepest step of the sine: 1 percent more at most. A round can be one frame longer or
/// shorter than what was recorded. The join spreads that frame over 10 ms, 480 frames, and there the sine is steeper by about
/// one part in 480, times 1.5 where the join is fastest. That is a third of a percent.
const STEEPER: f32 = 1.01;

type Scenario = fn(&mut Results) -> Result<(), String>;

/// Run every scenario and return the report.
pub fn run() -> Results {
    let scenarios: [(&str, Scenario); 9] = [
        ("the seam", the_seam),
        ("no drift", no_drift),
        ("layers", layers),
        ("undo", undo),
        ("odd moments", odd_moments),
        ("a file", a_file),
        ("block sizes", block_sizes),
        ("the demo", the_demo),
        ("allocations", allocations),
    ];
    let mut report = Results::new();
    for (name, scenario) in scenarios {
        if let Err(error) = scenario(&mut report) {
            report.check(name, Err(format!("could not run: {error}")));
        }
    }
    report
}

/// Numbers that are the same every time, below `most`.
fn dice(seed: &mut u32, most: u64) -> u64 {
    *seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
    u64::from(*seed >> 8) % most
}

fn told(good: bool, text: String) -> Outcome {
    if good { Ok(text) } else { Err(text) }
}

/// The frames of a number of bars, worked out once more with whole numbers and without Orrery.
fn bars_by_hand(bars: u64, rate: u32, tempo: f64) -> u64 {
    let thousandths = (tempo * 1_000.0).round() as u64;
    (bars * 240 * u64::from(rate) * 1_000).div_ceil(thousandths)
}

/// The looper alone, with anything as its instrument.
struct Rig<L: FnMut(i64) -> f32> {
    looper: Looper,
    clock: Arc<Clock>,
    live: L,
    here: i64,
    reports: Consumer<Report>,
    gone: Consumer<Arc<Tape>>,
    /// The control side's handles, so that no tape is freed on the audio side.
    tapes: Vec<Arc<Tape>>,
    told: Vec<Report>,
}

impl<L: FnMut(i64) -> f32> Rig<L> {
    fn new(rate: u32, tempo: f64, live: L) -> Result<Rig<L>, String> {
        let clock = Arc::new(Clock::new(rate, tempo)?);
        let ((tape, gone), (report, reports)) = (ring(16), ring(1024));
        let mut looper = Looper::new(rate, BLOCK, tape, report, Arc::new(Pictures::default()));
        looper.use_clock(0, Arc::clone(&clock));
        Ok(Rig {
            looper,
            clock,
            live,
            here: 0,
            reports,
            gone,
            tapes: Vec::new(),
            told: Vec::new(),
        })
    }

    fn record(&mut self, bars: u32) {
        let tape = Arc::new(Tape::new(&self.clock, bars, self.tapes.len() as u64 + 1));
        self.tapes.push(Arc::clone(&tape));
        self.looper.record(self.here, tape);
    }

    /// Run up to an output frame. `hear` gets each block of what the loop adds, with its first frame.
    fn to(&mut self, frame: i64, mut hear: impl FnMut(i64, &[f32])) {
        let (mut live, mut left, mut right) = ([0.0; BLOCK], [0.0; BLOCK], [0.0; BLOCK]);
        while self.here < frame {
            let count = (frame - self.here).min(BLOCK as i64) as usize;
            for (i, live) in live[..count].iter_mut().enumerate() {
                *live = (self.live)(self.here + i as i64);
            }
            left[..count].fill(0.0);
            right[..count].fill(0.0);
            let out = [&mut left[..count], &mut right[..count]];
            self.looper
                .process(self.here, [&live[..count], &live[..count]], out);
            hear(self.here, &left[..count]);
            self.here += count as i64;
            while let Some(report) = self.reports.pop() {
                self.told.push(report);
            }
        }
    }

    /// Run up to a frame and keep what the loop adds.
    fn keep(&mut self, frame: i64) -> Vec<f32> {
        let mut all = Vec::new();
        self.to(frame, |_, block| all.extend_from_slice(block));
        all
    }

    /// The frames on which something was reported.
    fn when(&self, what: impl Fn(What) -> bool) -> Vec<u64> {
        let found = self.told.iter().filter(|report| what(report.what));
        found.map(|report| report.frame).collect()
    }

    /// Let a layer be recorded from the first free bar on, and say on which frame that is. `None` if it did not begin.
    fn first_layer(&mut self, bars: u32) -> Option<i64> {
        self.record(bars);
        self.to(self.here + 1, |_, _| {});
        // The first bar counts in.
        let start = self.looper.frame(crate::looper::FIRST + 1);
        self.to(start + 1, |_, _| {});
        self.when(|what| matches!(what, What::Records(..)))
            .last()
            .map(|frame| *frame as i64)
    }
}

/// The biggest step of a run of samples over the steepest step of a sine with this many cycles in a frame.
fn steeper(samples: &[f32], cycles: f64) -> f32 {
    largest_step(samples).0 / (2.0 * (std::f64::consts::PI * cycles).sin()) as f32
}

/// A sine is held for a thousand rounds. Its cycles fit the bar as the bar truly is, so only the seam can make a step.
fn the_seam(report: &mut Results) -> Result<(), String> {
    for (name, rate, cycles) in [
        ("440 Hz", 48_000, 1_089.0),
        ("55 Hz at 44100 Hz", 44_100, 136.0),
    ] {
        let one = cycles / (f64::from(rate) * 240.0 / 97.0);
        let sine =
            move |frame: i64| (std::f64::consts::TAU * (frame as f64 * one).fract()).sin() as f32;
        let mut rig = Rig::new(rate, 97.0, sine)?;
        let start = rig.first_layer(1).ok_or("nothing was recorded")?;
        let first = rig.looper.frame(crate::looper::FIRST + 2);
        let ten = join(rate) as i64;
        let far = first + 3 * ten;

        // The first seam: the end of the layer is on its way onto the tape while its beginning comes back.
        let before = rig.here;
        let heard = rig.keep(far);
        let at = |frame: i64| (frame - before) as usize;
        report.check(
            format!(
                "the seam, {name}: in the first round nothing comes back before its last 10 ms"
            ),
            check_silent(&heard, 0..at(first - ten)),
        );
        let comes: Vec<f32> = (0..ten)
            .map(|i| {
                let x = (i as f32 + 0.5) / ten as f32;
                sine(start - ten + i) * (x * x * (3.0 - 2.0 * x))
            })
            .chain((0..3 * ten).map(|i| sine(start + i)))
            .collect();
        report.check(
            format!("the seam, {name}: then the 10 ms from before the first bar come in, and nothing else"),
            check_identical(&heard[at(first - ten)..], &comes),
        );
        let most = steeper(&heard[at(first - ten) - 1..], one);
        report.check(
            format!("the seam, {name}: the first seam makes no step"),
            told(most <= STEEPER, format!("{most:.4} of the sine's steepest")),
        );
        // A hand that lets go as the layer comes in: together they are one sine that goes on.
        let hand: Vec<f32> = (0..ten)
            .map(|i| {
                let x = (i as f32 + 0.5) / ten as f32;
                sine(first - ten + i) * (1.0 - x * x * (3.0 - 2.0 * x)) + heard[at(first - ten + i)]
            })
            .chain(heard[at(first)..].iter().copied())
            .collect();
        let most = steeper(&hand, one);
        report.check(
            format!("the seam, {name}: from the hand to the layer it is one sine"),
            told(most <= STEEPER, format!("{most:.4} of the steepest")),
        );

        // Every seam after it, and everything between them.
        let (mut last, mut worst, mut quiet) =
            (*heard.last().unwrap_or(&0.0), (0.0f32, 0), f32::MAX);
        let clock = Arc::clone(&rig.clock);
        let origin = rig.looper.frame(0);
        rig.to(
            origin + clock.bar(6 + ROUNDS as u64) as i64 + ten,
            |frame, block| {
                let mut loudest = 0.0f32;
                for (i, sample) in block.iter().enumerate() {
                    let step = (sample - last).abs();
                    if step > worst.0 {
                        worst = (step, frame + i as i64);
                    }
                    last = *sample;
                    loudest = loudest.max(sample.abs());
                }
                if block.len() == BLOCK {
                    quiet = quiet.min(loudest);
                }
            },
        );
        let most = worst.0 / (2.0 * (std::f64::consts::PI * one).sin()) as f32;
        report.check(
            format!("the seam, {name}: nor does any of {ROUNDS} rounds"),
            told(
                most <= STEEPER && quiet > 0.5,
                format!("{most:.4} of the steepest, on frame {}", worst.1),
            ),
        );
        report.check(
            format!("the seam, {name}: with no join it would be noticed"),
            check_noticed({
                // The last frame of a round that is one frame short, and then the first one of the next.
                let hard = steeper(&[sine(start + clock.bar(1) as i64 - 2), sine(start)], one);
                told(hard <= STEEPER, format!("{hard:.2}"))
            }),
        );
    }
    Ok(())
}

/// After a thousand rounds a layer lies where it was played.
fn no_drift(report: &mut Results) -> Result<(), String> {
    let tempo = 97.0;
    // A different sample on every frame.
    let noise = |frame: i64| {
        dice(&mut (frame as u32).wrapping_mul(2_654_435_761), 1 << 20) as f32 / 1_048_576.0
    };
    let mut rig = Rig::new(RATE, tempo, noise)?;
    let start = rig.first_layer(1).ok_or("nothing was recorded")?;
    let first = start - bars_by_hand(5, RATE, tempo) as i64;
    let bar = |n: usize| first + bars_by_hand(n as u64, RATE, tempo) as i64;
    rig.to(bar(6 + ROUNDS) - 1, |_, _| {});
    let heard = rig.keep(bar(6 + ROUNDS) + 1_000);
    let played: Vec<f32> = (0..1_000).map(|i| noise(start + i)).collect();
    report.check(
        format!("no drift: after {ROUNDS} rounds the first frame is on its bar, sample for sample"),
        check_identical(&heard[1..], &played),
    );
    let rounds = rig.when(|what| matches!(what, What::Round(..)));
    let wanted: Vec<u64> = (6..=6 + ROUNDS).map(|n| bar(n) as u64).collect();
    report.check(
        "no drift: every round began on its bar",
        check_same("rounds", &rounds, &wanted),
    );
    let length = (bar(6) - start) as u64;
    let added: Vec<u64> = (0..=ROUNDS as u64)
        .map(|n| wanted[0] + n * length)
        .collect();
    let off = added[ROUNDS].abs_diff(wanted[ROUNDS]);
    report.check(
        format!(
            "no drift: the length of one bar added up would be {off} frames off, and is noticed"
        ),
        check_noticed(check_same("rounds", &added, &wanted)),
    );
    Ok(())
}

/// Four layers of 1, 2 and 4 bars are the same playing, added up.
fn layers(report: &mut Results) -> Result<(), String> {
    for (rate, tempo) in [(48_000, 97.0), (44_100, 133.333), (96_000, 174.6)] {
        let noise = |frame: i64| {
            dice(&mut (frame as u32).wrapping_mul(2_654_435_761), 1 << 20) as f32 / 4_194_304.0
        };
        let mut rig = Rig::new(rate, tempo, noise)?;
        let lengths = [1u32, 2, 4, 1];
        rig.first_layer(lengths[0]).ok_or("nothing was recorded")?;
        // While one is recorded, the next one waits for its end.
        for bars in &lengths[1..] {
            rig.record(*bars);
            let layers = rig.when(|what| matches!(what, What::Records(..))).len();
            while rig.when(|what| matches!(what, What::Records(..))).len() == layers {
                rig.to(rig.here + 4_000, |_, _| {});
            }
        }
        let origin = rig.looper.frame(0);
        let bar = |n: u64| origin + bars_by_hand(n, rate, tempo) as i64;
        let records = rig.when(|what| matches!(what, What::Records(..)));
        // The first pass was on bar 5, and each of the others on the bar after the one before it.
        let begins = [5u64, 6, 8, 12];
        let wanted: Vec<u64> = begins.iter().map(|n| bar(*n) as u64).collect();
        report.check(
            format!("layers, {tempo} at {rate} Hz: each is recorded from the bar where the one before it ends"),
            check_same("first frames", &records, &wanted),
        );
        rig.to(bar(16), |_, _| {});
        let heard = rig.keep(bar(24));
        let ten = join(rate) as i64;
        // Away from the seams, where the join has nothing to do.
        let (mut wrong, mut compared) = (0u64, 0u64);
        for n in 16..24 {
            for frame in bar(n)..bar(n + 1) - ten {
                let sum: f32 = begins
                    .iter()
                    .zip(lengths)
                    .map(|(begin, bars)| {
                        let round = n - (n - begin) % u64::from(bars);
                        noise(bar(*begin) + frame - bar(round))
                    })
                    .sum();
                wrong += u64::from((heard[(frame - bar(16)) as usize] - sum).abs() > 1e-6);
                compared += 1;
            }
        }
        report.check(
            format!("layers, {tempo} at {rate} Hz: four of them are what was played, added up"),
            check_zero("wrong samples", wrong).map(|_| format!("{compared} samples")),
        );
    }

    // The beat is heard, and it is on no layer.
    let mut take = Take::new(RATE, BLOCK as u32, TEMPO)?;
    take.play(&[Do::Press(1, Act::Record(1)), Do::Press(4, Act::Stop)])?;
    let drawn = (0..crate::looper::COLUMNS).map(|n| take.control.pictures().column(0, n));
    let most = drawn.fold(0.0, f32::max);
    report.check(
        "layers: the beat is heard and not recorded",
        told(
            most == 0.0 && peak(&take.heard) > 0.1,
            format!("{most} on the tape, {:.2} heard", peak(&take.heard)),
        ),
    );
    Ok(())
}

/// Undo and Redo at any moment: what comes back is where it would have been.
fn undo(report: &mut Results) -> Result<(), String> {
    let noise = |frame: i64| {
        dice(&mut (frame as u32).wrapping_mul(2_654_435_761), 1 << 20) as f32 / 4_194_304.0
    };
    let bars = |n: u64| bars_by_hand(n, RATE, 97.0) as usize;
    // Frames after the eighth bar. It is pressed in the middle of a block.
    let (off, on) = (40_001, bars(10) - bars(8) + 7_777);
    let run = |presses: bool| -> Result<Vec<f32>, String> {
        let mut rig = Rig::new(RATE, 97.0, noise)?;
        rig.first_layer(1).ok_or("nothing was recorded")?;
        rig.record(2);
        let (from, end) = (rig.looper.frame(8), rig.looper.frame(12));
        rig.to(from, |_, _| {});
        let mut heard = rig.keep(from + off as i64);
        if presses {
            rig.looper.undo(rig.here);
        }
        heard.extend(rig.keep(from + on as i64));
        if presses {
            rig.looper.redo(rig.here);
        }
        heard.extend(rig.keep(end));
        Ok(heard)
    };
    let (plain, pressed) = (run(false)?, run(true)?);
    let ten = join(RATE) + 1;
    report.check(
        "undo: until it is pressed nothing changes",
        check_identical(&pressed[..off], &plain[..off]),
    );
    let gone = pressed[off + ten..on].iter().zip(&plain[off + ten..on]);
    let same = gone.filter(|(a, b)| a == b).count();
    report.check(
        "undo: 10 ms later the last layer is gone",
        told(
            same * 100 < on - off,
            format!("{same} samples of {} are the same", on - off - ten),
        ),
    );
    report.check(
        "undo: Redo brings it back in its place, sample for sample",
        check_identical(&pressed[on + ten..], &plain[on + ten..]),
    );
    Ok(())
}

/// Everything at the wrong time.
fn odd_moments(report: &mut Results) -> Result<(), String> {
    let whats = |rig: &mut Rig<_>| -> Vec<What> {
        let told = std::mem::take(&mut rig.told);
        let whats = told.into_iter().map(|report| report.what);
        whats
            .filter(|what| !matches!(what, What::Step(..) | What::Round(..)))
            .collect()
    };
    let mut rig = Rig::new(RATE, 120.0, (|_| 0.5) as fn(i64) -> f32)?;
    let bar = 96_000;
    rig.looper.undo(0);
    rig.looper.redo(0);
    rig.record(1);
    rig.record(1);
    rig.looper.undo(0);
    rig.to(3 * bar, |_, _| {});
    report.check(
        "odd moments: nothing to undo, a second Record, and Undo before it begins",
        check_same(
            "reports",
            &whats(&mut rig),
            &[
                What::Nothing,
                What::Nothing,
                What::Waits,
                What::Nothing,
                What::Left,
                What::Begins,
            ],
        ),
    );
    rig.record(2);
    rig.to(4 * bar, |_, _| {});
    rig.looper.undo(rig.here);
    let mut most = 0.0f32;
    rig.to(9 * bar, |_, block| most = most.max(peak(block)));
    report.check(
        "odd moments: Undo while it is recorded throws it away",
        check_same(
            "reports",
            &whats(&mut rig),
            &[
                What::Waits,
                What::Records(0, 2 * bar as u64),
                What::Thrown(0),
            ],
        )
        .and_then(|_| told(most == 0.0, format!("{most} is heard of it"))),
    );
    // In the last 10 ms it is heard already, and then it is thrown away.
    rig.record(1);
    rig.to(rig.looper.frame(crate::looper::FIRST + 10) - 100, |_, _| {});
    rig.looper.undo(rig.here);
    let end = rig.keep(rig.here + 2_000);
    let step = largest_step(&end).0;
    report.check(
        "odd moments: also in the last 10 ms, when it already comes back: it fades",
        told(
            peak(&end) > 0.1 && step < 0.01 && end[1_000..] == [0.0; 1_000],
            format!("the biggest step is {step:.4}"),
        ),
    );
    whats(&mut rig);
    for _ in 0..=LAYERS {
        rig.record(1);
        rig.to(rig.here + 2 * bar, |_, _| {});
    }
    let made = 5 + LAYERS;
    let full = whats(&mut rig);
    report.check(
        format!("odd moments: there are {LAYERS} layers and no more"),
        told(
            full.last() == Some(&What::Nothing),
            format!("{:?}", full.last()),
        ),
    );
    // A level that is not a number, and a layer that is not there.
    rig.looper.level(0, f32::NAN);
    rig.looper.level(9, 0.0);
    rig.looper.mute(9, true);
    rig.looper.stop(rig.here);
    let end = rig.keep(rig.here + bar);
    let step = largest_step(&end).0;
    report.check(
        "odd moments: Stop fades, and then it is silent",
        check_silent(&end, 1_000..end.len())
            .and_then(|_| told(step < 0.03, format!("the biggest step is {step:.4}"))),
    );
    rig.looper.play();
    let again = rig.keep(rig.here + bar);
    report.check(
        "odd moments: Play brings all layers back",
        told(
            (peak(&again) - 2.0).abs() < 1e-3,
            format!("{:.3}, four times 0.5", peak(&again)),
        ),
    );
    rig.looper.clear(rig.here);
    let end = rig.keep(rig.here + 1_000);
    let back = std::iter::from_fn(|| rig.gone.pop()).count();
    report.check(
        "odd moments: Clear takes them all, and every tape comes back",
        told(
            end[600..].iter().all(|x| *x == 0.0) && back == made,
            format!("{back} of {made} tapes"),
        ),
    );
    report.check(
        "odd moments: no report was lost",
        check_zero("lost reports", rig.looper.lost()),
    );
    Ok(())
}

/// A short performance with everything in it.
const SHORT: &[Do<'static>] = &[
    Do::Press(1, Act::Record(1)),
    Do::Notes(2, Sound::Drums, "1...5...1.1.5..8"),
    Do::Press(3, Act::Record(2)),
    Do::Notes(3, Sound::Keys, "1-3-5-8- 7-6-4-2-"),
    Do::Press(6, Act::Undo),
    Do::Press(7, Act::Redo),
    Do::Press(9, Act::Stop),
];

/// What a file is made of: the bars of each layer, where its rounds begin, and its two sides.
type Copied = Vec<(u32, u64, [Vec<f32>; 2])>;

fn a_file(report: &mut Results) -> Result<(), String> {
    const TEMPO: f64 = 97.3;
    let new = || Take::new(44_100, BLOCK as u32, TEMPO);
    let bars = |n: u64| bars_by_hand(n, 44_100, TEMPO);
    let mut first = new()?;
    first.play(SHORT)?;
    let mut tapes = Copied::new();
    for layer in 0..2 {
        let tape = first.control.tape(layer).ok_or("a layer has no tape")?;
        let mut sides = [0, 1].map(|_| vec![0.0; tape.frames()]);
        // In pieces, as the page asks for them.
        for (side, whole) in sides.iter_mut().enumerate() {
            for (n, piece) in whole.chunks_mut(5_000).enumerate() {
                tape.copy(side, n * 5_000, piece);
            }
        }
        tapes.push((tape.bars(), tape.begins(), sides));
    }
    let nothing = first.control.tape(2).is_none();
    report.check(
        "a file: every layer can be copied, and one that is not there cannot",
        told(
            nothing && tapes.iter().all(|(.., [left, _])| peak(left) > 0.05),
            format!("{} layers", tapes.len()),
        ),
    );

    // Without the beat: no two strokes of its hi-hat have the same noise, here as on a real one. The layers are the same.
    let settings = |take: &mut Take| -> Result<(), String> {
        take.control.beat(false)?;
        take.control.level(0, 0.5)?;
        take.control.level(1, 1.1)
    };
    let second = |tapes: &Copied| -> Result<Take, String> {
        let mut take = new()?;
        for (long, begins, [left, right]) in tapes {
            take.control.lay(*long, *begins, [left, right])?;
        }
        settings(&mut take)?;
        Ok(take)
    };
    let mut other = second(&tapes)?;
    let (begin, frames) = other.control.round().ok_or("there is no round")?;
    let seconds = begin + frames + 10_000;
    let hear = |take: &mut Take| -> Result<Vec<f32>, String> {
        take.heard.clear();
        take.control.act(Act::Play)?;
        take.to(take.control.now() + seconds);
        Ok(std::mem::take(&mut take.heard))
    };
    settings(&mut first)?;
    let there = hear(&mut first)?;
    let here = hear(&mut other)?;
    report.check(
        "a file: a second engine with the copies plays what the first one plays",
        check_identical(&here, &there),
    );
    // The bars are counted from 4, the round before goes by first, and the layer has its own first bar.
    let from = 4 + 2 + tapes[1].1;
    tapes[1].1 += 1;
    let late = hear(&mut second(&tapes)?)?;
    report.check(
        "a file: a layer that begins a bar later is noticed (deliberate break)",
        check_noticed(check_identical(&late, &there)),
    );
    report.check(
        "a file: its round is as long as the longest layer",
        check_same("frames", &[frames], &[bars(from + 2) - bars(from)]),
    );
    // What comes after the round is what it began with. Looked at for a sixth of a second.
    let after = &here[2 * (begin + frames) as usize..];
    let again = here[2 * begin as usize..].iter().zip(after).take(15_000);
    let off = again.map(|(a, b)| (a - b).abs()).fold(0.0, f32::max);
    report.check(
        "a file: and goes round",
        told(
            off < 1e-3 && after.len() >= 15_000,
            format!("{off:.1e} apart"),
        ),
    );
    let refused = other.control.lay(1, 0, [&[0.0; 10], &[0.0; 10]]);
    report.check(
        "a file: a layer of another length is refused in words",
        told(refused.is_err(), format!("{refused:?}")),
    );
    Ok(())
}

fn block_sizes(report: &mut Results) -> Result<(), String> {
    let play = |block: u32| -> Result<Take, String> {
        let mut take = Take::new(44_100, block, 133.333)?;
        take.play(SHORT)?;
        Ok(take)
    };
    let even = play(BLOCK as u32)?;
    for block in [64, 97, 1_024] {
        let other = play(block)?;
        report.check(
            format!("block sizes: {block} gives the same audio as {BLOCK}"),
            check_identical(&other.heard, &even.heard),
        );
        report.check(
            format!("block sizes: {block} gives the same reports"),
            check_same("reports", &other.told, &even.told),
        );
    }
    Ok(())
}

fn the_demo(report: &mut Results) -> Result<(), String> {
    let mut take = Take::new(RATE, BLOCK as u32, TEMPO)?;
    take.play(DEMO)?;
    let most = peak(&take.heard);
    report.check(
        "the demo: it is loud enough and never too loud",
        told(
            (0.3..0.98).contains(&most),
            format!("the loudest sample is {most:.3}"),
        ),
    );
    let layers = take
        .told
        .iter()
        .filter(|report| matches!(report.what, What::Records(..)))
        .count();
    report.check(
        "the demo: four layers, and nothing was lost",
        check_same(
            "layers and lost orders",
            &[layers as u64, take.control.lost()],
            &[4, 0],
        ),
    );
    // Left and right. The sounds use the system's own maths, so their last bits are not alike everywhere: no fingerprint of them.
    let bar = (240.0 / TEMPO * f64::from(RATE)) as usize * 2;
    let bars: Vec<f64> = take
        .heard
        .chunks_exact(bar)
        .map(|bar| db(rms(bar)))
        .collect();
    let off = (bars.iter().zip(DEMO_BARS)).position(|(bar, written)| (bar - written).abs() > 0.06);
    report.check(
        "the demo: every bar is as loud as written in the test",
        told(
            off.is_none() && bars.len() == DEMO_BARS.len(),
            match off {
                Some(bar) => format!(
                    "bar {} has {:.2} dB, not {:.2}",
                    bar + 1,
                    bars[bar],
                    DEMO_BARS[bar]
                ),
                None => format!("{} bars: {bars:.1?}", bars.len()),
            },
        ),
    );
    Ok(())
}

/// Nothing allocates or frees in the callback while everything is pressed all the time.
fn allocations(report: &mut Results) -> Result<(), String> {
    let (mut renderer, mut control) = engine::offline(RATE, BLOCK as u32)?;
    let mut block = vec![0.0f32; 2 * BLOCK];
    let mut seed = 1;
    // The control side makes a tape and frees it. So the callback is watched by itself.
    let (mut asked, mut refused, mut records, mut rounds, mut loudest) = (0, 0u64, 0, 0, 0.0f32);
    for n in 0..60 * u64::from(RATE) / BLOCK as u64 {
        let pad = dice(&mut seed, 8) as usize;
        let sound = Sound::ALL[dice(&mut seed, 4) as usize];
        let now = control.now();
        refused += u64::from(control.pad_down(sound, n, pad, 0.7, now + 100).is_err());
        refused += u64::from(control.pad_up(sound, n, now + 5_000).is_err());
        let act = match dice(&mut seed, 400) {
            0..8 => Some(Act::Record([1, 1, 2, 4][dice(&mut seed, 4) as usize])),
            8..10 => Some(Act::Undo),
            10..12 => Some(Act::Redo),
            12 => Some(Act::Stop),
            13..16 => Some(Act::Play),
            16 if n % 3 == 0 => Some(Act::Clear),
            _ => None,
        };
        if let Some(act) = act {
            refused += u64::from(control.act(act).is_err());
        }
        if n % 1_000 == 999 {
            refused += u64::from(control.tempo(200.0 - (n / 1_000) as f64).is_err());
        }
        refused += u64::from(
            control
                .level(pad % LAYERS, 0.5 + pad as f32 / 10.0)
                .is_err(),
        );
        refused += u64::from(control.mute(pad % LAYERS, n % 7 == 0).is_err());
        let watch = AllocWatch::start();
        as_callback(|| renderer.render(&mut block));
        asked += watch.allocations();
        loudest = loudest.max(peak(&block));
        while let Some(report) = control.report() {
            records += usize::from(matches!(report.what, What::Records(..)));
            rounds += usize::from(matches!(report.what, What::Round(..)));
        }
    }
    let watched = told(
        AllocWatch::installed(),
        "the guarded allocator is not installed".into(),
    );
    report.check(
        "allocations: none in the callback in a minute with everything pressed",
        watched.and_then(|_| check_zero("allocations", asked)),
    );
    let text = format!(
        "{records} recordings, {rounds} rounds, {refused} refused, {} lost, the loudest sample {loudest:.2}",
        control.lost()
    );
    let good = records > 5 && rounds > 10 && refused == 0 && control.lost() == 0 && loudest > 0.3;
    report.check("allocations: and it was playing", told(good, text));
    Ok(())
}
