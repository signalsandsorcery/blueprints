//! The self-test: the whole engine, run with no audio device, and proof of what it rendered.
//!
//! The files are noise from a fixed recipe, in which every frame differs from every other. So a sample says which frame of
//! which file it is, and the output must be the files' own samples, bit for bit, wherever nothing fades.

use aethergate::Offline;
use blueprint_testkit::{
    AllocWatch, Outcome, Report, check_fingerprint, check_identical, check_same, check_silent,
    check_zero, db, peak, residual,
};
use cantrips::sampler::Source;
use scriptorium_codec::{SampleFormat, encode_wav};

use crate::demo;
use crate::engine::{self, Control, FADE_MS, Now, Report as Heard};
use crate::track::Track;

const RATE: u32 = 48_000;
const BLOCK: usize = 256;
/// The frames of a fade, at [`RATE`].
const FADE: usize = (FADE_MS * RATE as f32 / 1000.0) as usize;

type Scenario = fn(&mut Report) -> Result<(), String>;

/// Run every scenario and return the report.
pub fn run() -> Report {
    let scenarios: [(&str, Scenario); 8] = [
        ("no gap", no_gap),
        ("one recording in two files", one_recording),
        ("jumps", jumps),
        ("pause", pause),
        ("loops", loops),
        ("other sample rates", other_rates),
        ("levels", levels),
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

/// Noise as a WAV file of 24-bit samples, read back as a track.
fn noise(seed: u32, frames: usize, rate: u32) -> Result<Track, String> {
    let mut state = seed;
    let mut channel = || -> Vec<f32> {
        (0..frames)
            .map(|_| {
                state = state.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
                (state >> 8) as f32 / 16_777_216.0 - 0.5
            })
            .collect()
    };
    let channels = [channel(), channel()];
    let bytes = encode_wav(&channels, rate, SampleFormat::I24).map_err(|e| format!("{e:?}"))?;
    Ok(Track::read(bytes)?.0)
}

/// The left channel. The right one is compared where it matters.
fn left(track: &Track) -> &[f32] {
    track.channel(0).unwrap_or_default()
}

fn right(track: &Track) -> &[f32] {
    track.channel(1).unwrap_or_default()
}

/// The engine with no device, and everything it has rendered so far.
struct Rig {
    renderer: Offline,
    control: Control,
    left: Vec<f32>,
    right: Vec<f32>,
    reports: Vec<Heard>,
    scratch: Vec<f32>,
}

impl Rig {
    fn new() -> Result<Rig, String> {
        let (renderer, control) = engine::offline(RATE, BLOCK as u32)?;
        Ok(Rig {
            renderer,
            control,
            left: Vec::new(),
            right: Vec::new(),
            reports: Vec::new(),
            scratch: vec![0.0; 2 * BLOCK],
        })
    }

    /// Render up to output frame `until`, in blocks of these sizes. An order given after it is heard from there on.
    fn render_to(&mut self, until: usize, sizes: &[usize]) {
        for size in sizes.iter().cycle() {
            let left = until.saturating_sub(self.left.len());
            if left == 0 {
                break;
            }
            let block = &mut self.scratch[..2 * left.min(*size)];
            self.renderer.render(block);
            for frame in block.as_chunks::<2>().0 {
                self.left.push(frame[0]);
                self.right.push(frame[1]);
            }
        }
        while let Some(heard) = self.control.report() {
            self.reports.push(heard);
        }
    }
}

/// Two files one after the other: the output is the one's samples and then the other's, and nothing else.
fn no_gap(report: &mut Report) -> Result<(), String> {
    let (one, two) = (noise(1, 50_123, RATE)?, noise(2, 31_007, RATE)?);
    let whole_left = [left(&one), left(&two)].concat();
    let whole_right = [right(&one), right(&two)].concat();
    for sizes in [&[256][..], &[1, 100, 37, 128, 255], &[128]] {
        let mut rig = Rig::new()?;
        rig.control.add(1, one.clone());
        rig.control.add(2, two.clone());
        rig.control.switch(1, 1.0, 0)?;
        rig.control.set_next(2, 1.0)?;
        rig.control.play()?;
        rig.render_to(whole_left.len() + 5_000, sizes);
        let name = format!("no gap, blocks of {sizes:?}");
        report.check(
            format!("{name}: the output is both files, bit for bit"),
            check_identical(&rig.left[..whole_left.len()], &whole_left).and(check_identical(
                &rig.right[..whole_right.len()],
                &whole_right,
            )),
        );
        report.check(
            format!("{name}: then silence"),
            check_silent(&rig.left, whole_left.len()..rig.left.len()),
        );
        let heard = |frame: usize, id, at, now| Heard {
            frame: frame as u64,
            id,
            at,
            now,
        };
        report.check(
            format!("{name}: the page is told each frame"),
            check_same(
                "reports",
                &rig.reports,
                &[
                    heard(0, 1, 0, Now::Paused),
                    heard(0, 1, 0, Now::Playing),
                    heard(50_123, 2, 0, Now::Playing),
                    heard(81_130, 2, 31_007, Now::Ended),
                ],
            ),
        );
        report.check(format!("{name}: nothing refused"), trouble(&rig));
    }
    Ok(())
}

fn trouble(rig: &Rig) -> Outcome {
    check_zero("notes refused or reports lost", rig.control.trouble())
}

/// The demo's two halves of one recording, played one after the other, are that recording.
fn one_recording(report: &mut Report) -> Result<(), String> {
    let mut rig = Rig::new()?;
    let mut whole = Vec::new();
    let mut cut = 0;
    for (id, file) in (0..2).zip(demo::files()) {
        let (track, _) = Track::read(file)?;
        cut = whole.len();
        whole.extend_from_slice(left(&track));
        rig.control.add(id, track);
    }
    rig.control.switch(0, 1.0, 0)?;
    rig.control.set_next(1, 1.0)?;
    rig.control.play()?;
    rig.render_to(whole.len(), &[BLOCK]);
    report.check(
        "the demo's two halves are one recording again",
        check_identical(&rig.left, &whole),
    );
    // Without the engine: how much a single frame of silence at the cut would show.
    let mut gap = whole.clone();
    gap.insert(cut, 0.0);
    gap.pop();
    report.check(
        "one frame of silence at the cut would show",
        match check_identical(&gap, &whole) {
            Err(why) => Ok(why),
            Ok(_) => Err("it does not".into()),
        },
    );
    report.check(
        "demo fingerprint",
        check_fingerprint(&rig.left, 0xd813_e8dc_2629_1133),
    );
    Ok(())
}

/// A jump from `old` to `new`, both from the jump's frame on: in the fade it is neither louder than both nor anywhere else
/// than between them, and after it the output is `new`, bit for bit.
fn check_jump(out: &[f32], old: &[f32], new: &[f32]) -> Outcome {
    check_identical(&out[FADE..], &new[FADE..out.len()])?;
    for (n, (out, (old, new))) in out.iter().zip(old.iter().zip(new)).take(FADE).enumerate() {
        let (low, high) = (old.min(*new) - 1e-6, old.max(*new) + 1e-6);
        if !(low..=high).contains(out) {
            return Err(format!(
                "frame {n} of the fade is {out}, not between {old} and {new}"
            ));
        }
    }
    // The first frame is nearly all old, the last nearly all new.
    let from_old = (out[0] - old[0]).abs();
    if from_old > 1e-3 {
        return Err(format!("the jump itself steps by {from_old}"));
    }
    Ok(format!("exact after {FADE} frames of fade"))
}

fn jumps(report: &mut Report) -> Result<(), String> {
    let track = noise(3, 200_000, RATE)?;
    let source = left(&track).to_vec();
    let mut rig = Rig::new()?;
    rig.control.add(7, track);
    rig.control.switch(7, 1.0, 0)?;
    rig.control.play()?;
    // Jump at output frame 10 001 to frame 150 000, at 20 345 back to 5, and at 30 000 to 77 777.
    rig.render_to(10_001, &[BLOCK, 99]);
    rig.control.seek(150_000)?;
    rig.render_to(20_345, &[BLOCK, 99]);
    rig.control.seek(5)?;
    rig.render_to(30_000, &[BLOCK, 99]);
    rig.control.seek(77_777)?;
    rig.render_to(40_000, &[BLOCK, 99]);
    let mut old = 10_001;
    for (from, until, to) in [
        (10_001, 20_345, 150_000),
        (20_345, 30_000, 5),
        (30_000, 40_000, 77_777),
    ] {
        report.check(
            format!("a jump at output frame {from} lands on frame {to}"),
            check_jump(&rig.left[from..until], &source[old..], &source[to..]),
        );
        old = to + until - from;
    }

    // On a sine a click would be a step larger than the sine's own.
    let wave: Vec<f32> = (0..96_000)
        .map(|n| (n as f64 * 220.0 * std::f64::consts::TAU / 48_000.0).sin() as f32 * 0.5)
        .collect();
    let bytes = encode_wav(&[&wave], RATE, SampleFormat::F32).map_err(|e| format!("{e:?}"))?;
    let mut rig = Rig::new()?;
    rig.control.add(1, Track::read(bytes)?.0);
    rig.control.switch(1, 1.0, 0)?;
    rig.control.play()?;
    let own = wave
        .windows(2)
        .fold(0.0f32, |m, w| m.max((w[1] - w[0]).abs()));
    for n in 1..60 {
        rig.render_to(n * 1_000, &[BLOCK]);
        rig.control.seek((n * 7_919) % 90_000)?;
    }
    rig.render_to(61_000, &[BLOCK]);
    let (step, at) = blueprint_testkit::largest_step(&rig.left);
    // The fade itself adds at most its own steepest slope: 1.5 over its length, times the distance of two full waves.
    let most = own + 1.5 / FADE as f32;
    let text = format!("largest step {step:.4} at frame {at}, the sine's own is {own:.4}");
    report.check(
        "59 jumps in a sine make no click",
        if step <= most { Ok(text) } else { Err(text) },
    );
    report.check("jumps: nothing refused", trouble(&rig));
    Ok(())
}

fn pause(report: &mut Report) -> Result<(), String> {
    let track = noise(4, 100_000, RATE)?;
    let source = left(&track).to_vec();
    let mut rig = Rig::new()?;
    rig.control.add(1, track);
    rig.control.switch(1, 1.0, 1_000)?;
    rig.control.play()?;
    rig.render_to(9_000, &[BLOCK]);
    rig.control.pause()?;
    rig.render_to(20_000, &[BLOCK]);
    rig.control.play()?;
    rig.render_to(30_000, &[BLOCK]);
    report.check(
        "a pause falls silent after its fade",
        check_silent(&rig.left, 9_000 + FADE..20_000),
    );
    report.check(
        "and it goes on where it stood",
        check_identical(
            &rig.left[20_000 + FADE..30_000],
            &source[10_000 + FADE..20_000],
        ),
    );
    // Jump while it stands: silent, and the next Play begins there.
    rig.control.pause()?;
    rig.render_to(31_000, &[BLOCK]);
    rig.control.seek(60_000)?;
    rig.render_to(32_000, &[BLOCK]);
    rig.control.play()?;
    rig.render_to(33_000, &[BLOCK]);
    report.check(
        "a jump while it stands makes no sound",
        check_silent(&rig.left, 30_000 + FADE..32_000),
    );
    report.check(
        "and Play begins there",
        check_identical(&rig.left[32_000 + FADE..], &source[60_000 + FADE..61_000]),
    );
    // To the end, and Play again.
    rig.control.seek(99_000)?;
    rig.render_to(35_000, &[BLOCK]);
    rig.control.play()?;
    rig.render_to(36_000, &[BLOCK]);
    report.check(
        "after the end Play begins at the beginning",
        check_identical(&rig.left[35_000..], &source[..1_000]),
    );
    Ok(())
}

fn loops(report: &mut Report) -> Result<(), String> {
    let track = noise(5, 100_000, RATE)?;
    let source = left(&track).to_vec();
    let mut rig = Rig::new()?;
    rig.control.add(1, track.clone());
    rig.control.switch(1, 1.0, 0)?;
    rig.control.play()?;
    rig.render_to(5_000, &[BLOCK]);
    let (from, to) = (10_000, 17_321);
    rig.control.set_loop(Some((from, to)))?;
    let rounds = 4;
    let end = to + rounds * (to - from);
    rig.render_to(end - 1_000, &[BLOCK, 31]);
    rig.control.set_loop(None)?;
    rig.render_to(end + 2_000, &[BLOCK]);
    report.check(
        "up to the loop's end nothing changes",
        check_identical(&rig.left[..to], &source[..to]),
    );
    for round in 0..rounds {
        let at = to + round * (to - from);
        report.check(
            format!("round {} begins on its frame", round + 1),
            check_jump(
                &rig.left[at..at + to - from],
                &source[to..],
                &source[from..],
            ),
        );
    }
    report.check(
        "without the loop it plays on past its end",
        check_identical(&rig.left[end..], &source[to..to + 2_000]),
    );
    // A loop set behind the place that plays.
    rig.control.set_loop(Some((2_000, 4_000)))?;
    rig.render_to(end + 3_000, &[BLOCK]);
    report.check(
        "a loop set behind the place goes to its beginning at once",
        check_identical(
            &rig.left[end + 2_000 + FADE..],
            &source[2_000 + FADE..3_000],
        ),
    );

    // The whole file: its last frame is followed by its first.
    let mut rig = Rig::new()?;
    rig.control.add(1, track);
    rig.control.switch(1, 1.0, 0)?;
    rig.control.set_loop(Some((0, source.len())))?;
    rig.control.play()?;
    rig.render_to(2 * source.len(), &[BLOCK]);
    report.check(
        "a whole file repeats with no gap and no fade",
        check_identical(&rig.left, &[&source[..], &source].concat()),
    );
    report.check("loops: nothing refused", trouble(&rig));
    Ok(())
}

/// Files of other sample rates play at the right speed and pitch, and still with no gap.
fn other_rates(report: &mut Report) -> Result<(), String> {
    for rate in [44_100u32, 96_000, 22_050] {
        // One sine cut in two files. Played one after the other it must be one sine at the device's rate.
        let hz = 441.0;
        let count = rate as usize;
        let turn = std::f64::consts::TAU * hz;
        let wave: Vec<f32> = (0..2 * count)
            .map(|n| ((n as f64 * turn / f64::from(rate)).sin() * 0.5) as f32)
            .collect();
        let mut rig = Rig::new()?;
        for (id, half) in wave.chunks(count).enumerate() {
            let bytes =
                encode_wav(&[half], rate, SampleFormat::F32).map_err(|e| format!("{e:?}"))?;
            rig.control.add(id as u32, Track::read(bytes)?.0);
        }
        rig.control.switch(0, 1.0, 0)?;
        rig.control.set_next(1, 1.0)?;
        rig.control.play()?;
        rig.render_to(2 * RATE as usize, &[BLOCK]);
        let ideal: Vec<f32> = (0..rig.left.len())
            .map(|n| ((n as f64 * turn / f64::from(RATE)).sin() * 0.5) as f32)
            .collect();
        // At a file's edge the converter has no more samples to look at, so those few frames are judged apart.
        let rest = residual(&rig.left, &ideal);
        let cut = RATE as usize;
        let inside = peak(&rest[200..cut - 200]).max(peak(&rest[cut + 200..2 * cut - 200]));
        let text = format!("{:.0} dB below the sine", -db(f64::from(inside) / 0.5));
        report.check(
            format!("{rate} Hz at {RATE} Hz: the right pitch, for both files"),
            if inside < 1e-3 { Ok(text) } else { Err(text) },
        );
        report.check(
            format!("{rate} Hz: the second file begins on its frame"),
            check_same(
                "frame",
                &[rig.reports.last().map(|r| (r.frame, r.id))],
                &[Some((u64::from(RATE), 1))],
            ),
        );
        let edge = peak(&rest[cut - 200..cut + 200]);
        report.note(
            format!("{rate} Hz: at the change of files"),
            format!("{:.0} dB below the sine", -db(f64::from(edge) / 0.5)),
        );
    }
    Ok(())
}

fn levels(report: &mut Report) -> Result<(), String> {
    let (one, two) = (noise(6, 20_000, RATE)?, noise(7, 20_000, RATE)?);
    let half = |x: &[f32]| -> Vec<f32> { x.iter().map(|x| 0.5 * x).collect() };
    let expected = [half(left(&one)), left(&two).to_vec()].concat();
    let source = left(&two).to_vec();
    let mut rig = Rig::new()?;
    rig.control.add(1, one);
    rig.control.add(2, two);
    rig.control.switch(1, 0.5, 0)?;
    rig.control.set_next(2, 1.0)?;
    rig.control.play()?;
    rig.render_to(30_000, &[BLOCK]);
    report.check(
        "each file has its own level from its first frame",
        check_identical(&rig.left, &expected[..30_000]),
    );
    rig.control.set_gain(0.5)?;
    rig.render_to(35_000, &[BLOCK]);
    report.check(
        "a new level leaves the place as it is",
        check_jump(
            &rig.left[30_000..],
            &source[10_000..],
            &half(&source[10_000..]),
        ),
    );
    Ok(())
}

/// A minute with orders all the time, while no memory may be asked for on either side.
fn allocations(report: &mut Report) -> Result<(), String> {
    let mut rig = Rig::new()?;
    for id in 0..3 {
        rig.control
            .add(id, noise(8 + id, 150_000, 44_100 + 3_900 * id)?);
    }
    rig.control.switch(0, 1.0, 0)?;
    rig.control.play()?;
    let mut block = vec![0.0f32; 2 * BLOCK];
    rig.renderer.render(&mut block);
    let watch = AllocWatch::start();
    let mut heard = 0;
    for n in 0..11_250usize {
        let c = &mut rig.control;
        match n % 100 {
            10 => c.seek(n * 13 % 140_000)?,
            20 => c.set_loop(Some((n * 7 % 100_000, n * 7 % 100_000 + 3_000)))?,
            50 => c.set_loop(None)?,
            60 => c.pause()?,
            62 => c.play()?,
            70 => c.set_next((n / 100 % 3) as u32, 0.7)?,
            71 => c.seek(149_000)?,
            90 => c.switch((n / 100 % 3) as u32, 1.0, 5_000)?,
            _ => {}
        }
        rig.renderer.render(&mut block);
        while rig.control.report().is_some() {
            heard += 1;
        }
    }
    report.check("a minute of orders asks for no memory", watch.check_none());
    let text = format!("{heard} reports");
    report.check(
        "and all that happened",
        if heard > 900 { Ok(text) } else { Err(text) },
    );
    report.check("a minute of orders: nothing refused", trouble(&rig));
    // Off the shelf: the memory goes when the audio side has let go.
    for id in 0..3 {
        rig.control.remove(id);
    }
    Ok(())
}
