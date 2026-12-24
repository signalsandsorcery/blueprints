//! The self-test: every edit and the engine, with no audio device, and proof of the samples.
//!
//! The file is noise from a fixed recipe, in which every frame differs from every other. So a sample says which frame of
//! the file it is. What an edit should give is worked out beside it in the plainest way: by moving samples in a `Vec`.

use std::ops::Range;
use std::sync::Arc;

use aethergate::Offline;
use blueprint_testkit::{
    AllocWatch, Outcome, Report, check_fingerprint, check_identical, check_same, check_silent,
    check_zero, db, fingerprint, largest_step, peak, residual, rms,
};
use scriptorium_codec::{SampleFormat, encode_wav};

use crate::document::{Command, Document};
use crate::edit::{Edit, JOIN_MS};
use crate::engine::{self, Control, FADE_MS, Now, Report as Heard, Span};
use crate::sound::Sound;
use crate::{demo, save};

const RATE: u32 = 48_000;
const BLOCK: usize = 256;
/// The frames of a join, and of the engine's own fade, at [`RATE`].
const JOIN: usize = JOIN_MS * RATE as usize / 1000;
const FADE: usize = FADE_MS * RATE as usize / 1000;
/// The frames of the file most scenarios use.
const FRAMES: usize = 100_003;

type Scenario = fn(&mut Report) -> Result<(), String>;

/// Run every scenario and return the report.
pub fn run() -> Report {
    let scenarios: [(&str, Scenario); 9] = [
        ("cut and paste", cut_and_paste),
        ("each edit", each_edit),
        ("undo", undo),
        ("joins", joins),
        ("zero crossings", crossings),
        ("saving", saving),
        ("playing", playing),
        ("another file", another_file),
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

/// Both channels.
type Both = [Vec<f32>; 2];

fn noise(seed: u32, frames: usize) -> Both {
    let mut state = seed;
    [(); 2].map(|()| {
        (0..frames)
            .map(|_| {
                state = state.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
                (state >> 8) as f32 / 16_777_216.0 - 0.5
            })
            .collect()
    })
}

fn sine(turns: f64, frames: usize) -> Both {
    [0.0, 0.25].map(|phase| {
        (0..frames)
            .map(|n| ((n as f64 * turns + phase) * std::f64::consts::TAU).sin() as f32 * 0.5)
            .collect()
    })
}

fn open(samples: &Both, rate: u32) -> Result<Document, String> {
    let bytes = encode_wav(samples, rate, SampleFormat::F32).map_err(|e| format!("{e:?}"))?;
    Ok(Document::new(Sound::read(0, bytes)?))
}

/// The edit's samples, read in ragged blocks.
fn read(edit: &Edit) -> Both {
    let mut out = [vec![9.0; edit.frames()], vec![9.0; edit.frames()]];
    let [left, right] = &mut out;
    let mut at = 0;
    for size in [1, 700, 37, 4_096].into_iter().cycle() {
        if at == left.len() {
            break;
        }
        let to = (at + size).min(left.len());
        edit.read(at, &mut left[at..to], &mut right[at..to]);
        at = to;
    }
    out
}

fn same(actual: &Both, expected: &Both) -> Outcome {
    check_identical(&actual[0], &expected[0])?;
    check_identical(&actual[1], &expected[1])
}

fn each(samples: &Both, change: impl Fn(&[f32]) -> Vec<f32>) -> Both {
    [change(&samples[0]), change(&samples[1])]
}

fn cut_and_paste(report: &mut Report) -> Result<(), String> {
    let file = noise(1, FRAMES);
    for smooth in [true, false] {
        let mut doc = open(&file, RATE)?;
        doc.set_smooth(smooth);
        let name = format!("smoothing {}", if smooth { "on" } else { "off" });
        report.check(
            format!("{name}: the file as it was opened"),
            same(&read(doc.edit()), &file),
        );
        doc.run(Command::Cut, 20_011..61_234)?;
        report.check(
            format!("{name}: a cut makes two pieces and copies nothing"),
            check_same(
                "numbers",
                &[doc.edit().pieces().len(), doc.edit().frames()],
                &[2, FRAMES - 41_223],
            ),
        );
        doc.run(Command::Paste, 20_011..20_011)?;
        report.check(
            format!("{name}: cut, then paste at the same place, is the file"),
            same(&read(doc.edit()), &file),
        );
        report.check(
            format!("{name}: and one piece again"),
            check_same("pieces", &[doc.edit().pieces().len()], &[1]),
        );
    }
    let mut doc = open(&file, RATE)?;
    doc.run(Command::Reverse, 5_000..90_000)?;
    doc.run(Command::Cut, 30_000..95_000)?;
    doc.run(Command::Paste, 30_000..30_000)?;
    doc.run(Command::Reverse, 5_000..90_000)?;
    report.check(
        "turned round, cut, pasted and turned back is the file",
        same(&read(doc.edit()), &file),
    );
    Ok(())
}

/// Every command, with raw joins, against the same change made to a plain copy of the samples.
fn each_edit(report: &mut Report) -> Result<(), String> {
    let file = noise(2, FRAMES);
    let range: Range<usize> = 30_001..70_444;
    let length = range.len();
    let fade = |n: usize| (2 * n + 1) as f64 / (2 * length) as f64;
    let within = |change: &dyn Fn(usize, f32) -> f32| {
        each(&file, |c| {
            let mut c = c.to_vec();
            for (n, x) in c[range.clone()].iter_mut().enumerate() {
                *x = change(n, *x);
            }
            c
        })
    };
    let most = peak(&file[0][range.clone()]).max(peak(&file[1][range.clone()]));
    let expected: [(Command, Both); 7] = [
        (
            Command::Delete,
            each(&file, |c| [&c[..range.start], &c[range.end..]].concat()),
        ),
        (Command::Trim, each(&file, |c| c[range.clone()].to_vec())),
        (Command::FadeIn, within(&|n, x| x * fade(n) as f32)),
        (
            Command::FadeOut,
            within(&|n, x| x * fade(length - 1 - n) as f32),
        ),
        (
            Command::Gain(6.0),
            within(&|_, x| x * cantrips::gain::db_to_gain(6.0)),
        ),
        (
            Command::Normalize,
            within(&|_, x| x * (cantrips::gain::db_to_gain(-1.0) / most)),
        ),
        (
            Command::Reverse,
            each(&file, |c| {
                let mut c = c.to_vec();
                c[range.clone()].reverse();
                c
            }),
        ),
    ];
    for (command, expected) in expected {
        let mut doc = open(&file, RATE)?;
        doc.set_smooth(false);
        doc.run(command, range.clone())?;
        report.check(
            format!("{command:?}: every sample"),
            same(&read(doc.edit()), &expected),
        );
    }
    // A fade over pieces of every kind, cut in two and put together again, keeps each sample's level.
    let mut doc = open(&file, RATE)?;
    doc.set_smooth(false);
    doc.run(Command::Reverse, 40_000..50_000)?;
    doc.run(Command::Delete, 55_000..56_000)?;
    let before = read(doc.edit());
    doc.run(Command::FadeOut, range.clone())?;
    let expected = each(&before, |c| {
        let level = |n: usize| fade(length - 1 - n) as f32;
        c.iter()
            .enumerate()
            .map(|(n, x)| {
                if range.contains(&n) {
                    x * level(n - range.start)
                } else {
                    *x
                }
            })
            .collect()
    });
    report.check(
        "a fade over four pieces, one of them backwards",
        same(&read(doc.edit()), &expected),
    );
    doc.run(Command::Cut, 45_000..60_000)?;
    doc.run(Command::Paste, 45_000..45_000)?;
    report.check(
        "and cut and pasted, it is the same fade",
        same(&read(doc.edit()), &expected),
    );
    Ok(())
}

fn undo(report: &mut Report) -> Result<(), String> {
    const EDITS: usize = 400;
    let file = noise(3, FRAMES);
    let mut doc = open(&file, RATE)?;
    let mut state = 77u32;
    let mut random = |below: usize| {
        state = state.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        (state >> 8) as usize % below.max(1)
    };
    let commands = [
        Command::Cut,
        Command::Paste,
        Command::FadeIn,
        Command::Paste,
        Command::Gain(-2.5),
        Command::Reverse,
        Command::Paste,
        Command::FadeOut,
        Command::Delete,
        Command::Normalize,
        Command::Copy,
    ];
    doc.run(Command::Copy, 0..20_000)?;
    let mut prints = vec![fingerprint(&read(doc.edit())[0])];
    let mut places_right = true;
    while prints.len() <= EDITS {
        let frames = doc.edit().frames();
        let from = random(frames);
        let range = from..(from + 1 + random(frames / 3)).min(frames);
        // Near the end of the sound it is time to put some back.
        let command = match commands[random(commands.len())] {
            _ if frames < 5_000 => Command::Paste,
            command => command,
        };
        let (moves, _) = doc.run(command, range.clone())?;
        if command == Command::Copy {
            continue;
        }
        // A place after the edit is still the same sound.
        let after = moves.iter().fold(range.end, |at, moved| moved.place(at));
        places_right &= frames - range.end == doc.edit().frames() - after;
        prints.push(fingerprint(&read(doc.edit())[0]));
    }
    let pieces = doc.edit().pieces().len();
    report.note(
        "undo",
        format!("{EDITS} edits at random places, {pieces} pieces at the end"),
    );
    report.check(
        "undo: a place behind an edit stays at the same sound",
        places_right
            .then(|| format!("{EDITS} edits"))
            .ok_or("it moved".into()),
    );
    let mut back = vec![prints[EDITS]];
    while doc.undo().is_some() {
        back.push(fingerprint(&read(doc.edit())[0]));
    }
    back.reverse();
    report.check(
        "undo: every state comes back",
        check_same("states", &back, &prints),
    );
    report.check(
        "undo: at the end it is the file",
        same(&read(doc.edit()), &file),
    );
    let mut forth = vec![fingerprint(&read(doc.edit())[0])];
    while doc.redo().is_some() {
        forth.push(fingerprint(&read(doc.edit())[0]));
    }
    report.check(
        "redo: every state again",
        check_same("states", &forth, &prints),
    );
    Ok(())
}

fn joins(report: &mut Report) -> Result<(), String> {
    // 210.5 turns in 48 000 frames: half a turn is lost at the cut, so the raw join is a large step.
    let turns = 220.5 / f64::from(RATE);
    let file = sine(turns, FRAMES);
    let own = largest_step(&file[0]).0;
    let mut doc = open(&file, RATE)?;
    let (from, to) = (30_028, 30_028 + 32_762);
    doc.run(Command::Delete, from..to)?;
    let smooth = read(doc.edit());
    doc.set_smooth(false);
    let raw = read(doc.edit());
    let cut = each(&file, |c| [&c[..from], &c[to..]].concat());
    report.check(
        "smoothing off: the join is exactly the two sides",
        same(&raw, &cut),
    );
    let (step, _) = largest_step(&raw[0][from - JOIN..from + JOIN]);
    report.check(
        "smoothing off: and it clicks",
        (step > 10.0 * own)
            .then(|| format!("a step of {step:.3}, the sine's own is {own:.4}"))
            .ok_or(format!("only {step}")),
    );
    let limit = own + 1.0 / JOIN as f32;
    let calm = |x: &Both| {
        let (step, at) = largest_step(&x[0]);
        let text = format!("largest step {step:.4} at frame {at}, the sine's own is {own:.4}");
        if step <= limit { Ok(text) } else { Err(text) }
    };
    report.check("smoothing on: no click", calm(&smooth));
    let outside = |x: &Both| each(x, |c| [&c[..from - JOIN], &c[from..]].concat());
    report.check(
        format!("smoothing on: only the {JOIN} frames before the join are changed"),
        same(&outside(&smooth), &outside(&cut)),
    );
    for (name, command, range) in [
        ("a trim", Command::Trim, 10_055..40_007),
        ("a stretch turned round", Command::Reverse, 10_055..40_007),
        ("a stretch made louder", Command::Gain(3.0), 10_055..40_007),
        ("a fade in the middle", Command::FadeIn, 10_055..40_007),
    ] {
        let mut doc = open(&file, RATE)?;
        doc.run(command, range)?;
        let limit = limit * 1.42;
        let heard = read(doc.edit());
        let edges = [&[0.0][..], &heard[0], &[0.0]].concat();
        // The file's own first and last samples are not a cut, so they are left as they are.
        let inner = if command == Command::Trim {
            &edges[..]
        } else {
            &heard[0][..]
        };
        let (step, at) = largest_step(inner);
        let text = format!("largest step {step:.4} at frame {at}");
        report.check(
            format!("{name}: no click"),
            if step <= limit { Ok(text) } else { Err(text) },
        );
    }
    // Pieces shorter than a join.
    let mut doc = open(&file, RATE)?;
    for n in 0..200 {
        doc.run(Command::Delete, 5_000 + n * 40..5_000 + n * 40 + 109)?;
    }
    report.check("200 cuts, 40 frames apart: no sample above the file's", {
        let most = peak(&read(doc.edit())[0]);
        if most <= 0.5 {
            Ok(format!("{most}"))
        } else {
            Err(format!("{most}"))
        }
    });
    Ok(())
}

fn crossings(report: &mut Report) -> Result<(), String> {
    let turns = 100.0 / f64::from(RATE); // one turn is 480 frames
    let one = sine(turns, FRAMES);
    let doc = open(&[one[0].clone(), one[0].clone()], RATE)?;
    let edit = doc.edit();
    let places: Vec<usize> = [10_000, 10_100, 9_900, 0, FRAMES]
        .map(|at| edit.snap(at))
        .to_vec();
    // 480 × 21 = 10 080. It rises there from below zero.
    let near = places[..3].iter().all(|at| at.abs_diff(10_080) <= 1);
    let text = format!("{places:?}");
    report.check(
        "a place moves to where the sound rises through zero",
        if near && places[3..] == [0, FRAMES] {
            Ok(text)
        } else {
            Err(text)
        },
    );
    let flat = open(&[vec![0.25; 9_000], vec![0.25; 9_000]], RATE)?;
    report.check(
        "with none near it stays",
        check_same("place", &[flat.edit().snap(4_321)], &[4_321]),
    );
    let mut doc = open(&one, RATE)?;
    doc.set_smooth(false);
    let (from, to) = (doc.edit().snap(10_000), doc.edit().snap(31_300));
    doc.run(Command::Delete, from..to)?;
    let sum: Vec<f32> = {
        let [l, r] = read(doc.edit());
        l.iter().zip(&r).map(|(l, r)| l + r).collect()
    };
    let (step, _) = largest_step(&sum);
    let (own, _) = largest_step(
        &one[0]
            .iter()
            .zip(&one[1])
            .map(|(l, r)| l + r)
            .collect::<Vec<_>>(),
    );
    report.check(
        "a cut between two of them needs no smoothing",
        if step <= 2.0 * own {
            Ok(format!(
                "largest step {step:.4}, the sine's own is {own:.4}"
            ))
        } else {
            Err(format!("{step} and {own}"))
        },
    );
    Ok(())
}

/// The engine with no device, and everything it has rendered so far.
struct Rig {
    renderer: Offline,
    control: Control,
    out: Both,
    reports: Vec<Heard>,
    scratch: Vec<f32>,
}

impl Rig {
    fn new() -> Result<Rig, String> {
        let (renderer, control) = engine::offline(RATE, BLOCK as u32)?;
        Ok(Rig {
            renderer,
            control,
            out: [Vec::new(), Vec::new()],
            reports: Vec::new(),
            scratch: vec![0.0; 2 * BLOCK],
        })
    }

    fn showing(doc: &Document) -> Result<Rig, String> {
        let mut rig = Rig::new()?;
        rig.control
            .show(Arc::clone(doc.edit()), Default::default())?;
        Ok(rig)
    }

    /// Render up to output frame `until`, in blocks of these sizes. An order given after it is heard from there on.
    fn render_to(&mut self, until: usize, sizes: &[usize]) {
        for size in sizes.iter().cycle() {
            let left = until.saturating_sub(self.out[0].len());
            if left == 0 {
                break;
            }
            let block = &mut self.scratch[..2 * left.min(*size)];
            self.renderer.render(block);
            for frame in block.as_chunks::<2>().0 {
                self.out[0].push(frame[0]);
                self.out[1].push(frame[1]);
            }
        }
        while let Some(heard) = self.control.report() {
            self.reports.push(heard);
        }
    }
}

/// An edited file: a cut, a pasted stretch, a fade, a louder stretch and one turned round, with smoothed joins.
fn edited() -> Result<Document, String> {
    let mut doc = open(&noise(4, FRAMES), RATE)?;
    doc.run(Command::Cut, 10_000..22_222)?;
    doc.run(Command::Paste, 40_000..41_000)?;
    doc.run(Command::FadeIn, 0..9_000)?;
    doc.run(Command::Gain(-4.0), 30_000..50_000)?;
    doc.run(Command::Reverse, 60_000..75_000)?;
    Ok(doc)
}

fn saving(report: &mut Report) -> Result<(), String> {
    let doc = edited()?;
    let edit = doc.edit();
    let mut rig = Rig::showing(&doc)?;
    rig.control.play(0)?;
    rig.render_to(edit.frames(), &[128]);
    let again = |format| -> Result<Both, String> {
        let saved = Sound::read(0, save::wav(edit, format)?)?;
        Ok([0, 1].map(|c| saved.samples(c).to_vec()))
    };
    report.check(
        "what is saved as 32-bit floats is what was played",
        same(&again(SampleFormat::F32)?, &rig.out),
    );
    for (format, name, half) in [
        (SampleFormat::I24, "24", 0.5 / 8_388_608.0),
        (SampleFormat::I16, "16", 0.5 / 32_768.0),
    ] {
        let off = peak(&residual(&again(format)?[0], &rig.out[0]));
        let text = format!("at most {:.2} of a step", off / (2.0 * half));
        report.check(
            format!("saved with {name} bits, each sample is the nearest step"),
            if off <= half { Ok(text) } else { Err(text) },
        );
    }
    let bytes = encode_wav(&[&noise(5, 4_001)[0]], 44_100, SampleFormat::I24)
        .map_err(|e| format!("{e:?}"))?;
    let file = Sound::read(0, bytes.clone())?;
    let doc = Document::new(Sound::read(0, bytes)?);
    let again = Sound::read(0, save::wav(doc.edit(), SampleFormat::I24)?)?;
    report.check(
        "a 24-bit file with one channel, opened and saved, has the same samples",
        check_same("channels", &[again.channels()], &[1])
            .and(check_identical(again.samples(0), file.samples(0))),
    );
    Ok(())
}

fn playing(report: &mut Report) -> Result<(), String> {
    let doc = edited()?;
    let file = read(doc.edit());
    let frames = doc.edit().frames();
    for sizes in [&[256][..], &[1, 100, 37, 128, 255]] {
        let mut rig = Rig::showing(&doc)?;
        rig.control.play(0)?;
        rig.render_to(frames + 5_000, sizes);
        let name = format!("blocks of {sizes:?}");
        let played = each(&rig.out, |c| c[..frames].to_vec());
        report.check(
            format!("{name}: it plays what the edit reads"),
            same(&played, &file),
        );
        report.check(
            format!("{name}: then silence"),
            check_silent(&rig.out[0], frames..frames + 5_000),
        );
        let heard = |frame: usize, at: usize, now: Now| Heard {
            frame: frame as u64,
            at,
            now,
        };
        report.check(
            format!("{name}: the page is told each frame"),
            check_same(
                "reports",
                &rig.reports,
                &[heard(0, 0, Now::Playing), heard(frames, frames, Now::Ended)],
            ),
        );
    }

    // A selection, once and in a loop.
    let (from, to) = (20_500, 27_777);
    let length = to - from;
    let exact = |out: &Both, at: usize, from: usize, count: usize| -> Outcome {
        check_identical(
            &out[0][at + FADE..at + count],
            &file[0][from + FADE..from + count],
        )?;
        check_identical(
            &out[1][at + FADE..at + count],
            &file[1][from + FADE..from + count],
        )
    };
    let mut rig = Rig::showing(&doc)?;
    rig.control.set_span(Some(Span {
        from,
        to,
        again: false,
    }))?;
    rig.control.play(from)?;
    rig.render_to(20_000, &[BLOCK]);
    report.check(
        "a selection plays from its exact frame",
        exact(&rig.out, 0, from, length),
    );
    report.check(
        "and stops at its end",
        check_silent(&rig.out[0], length + FADE..20_000),
    );
    let mut rig = Rig::showing(&doc)?;
    rig.control.set_span(Some(Span {
        from,
        to,
        again: true,
    }))?;
    rig.control.play(from)?;
    rig.render_to(5 * length, &[BLOCK]);
    for round in 0..5 {
        report.check(
            format!("loop, round {}: from its exact frame", round + 1),
            exact(&rig.out, round * length, from, length),
        );
    }

    // An edit while it plays: what is behind the playhead goes, and the sound plays on.
    let mut doc = doc;
    let mut rig = Rig::showing(&doc)?;
    rig.control.play(50_000)?;
    rig.render_to(10_000, &[BLOCK]);
    let (moves, _) = doc.run(Command::Delete, 3_000..8_000)?;
    rig.control.show(Arc::clone(doc.edit()), moves)?;
    rig.render_to(12_000, &[BLOCK]);
    let expected = &file[0][50_000 + FADE..62_000];
    let gap = peak(&residual(&rig.out[0][FADE..], expected));
    report.check(
        "an edit elsewhere is not heard in what plays",
        if gap < 1e-6 {
            Ok(format!("largest difference {gap:e}"))
        } else {
            Err(format!("{gap}"))
        },
    );

    // Starts, jumps, stops and loops in a sine: nothing clicks.
    let doc = open(&sine(220.5 / f64::from(RATE), FRAMES), RATE)?;
    let mut rig = Rig::showing(&doc)?;
    let mut until = 0;
    for n in 0..60usize {
        match n % 5 {
            3 => rig.control.stop()?,
            4 => rig.control.set_span(Some(Span {
                from: 777,
                to: 1_500,
                again: true,
            }))?,
            _ => rig.control.play((n * 7_919) % 90_000)?,
        }
        until += [3_000, 100, 40, 900][n % 4];
        rig.render_to(until, &[64]);
        rig.control.set_span(None)?;
    }
    let (step, at) = largest_step(&rig.out[0]);
    let limit = 0.0145 + 2.0 / FADE as f32;
    let text = format!("largest step {step:.4} at frame {at}, the sine's own is 0.0144");
    report.check(
        "60 starts, jumps, loops and stops: no click",
        if step <= limit { Ok(text) } else { Err(text) },
    );
    report.check("no report lost", check_zero("lost", rig.control.lost()));
    Ok(())
}

fn another_file(report: &mut Report) -> Result<(), String> {
    // One second of a tone from a file at 44.1 kHz, pasted into one at 48 kHz.
    let tone = |rate: u32| sine(1_000.0 / f64::from(rate), 2 * rate as usize);
    let mut doc = open(&tone(44_100), 44_100)?;
    doc.run(Command::Copy, 0..44_100)?;
    let bytes =
        encode_wav(&noise(6, 20_000), RATE, SampleFormat::F32).map_err(|e| format!("{e:?}"))?;
    doc.open(Sound::read(doc.next_id(), bytes)?);
    doc.set_smooth(false);
    let (_, pasted) = doc.run(Command::Paste, 20_000..20_000)?;
    report.check(
        "one second at 44.1 kHz is one second at 48 kHz",
        check_same("ends", &[pasted.start, pasted.end], &[20_000, 68_000]),
    );
    let heard = &read(doc.edit())[0][pasted];
    let expected = &tone(RATE)[0][..48_000];
    // The first and last few samples do not know what lies beyond the copy.
    let depth = db(rms(&residual(&heard[100..47_900], &expected[100..47_900])) / rms(expected));
    let text = format!("{:.0} dB below the tone", -depth);
    report.check(
        "with the same pitch",
        if depth <= -90.0 { Ok(text) } else { Err(text) },
    );
    Ok(())
}

fn allocations(report: &mut Report) -> Result<(), String> {
    let mut doc = edited()?;
    let mut rig = Rig::showing(&doc)?;
    let mut shown = vec![(Arc::clone(doc.edit()), Default::default())];
    for n in 0..20 {
        let (moves, _) = doc.run(Command::Delete, 700 * n..700 * n + 300)?;
        shown.push((Arc::clone(doc.edit()), moves));
    }
    let mut block = [0.0f32; 2 * BLOCK];
    // The control side may allocate, the audio side may not. Here both are on one thread, so the control side's list of
    // edits gets its room first.
    for (edit, moves) in &shown {
        rig.control.show(Arc::clone(edit), *moves)?;
        rig.renderer.render(&mut block);
    }
    let watch = AllocWatch::start();
    let mut reports = 0;
    for n in 0..60 * RATE as usize / BLOCK {
        match n % 90 {
            0 => rig.control.play(n % 50_000)?,
            20 => rig.control.set_span(Some(Span {
                from: 900,
                to: 3_000,
                again: true,
            }))?,
            40 => rig.control.set_span(None)?,
            60 => rig.control.stop()?,
            _ => {}
        }
        rig.renderer.render(&mut block);
        while rig.control.report().is_some() {
            reports += 1;
        }
    }
    report.check("a minute of orders asks for no memory", watch.check_none());
    report.check(
        "and all that happened",
        if reports > 500 {
            Ok(format!("{reports} reports"))
        } else {
            Err(format!("{reports} reports"))
        },
    );
    let sound = Sound::read(0, demo::file())?;
    report.check(
        "demo fingerprint",
        check_fingerprint(sound.samples(0), 0x467b_1982_ff66_c5f4),
    );
    Ok(())
}
