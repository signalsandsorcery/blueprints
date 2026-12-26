//! The self-test: the whole arranger, run with no audio device, and proof of what it rendered.
//!
//! 1. **Cuts to the sample**, which is what this blueprint proves and no other does: a song that is cut in hundreds of
//!    places, also in the middle of fades, is the same song, bit for bit. The deliberate break puts one part one frame
//!    late.
//! 2. **What is saved is what is heard**, and both are the arrangement.
//! 3. **Hands**: no change while it plays makes a click.

use std::f64::consts::FRAC_PI_2;
use std::ops::Range;
use std::sync::Arc;

use aethergate::Offline;
use blueprint_testkit::{
    AllocWatch, Outcome, Report, check_fingerprint, check_identical, check_noticed, check_null,
    check_same, check_silent, check_zero, largest_step, peak,
};
use cantrips::clip::{Curve, Fade};
use scriptorium_codec::SampleFormat;

use crate::arrangement::{Arrangement, Placed};
use crate::demo::{self, BAR, RATE};
use crate::document::{Document, Hold};
use crate::engine::{self, Control, FADE_MS, Now};
use crate::save;
use crate::sound::Sound;

const BLOCK: usize = 256;
/// Playing begins and jumps with a fade of this many frames.
const FADE: usize = FADE_MS * RATE as usize / 1000;

type Scenario = fn(&mut Report, &Arc<Arrangement>) -> Result<(), String>;

/// Run every scenario and return the report.
pub fn run() -> Report {
    let scenarios: [(&str, Scenario); 8] = [
        ("cuts", cuts),
        ("into itself", into_itself),
        ("heard and saved", heard_and_saved),
        ("hands", hands),
        ("round and round", round_and_round),
        ("block sizes", block_sizes),
        ("the demo", the_demo),
        ("allocations", allocations),
    ];
    let song = Arc::new(demo::song(&demo::sounds()));
    let mut report = Report::new();
    for (name, scenario) in scenarios {
        if let Err(error) = scenario(&mut report, &song) {
            report.check(name, Err(format!("could not run: {error}")));
        }
    }
    report
}

/// The arrangement read from its beginning, left and right one after the other.
fn read(song: &Arrangement) -> Vec<f32> {
    let mut all = vec![0.0; 2 * song.frames()];
    let (left, right) = all.split_at_mut(song.frames());
    song.read(0, left, right);
    all
}

/// The engine with no device, and everything it has rendered and reported so far.
struct Rig {
    renderer: Offline,
    control: Control,
    left: Vec<f32>,
    reports: Vec<engine::Report>,
}

impl Rig {
    fn new(song: &Arc<Arrangement>) -> Result<Rig, String> {
        let (renderer, mut control) = engine::offline(RATE, BLOCK as u32)?;
        control.show(Arc::clone(song))?;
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

fn cuts(report: &mut Report, song: &Arc<Arrangement>) -> Result<(), String> {
    let whole = read(song);
    let mut document = Document::new(Arrangement::clone(song));
    let mut places = 0;
    // Everywhere, at odd frames, and again and again inside the same fade.
    for n in 0..150usize {
        places += usize::from(document.cut(None, n * 10_007 % song.frames()).is_some());
    }
    for n in 0..40 {
        places += usize::from(document.cut(None, 1_000 + 37 * n).is_some());
    }
    let pieces = document.arrangement().clips().len();
    report.check(
        format!("cuts: the song cut in {places} places is the same song"),
        check_identical(&read(document.arrangement()), &whole)
            .map(|text| format!("{text}; {pieces} clips")),
    );

    // One part of all of them a frame late.
    let late: Vec<Placed> = document
        .arrangement()
        .clips()
        .iter()
        .enumerate()
        .map(|(n, placed)| Placed {
            start: placed.start + usize::from(n == pieces / 2),
            ..placed.clone()
        })
        .collect();
    report.check(
        "cuts: if one part is one frame late, that is noticed",
        check_noticed(check_identical(
            &read(&Arrangement::new(late))[..whole.len() / 2],
            &whole[..whole.len() / 2],
        )),
    );

    // Pulled apart, and put together again.
    let before = Arc::clone(document.arrangement());
    let ids: Vec<u32> = before.clips().iter().map(|placed| placed.id).collect();
    for away in [12_345, -12_345] {
        for id in &ids {
            document.grab(*id, Hold::Clip);
            document.drag(away, 0);
            document.release();
        }
    }
    report.check(
        "cuts: moved away and back, it is the same song",
        check_identical(&read(document.arrangement()), &whole),
    );
    let mut steps = 0;
    while document.undo() {
        steps += 1;
    }
    report.check(
        "cuts: and Undo keeps the last 200 steps",
        check_same("steps", &[steps], &[200]),
    );
    Ok(())
}

/// A clip is cut and the second part is pulled a little over the first. Then one fades into the other, and both are the
/// same sound.
fn into_itself(report: &mut Report, _: &Arc<Arrangement>) -> Result<(), String> {
    let sounds = demo::sounds();
    let mut document = Document::default();
    let id = document
        .place(Arc::clone(&sounds[4]), 0, 0)
        .ok_or("no room")?;
    let whole = read(document.arrangement());
    let second = document.cut(Some(id), BAR).ok_or("not cut")?;
    document.grab(second, Hold::Beginning);
    document.drag(-20_000, 0);
    document.release();
    let start = document.arrangement().clip(second).map(|c| c.start);
    report.check(
        "into itself: two parts of one sound overlap by 20 000 frames",
        check_same("start", &[start], &[Some(BAR - 20_000)]),
    );
    report.check(
        "into itself: and are still that sound",
        check_null(&read(document.arrangement()), &whole, -120.0),
    );
    Ok(())
}

fn heard_and_saved(report: &mut Report, song: &Arc<Arrangement>) -> Result<(), String> {
    let whole = read(song);
    let left = &whole[..song.frames()];
    let mut rig = Rig::new(song)?;
    rig.control.play(0)?;
    rig.render(song.frames() + 1_000, &[BLOCK]);
    report.check(
        "heard: from the beginning it is the arrangement",
        check_identical(&rig.left[..song.frames()], left),
    );
    let last = rig.reports.last().map(|r| (r.now, r.frame));
    report.check(
        "heard: and it ends on its last frame",
        if last == Some((Now::Ended, song.frames() as u64)) {
            check_silent(&rig.left, song.frames()..rig.left.len())
        } else {
            Err(format!("{last:?}"))
        },
    );
    let decode = |bytes: Vec<u8>| Sound::read(bytes).map(|sound| sound.samples().to_vec());
    let saved = decode(save::wav(song, RATE, SampleFormat::F32)?)?;
    report.check(
        "saved: the file is what was heard",
        check_identical(&saved[0], left)
            .and_then(|_| check_identical(&saved[1], &whole[song.frames()..])),
    );

    // The same song, four times as loud.
    let mut loud = song.clips().to_vec();
    for placed in &mut loud {
        placed.clip.gain = 4.0;
    }
    let loud = Arc::new(Arrangement::new(loud));
    let highest = peak(&read(&loud));
    let warnings = |rig: &Rig| rig.reports.iter().filter(|r| r.now == Now::TooLoud).count();
    let quiet = warnings(&rig);
    let mut rig = Rig::new(&loud)?;
    rig.control.play(10 * RATE as usize)?;
    rig.render(2 * RATE as usize, &[BLOCK]);
    let told = warnings(&rig);
    report.check(
        "heard: too loud is told, four times a second at most",
        if quiet == 0 && (1..=8).contains(&told) {
            Ok(format!("{told} times in 2 seconds"))
        } else {
            Err(format!(
                "{quiet} for the song itself, {told} for the loud one"
            ))
        },
    );
    let saved = decode(save::wav(&loud, RATE, SampleFormat::I24)?)?;
    let most = peak(&saved[0]).max(peak(&saved[1]));
    let text = format!("{highest:.2} became {most:.4}");
    report.check(
        "saved: what is too loud for a file is turned down as a whole",
        if highest > 1.0 && (0.988..0.989).contains(&most) {
            Ok(text)
        } else {
            Err(text)
        },
    );
    Ok(())
}

/// A tone whose own steps are small, so that a click would stand out.
fn tone() -> Arc<Sound> {
    let wave = |n: usize| (0.3 * (std::f64::consts::TAU * n as f64 / 400.0).sin()) as f32;
    let samples: Vec<f32> = (0..20 * RATE as usize).map(wave).collect();
    let mut sound = Sound::with_room(RATE, 1, samples.len());
    sound.push([&samples, &samples]);
    Arc::new(sound)
}

/// No step larger than the tone and a fade of 5 ms can make together.
fn check_smooth(x: &[f32]) -> Outcome {
    let own = 2.0 * 0.3 * std::f32::consts::TAU / 400.0;
    // From −0.3 to 0.3 on two tracks at once.
    let limit = own + 2.0 * 2.0 * 0.3 / FADE as f32;
    let (step, at) = largest_step(x);
    let text = format!("the largest step is {step:.5}, allowed are {limit:.5}");
    if step <= limit {
        Ok(text)
    } else {
        Err(format!("{text}, at frame {at}"))
    }
}

/// Everything a hand can do, every 50 ms, while it plays.
fn hands(report: &mut Report, _: &Arc<Arrangement>) -> Result<(), String> {
    let sound = tone();
    let mut document = Document::default();
    let one = document.place(Arc::clone(&sound), 0, 0).ok_or("no room")?;
    let two = document.place(sound, 1, 0).ok_or("no room")?;
    // A second of fade at both ends, so that only the changes could click.
    for (id, hold, by) in [
        (one, Hold::FadeIn, 48_000),
        (one, Hold::FadeOut, -48_000),
        (two, Hold::FadeIn, 48_000),
        (two, Hold::FadeOut, -48_000),
    ] {
        document.grab(id, hold);
        document.drag(by, 0);
        document.release();
    }
    let mut rig = Rig::new(document.arrangement())?;
    rig.control.play(0)?;
    rig.render(2 * RATE as usize, &[BLOCK]);
    let mut changes = 0;
    for n in 0..200isize {
        let id = if n % 2 == 0 { one } else { two };
        match n % 8 {
            0 => document.grab(id, if n % 4 < 2 { Hold::Clip } else { Hold::End }),
            1..=3 => {
                document.drag(n * 131 % 997, 0);
                true
            }
            4 => document.release(),
            5 => document.set_level(id, -((n % 7) as f32)),
            6 => document.undo(),
            _ => document.redo(),
        };
        rig.control.show(Arc::clone(document.arrangement()))?;
        changes += 1;
        if n % 40 == 39 {
            rig.control.play(120_000 + 1_234 * n.unsigned_abs())?;
        }
        rig.render(2_400, &[BLOCK]);
    }
    report.check(
        format!("hands: {changes} changes while it plays make no click"),
        check_smooth(&rig.left),
    );
    let end = rig.left.len();
    rig.control.stop()?;
    rig.render(9_600, &[BLOCK]);
    report.check(
        "hands: Stop fades, and then it is silent",
        check_smooth(&rig.left)
            .and_then(|_| check_silent(&rig.left, end + FADE + BLOCK..rig.left.len())),
    );
    report.check(
        "hands: every report was read",
        check_zero("lost", rig.control.lost()),
    );
    Ok(())
}

fn round_and_round(report: &mut Report, _: &Arc<Arrangement>) -> Result<(), String> {
    let sounds = demo::sounds();
    let mut document = Document::default();
    document
        .place(Arc::clone(&sounds[0]), 0, 0)
        .ok_or("no room")?;
    let song = Arc::clone(document.arrangement());
    let once = read(&song);
    let length = song.frames();
    let mut rig = Rig::new(&song)?;
    rig.control.set_again(true)?;
    rig.control.play(0)?;
    rig.render(3 * length, &[BLOCK]);
    // Behind the turn's fade each round is the first one.
    let rounds = (1..3).map(|n| {
        let from = n * length + FADE;
        check_identical(&rig.left[from..(n + 1) * length], &once[FADE..length])
    });
    report.check(
        "round and round: each round begins on its frame",
        rounds
            .collect::<Result<Vec<_>, _>>()
            .map(|all| all.join(", ")),
    );
    let turns: Vec<u64> = rig.reports[1..].iter().map(|r| r.frame).collect();
    report.check(
        "round and round: and the page is told so",
        check_same("turns", &turns, &[length as u64, 2 * length as u64]),
    );
    Ok(())
}

fn block_sizes(report: &mut Report, song: &Arc<Arrangement>) -> Result<(), String> {
    let play = |sizes: &[usize]| {
        let mut rig = Rig::new(song)?;
        rig.control.play(BAR + 77)?;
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
    Ok(())
}

/// The frames in which one sound fades into another one. Those fades are a sine, and the last bit of a system's sine is
/// its own. All else in the song is plain arithmetic, and the same number on every system.
fn crossings(song: &Arrangement) -> Vec<Range<usize>> {
    let crossing = |placed: &&Placed| placed.clip.fade_in.curve == Curve::EqualPower;
    let heard = song.heard().iter().filter(crossing);
    heard
        .map(|placed| placed.start..placed.start + placed.clip.fade_in.length)
        .collect()
}

/// One side of these frames, worked out from the clips' numbers with twice the digits.
fn by_hand(song: &Arrangement, side: usize, frames: Range<usize>, curve: Curve) -> Vec<f32> {
    let level = |fade: Fade, at: usize| {
        let line = ((at + fade.beyond) as f64 + 0.5) / fade.length as f64;
        match (at < fade.inside(), fade.curve) {
            (false, _) => 1.0,
            (true, Curve::EqualPower) if curve == Curve::EqualPower => (line * FRAC_PI_2).sin(),
            (true, _) => line,
        }
    };
    let sound = |frame: usize| {
        let sounding = |placed: &&Placed| (placed.start..placed.end()).contains(&frame);
        let clips = song.heard().iter().filter(sounding).map(|placed| {
            let (clip, at) = (&placed.clip, frame - placed.start);
            // A sound with one channel goes to both sides.
            let channels = clip.source.samples();
            f64::from(channels[side.min(channels.len() - 1)][clip.from + at])
                * f64::from(clip.gain)
                * level(clip.fade_in, at)
                * level(clip.fade_out, clip.frames - 1 - at)
        });
        clips.sum::<f64>() as f32
    };
    frames.map(sound).collect()
}

fn the_demo(report: &mut Report, song: &Arc<Arrangement>) -> Result<(), String> {
    let whole = read(song);
    let crossings = crossings(song);
    let mut arithmetic = whole.clone();
    let (mut crossed, mut wanted, mut straight) = (Vec::new(), Vec::new(), Vec::new());
    for side in 0..2 {
        for frames in &crossings {
            let here = side * song.frames() + frames.start..side * song.frames() + frames.end;
            crossed.extend_from_slice(&whole[here.clone()]);
            arithmetic[here].fill(0.0);
            wanted.extend(by_hand(song, side, frames.clone(), Curve::EqualPower));
            straight.extend(by_hand(song, side, frames.clone(), Curve::Straight));
        }
    }
    report.check(
        "the demo: fingerprint of all that is plain arithmetic, the same on every system",
        check_fingerprint(&arithmetic, 0x6eaa_a6fd_2dc1_b311),
    );
    report.check(
        "the demo: where one sound fades into another, as worked out by hand but for a system's last bits",
        check_null(&crossed, &wanted, -120.0),
    );
    report.check(
        "the demo: if those fades were straight lines, that is noticed",
        check_noticed(check_null(&crossed, &straight, -120.0)),
    );
    let highest = peak(&whole);
    report.check(
        "the demo: it stays below full level",
        if (0.4..=0.97).contains(&highest) {
            Ok(format!("the loudest sample is {highest:.3}"))
        } else {
            Err(format!("the loudest sample is {highest:.3}"))
        },
    );
    Ok(())
}

/// Nothing allocates while it plays, also not when a new arrangement arrives every 5 ms. They are made before: that is
/// the hand's side and may take memory.
fn allocations(report: &mut Report, song: &Arc<Arrangement>) -> Result<(), String> {
    let mut document = Document::new(Arrangement::clone(song));
    let mut many = vec![Arc::clone(song)];
    for n in 1..16 {
        document.cut(None, n * 95_000);
        many.push(Arc::clone(document.arrangement()));
    }
    let (mut renderer, mut control) = engine::offline(RATE, BLOCK as u32)?;
    control.show(Arc::clone(song))?;
    control.set_again(true)?;
    control.play(0)?;
    let mut block = vec![0.0f32; 2 * BLOCK];
    let mut run = |blocks: usize| {
        let (mut refused, mut loudest) = (0, 0.0f32);
        for n in 0..blocks {
            refused += usize::from(control.show(Arc::clone(&many[n % many.len()])).is_err());
            if n % 500 == 250 {
                refused += usize::from(control.play(n * 1_013 % song.frames()).is_err());
            }
            renderer.render(&mut block);
            loudest = block.iter().fold(loudest, |most, x| most.max(x.abs()));
            while control.report().is_some() {}
        }
        (refused, loudest)
    };
    run(200);
    let watch = AllocWatch::start();
    let (refused, loudest) = run(11_250);
    let outcome = watch.check_none();
    report.check("allocations: none in a minute with 11 250 changes", outcome);
    let text = format!("{refused} refused, the loudest sample {loudest:.2}");
    report.check(
        "allocations: and it was playing",
        if refused == 0 && loudest > 0.3 {
            Ok(text)
        } else {
            Err(text)
        },
    );
    Ok(())
}
