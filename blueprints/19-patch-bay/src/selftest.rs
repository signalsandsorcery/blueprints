//! The self-test: the whole bay, run with no audio device, and proof of what it rendered.
//!
//! 1. **The null test.** The built-in patch must equal, sample for sample, the same chain written out here by hand from
//!    the kit's own oscillator, filter and delay, with no graph.
//! 2. **The other half.** One half of a bay plays on the left and the other on the right. While the left half is pulled
//!    apart and put together again, the right must be bit for bit what it is when nobody touches anything.
//! 3. **A thousand moves.** One cable goes to and fro a thousand times while it sounds, most of them inside the fade of
//!    the one before. No step, nothing louder, no memory asked for in the callback, and at the end the sound of a bay
//!    that was built that way at once.
//! 4. **Knobs, a refused circle, a loaded patch, a full bay.**

use aethergate::Offline;
use blueprint_testkit::{
    AllocWatch, Outcome, Report, as_callback, check_identical, check_noticed, check_null,
    check_same, from_db, largest_step, peak,
};
use cantrips::delay::{DelayConfig, StereoDelay};
use cantrips_synth::{Envelope, Filter, Oscillator, Shape};

use crate::bay::{self, Bay};
use crate::module::HIT;
use crate::patch::{DEMO, Kind, MOST_MODULES, Patch};

const RATE: u32 = 48_000;
const SECOND: usize = RATE as usize;
const BLOCK: usize = 64;

type Scenario = fn(&mut Report) -> Result<(), String>;

/// Run every scenario and return the report.
pub fn run() -> Report {
    let scenarios: [(&str, Scenario); 10] = [
        ("by hand", by_hand),
        ("the other half", other_half),
        ("the first cable", first_cable),
        ("a thousand moves", thousand_moves),
        ("turned round", turned_round),
        ("knobs", knobs),
        ("a circle", circle),
        ("a loaded patch", loaded),
        ("a full bay", full_bay),
        ("block sizes", block_sizes),
    ];
    let mut report = Report::new();
    for (name, scenario) in scenarios {
        if let Err(error) = scenario(&mut report) {
            report.check(name, Err(format!("could not run: {error}")));
        }
    }
    report
}

fn expect(fine: bool, text: String) -> Outcome {
    if fine { Ok(text) } else { Err(text) }
}

/// A bay with no device, and everything it has rendered so far.
struct Rig {
    renderer: Offline,
    bay: Bay,
    left: Vec<f32>,
    right: Vec<f32>,
    /// Turns in which something had to wait.
    waited: usize,
}

impl Rig {
    fn new(text: &str) -> Result<Rig, String> {
        let (renderer, engine) = bay::offline(RATE, 256)?;
        Ok(Rig {
            renderer,
            bay: Bay::new(engine, Patch::from_text(text)?),
            left: Vec::new(),
            right: Vec::new(),
            waited: 0,
        })
    }

    fn tell(&mut self, line: &str) -> Result<(), String> {
        self.bay.patch.tell(line).map_err(|e| e.to_string())
    }

    /// One turn and one block, as in a callback: memory asked for or freed in it ends the program.
    fn block(&mut self, frames: usize) -> Result<(), String> {
        self.waited += usize::from(!self.bay.turn()?);
        let mut block = [0.0f32; 512];
        let block = &mut block[..2 * frames];
        as_callback(|| self.renderer.render(block));
        for frame in block.as_chunks::<2>().0 {
            self.left.push(frame[0]);
            self.right.push(frame[1]);
        }
        Ok(())
    }

    /// Render up to frame `until`, in blocks of [`BLOCK`].
    fn to(&mut self, until: usize) -> Result<(), String> {
        while self.left.len() < until {
            self.block(BLOCK.min(until - self.left.len()))?;
        }
        Ok(())
    }
}

/// The built-in patch without a bay: every sample of it, from the kit's parts alone.
fn demo_by_hand(frames: usize) -> [Vec<f32>; 2] {
    let hit = || {
        let mut envelope = Envelope::new(RATE);
        let [attack, decay, sustain, release] = HIT;
        envelope.set(attack, decay, sustain, release);
        envelope
    };
    let mut bass = (Oscillator::new(RATE, Shape::Saw), hit());
    let mut bell = (Oscillator::new(RATE, Shape::Sine), hit());
    let mut filter = Filter::new(RATE);
    filter.set(700.0, 5.0);
    let mut echo = StereoDelay::new(
        SECOND,
        DelayConfig {
            delay_samples: 18_000, // 0.375 s
            feedback: 0.55,
            damping: 0.3,
            mix: 1.0,
        },
    );
    let mut out = [Vec::with_capacity(frames), Vec::with_capacity(frames)];
    for at in 0..frames {
        // A bar has 96 000 frames: eight hits are 12 000 apart, three are 32 000.
        if at % 12_000 == 0 {
            bass.1.gate(true);
        }
        if at % 32_000 == 0 {
            bell.1.gate(true);
        }
        let low = filter.tick(bass.0.tick(55.0) * bass.1.tick() * 0.35);
        let high = bell.0.tick(440.0) * bell.1.tick() * 0.16;
        let (l, r) = (high * (1.0 - 0.4), high);
        let (wet_l, wet_r) = echo.process_sample(l, r);
        out[0].push((low + (0.5 * l + 0.5 * wet_l)) * 0.8);
        out[1].push((low + (0.5 * r + 0.5 * wet_r)) * 0.8);
    }
    out
}

fn by_hand(report: &mut Report) -> Result<(), String> {
    let frames = 4 * SECOND;
    let mut rig = Rig::new(DEMO)?;
    rig.to(frames)?;
    let [left, right] = demo_by_hand(frames);
    report.check(
        "by hand: loud enough to mean something, and under the ceiling",
        expect(
            peak(&left) > 0.1 && peak(&left) < from_db(-3.0) as f32,
            format!("peak {:.3}", peak(&left)),
        ),
    );
    report.check(
        "by hand: left is the chain written out, sample for sample",
        check_identical(&rig.left, &left),
    );
    report.check(
        "by hand: right is the chain written out, sample for sample",
        check_identical(&rig.right, &right),
    );
    Ok(())
}

/// A bass on the left, a bell with an echo on the right.
const HALVES: &str = "\
osc1 pitch=110 shape=saw level=0.2 pan=-1
osc2 pitch=660 shape=sine level=0.2 beat=8 pan=1
osc3 pitch=165 shape=pulse level=0.1 pan=-1
filter1 cutoff=900 resonance=3
filter2 cutoff=3000
echo1 time=0.2 feedback=0.6 mix=0.5
osc1 > filter1
filter1 > out
osc2 > filter2
filter2 > echo1
echo1 > out
";

/// Plays the two halves, and does the next of these lines every 50 ms from the first second on.
fn halves(lines: &[&str]) -> Result<Rig, String> {
    let mut rig = Rig::new(HALVES)?;
    rig.to(SECOND)?;
    for n in 0..60 {
        if let Some(line) = lines.get(n % lines.len().max(1)) {
            rig.tell(line)?;
        }
        rig.to(SECOND + (n + 1) * SECOND / 20)?;
    }
    rig.to(5 * SECOND)?;
    Ok(rig)
}

fn other_half(report: &mut Report) -> Result<(), String> {
    let still = halves(&[])?;
    // It ends where it began, so it can go round.
    let rewired = halves(&[
        "osc1 x filter1",
        "osc3 > filter1",
        "osc1 > out",
        "add echo",
        "filter1 > echo2",
        "echo2 > out",
        "filter1 x out",
        "remove echo2",
        "filter1 > out",
        "osc1 x out",
        "osc3 x filter1",
        "osc1 > filter1",
    ])?;
    report.check(
        "the other half: both halves sound",
        expect(
            peak(&still.left) > 0.05 && peak(&still.right) > 0.05,
            format!(
                "peaks {:.2} and {:.2}",
                peak(&still.left),
                peak(&still.right)
            ),
        ),
    );
    report.check(
        "the other half: 60 changes on the left are heard on the left",
        check_noticed(check_identical(&rewired.left, &still.left)),
    );
    report.check(
        "the other half: and the right is bit for bit as if nobody had touched the bay",
        check_identical(&rewired.right, &still.right),
    );
    // The deliberate break: a cable of the right half goes out and in.
    let touched = halves(&["osc2 x filter2", "osc2 > filter2"])?;
    report.check(
        "the other half: a cable pulled on the right is noticed",
        check_noticed(check_identical(&touched.right, &still.right)),
    );
    Ok(())
}

/// A tone that goes through one filter or the other.
const TWO_WAYS: &str = "\
osc1 pitch=200 shape=sine level=0.5
filter1 cutoff=2000 resonance=0.7
filter2 cutoff=300 resonance=0.7
filter1 > out
filter2 > out
osc1 > filter1
";

fn thousand_moves(report: &mut Report) -> Result<(), String> {
    let still = {
        let mut rig = Rig::new(TWO_WAYS)?;
        rig.to(4 * SECOND)?;
        rig
    };
    let mut rig = Rig::new(TWO_WAYS)?;
    rig.to(SECOND)?;
    // Moves 1.3 ms apart, and now and then a pause in which a fade can end.
    let mut inside = 0;
    for n in 0..1_000 {
        let lines = match n % 2 {
            0 => ["osc1 x filter1", "osc1 > filter2"],
            _ => ["osc1 x filter2", "osc1 > filter1"],
        };
        for line in lines {
            rig.tell(line)?;
        }
        let blocks = if n % 10 == 9 { 6 } else { 1 };
        inside += usize::from(blocks == 1);
        for _ in 0..blocks {
            rig.block(BLOCK)?;
        }
    }
    let moved = rig.left.len();
    rig.to(4 * SECOND)?;
    report.check(
        "a thousand moves: the cable is where it was put last",
        check_same("cables", rig.bay.patch.cables(), still.bay.patch.cables()),
    );
    report.check(
        "a thousand moves: none had to wait",
        expect(
            rig.waited == 0,
            format!(
                "{} turns had to wait; {inside} moves came inside a fade",
                rig.waited
            ),
        ),
    );
    // What the tone itself steps by, and what a fade of 5 ms over the whole of it can add.
    let loudest = peak(&still.left);
    let limit = largest_step(&still.left[SECOND..]).0 + loudest * std::f32::consts::PI / 480.0;
    let step = largest_step(&rig.left[SECOND - 1..]);
    report.check(
        "a thousand moves: no click",
        expect(
            step.0 <= limit * 1.01,
            format!(
                "largest step {:.4} at frame {}, allowed {limit:.4}",
                step.0, step.1
            ),
        ),
    );
    // The deliberate break: the same cable cut with no fade, on the top of the wave.
    let mut cut = still.left[SECOND..2 * SECOND].to_vec();
    let top = cut.iter().position(|x| *x > 0.95 * loudest).unwrap_or(0);
    cut[top..].fill(0.0);
    let hard = largest_step(&cut).0;
    report.check(
        "a thousand moves: a cable cut without a fade is noticed",
        check_noticed(expect(hard <= limit * 1.01, format!("a step of {hard:.4}"))),
    );
    report.check(
        "a thousand moves: never louder than the tone at rest",
        expect(
            peak(&rig.left) <= loudest * 1.02,
            format!("peak {:.4}, at rest {loudest:.4}", peak(&rig.left)),
        ),
    );
    let settled = moved + SECOND / 2;
    report.check(
        "a thousand moves: then it sounds like a bay that was built that way at once",
        check_null(&rig.left[settled..], &still.left[settled..], -100.0),
    );
    report.check(
        "a thousand moves: the callback asked for no memory and freed none",
        if AllocWatch::installed() {
            Ok("the guarded allocator would have ended the program".into())
        } else {
            Err("the guarded allocator is not installed".into())
        },
    );
    Ok(())
}

/// Two modules in a row change places, again and again: the old cables fade while the new ones would make a circle of it.
/// The cables of the first patch came in without a fade. They must not go like that.
fn first_cable(report: &mut Report) -> Result<(), String> {
    let mut still = Rig::new(TWO_WAYS)?;
    still.to(2 * SECOND)?;
    let sound = &still.left[SECOND..];
    let loudest = peak(sound);
    let limit = largest_step(sound).0 + loudest * std::f32::consts::PI / 480.0;
    // Where a cut would be loudest: on the top of the wave.
    let top = sound.iter().position(|x| *x > 0.95 * loudest).unwrap_or(0);
    let mut rig = Rig::new(TWO_WAYS)?;
    rig.to(SECOND + top)?;
    rig.tell("osc1 x filter1")?;
    rig.to(2 * SECOND)?;
    let (step, at) = largest_step(&rig.left[SECOND..]);
    let end = peak(&rig.left[2 * SECOND - 4_800..]);
    report.check(
        "the first cable: pulled out of the first patch it fades like any other",
        expect(
            step <= limit * 1.01 && end < 1e-3 * loudest,
            format!(
                "largest step {step:.4} at frame {at}, allowed {limit:.4}; then a peak of {end:.6}"
            ),
        ),
    );
    Ok(())
}

fn turned_round(report: &mut Report) -> Result<(), String> {
    const ROW: &str = "\
osc1 pitch=200 shape=sine level=0.5
filter1 cutoff=2000 resonance=0.7
filter2 cutoff=2000 resonance=0.7
osc1 > filter1
filter1 > filter2
filter2 > out
";
    let round = ROW
        .replace("filter1 >", "filter3 >")
        .replace("> filter1", "> filter3");
    let round = round
        .replace("filter2 >", "filter1 >")
        .replace("> filter2", "> filter1");
    let round = round
        .replace("filter3 >", "filter2 >")
        .replace("> filter3", "> filter2");
    let mut rig = Rig::new(ROW)?;
    rig.to(SECOND)?;
    for n in 0..100 {
        let next = Patch::from_text(if n % 2 == 0 { &round } else { ROW })?;
        rig.bay.patch = next.in_place_of(&rig.bay.patch);
        // From inside the fade to long after it.
        for _ in 0..1 + n % 20 {
            rig.block(BLOCK)?;
        }
    }
    let moved = rig.left.len();
    rig.to(moved + SECOND)?;
    let mut still = Rig::new(ROW)?;
    still.to(rig.left.len())?;
    let loudest = peak(&still.left);
    let limit = largest_step(&still.left[SECOND..]).0 + loudest * std::f32::consts::PI / 480.0;
    let (step, at) = largest_step(&rig.left[SECOND - 1..]);
    report.check(
        "turned round: two filters change places 100 times without a click",
        expect(
            step <= limit * 1.01 && rig.waited > 0,
            format!(
                "largest step {step:.4} at frame {at}, allowed {limit:.4}; {} turns waited for a fade",
                rig.waited
            ),
        ),
    );
    let tail = moved + SECOND / 2;
    report.check(
        "turned round: and it ends as the patch says",
        check_null(&rig.left[tail..], &still.left[tail..], -100.0),
    );
    Ok(())
}

/// Every knob goes to its other end and back while a sine sounds.
fn knobs(report: &mut Report) -> Result<(), String> {
    const TONE: &str = "\
osc1 pitch=100 shape=sine level=0.4
filter1 cutoff=5000 resonance=0.7
echo1 time=0.1 feedback=0.5 mix=0.5
osc1 > filter1
filter1 > echo1
echo1 > out
";
    let play = |line: &str| -> Result<Rig, String> {
        let mut rig = Rig::new(TONE)?;
        rig.to(SECOND)?;
        if !line.is_empty() {
            rig.tell(line)?;
        }
        rig.to(2 * SECOND)?;
        Ok(rig)
    };
    let still = play("")?;
    let own = largest_step(&still.left[SECOND / 2..]).0;
    for line in [
        "filter1 cutoff=200",
        "filter1 kind=high",
        "osc1 level=0.05",
        "osc1 pan=1",
        "echo1 time=0.3337",
        "echo1 mix=1",
        "echo1 feedback=0.9",
        "out level=0.1",
    ] {
        let turned = play(line)?;
        // Between two samples a knob moves by a 960th of its way, so a step grows only as the whole tone grows.
        let louder = (peak(&turned.left) / peak(&still.left)).max(1.0);
        let step = largest_step(&turned.left[SECOND - 10..]).0;
        report.check(
            format!("knobs: {line} is heard, and makes no click"),
            expect(
                step < 1.2 * own * louder && check_identical(&turned.left, &still.left).is_err(),
                format!("largest step {step:.4}, the tone's own {:.4}", own * louder),
            ),
        );
    }
    Ok(())
}

/// A circle is refused, and the sound does not notice that anybody tried.
fn circle(report: &mut Report) -> Result<(), String> {
    let play = |attempt: bool| -> Result<(Rig, String), String> {
        let mut rig = Rig::new(DEMO)?;
        for line in ["add filter", "echo1 > filter2", "filter2 > out"] {
            rig.tell(line)?;
        }
        rig.to(SECOND)?;
        let words = if attempt {
            rig.tell("filter2 > echo1").err().unwrap_or_default()
        } else {
            String::new()
        };
        rig.to(2 * SECOND)?;
        Ok((rig, words))
    };
    let ((still, _), (tried, words)) = (play(false)?, play(true)?);
    report.check(
        "a circle: refused, with the way round",
        expect(
            words.contains("in a circle: echo1 > filter2 > echo1"),
            words,
        ),
    );
    report.check(
        "a circle: the sound went on, bit for bit",
        check_identical(&tried.left, &still.left),
    );
    Ok(())
}

/// A saved patch is loaded over itself, and over another.
fn loaded(report: &mut Report) -> Result<(), String> {
    let play = |load: bool| -> Result<Rig, String> {
        let mut rig = Rig::new(DEMO)?;
        rig.to(SECOND)?;
        if load {
            let saved = rig.bay.patch.to_text();
            rig.bay.patch = Patch::from_text(&saved)?.in_place_of(&rig.bay.patch);
        }
        rig.to(2 * SECOND)?;
        Ok(rig)
    };
    report.check(
        "a loaded patch: the same patch again changes nothing, not even the echo's tail",
        check_identical(&play(true)?.left, &play(false)?.left),
    );
    // From one patch to another: both know osc1, so its wave goes on.
    let mut rig = Rig::new(DEMO)?;
    rig.to(SECOND)?;
    rig.bay.patch = Patch::from_text(TWO_WAYS)?.in_place_of(&rig.bay.patch);
    rig.to(4 * SECOND)?;
    let mut fresh = Rig::new(TWO_WAYS)?;
    fresh.to(4 * SECOND)?;
    let (went, built) = (&rig.left[3 * SECOND..], &fresh.left[3 * SECOND..]);
    report.check(
        "a loaded patch: another one sounds as loud as when it is the first",
        expect(
            (peak(went) - peak(built)).abs() < 0.01,
            format!("peak {:.3} and {:.3}", peak(went), peak(built)),
        ),
    );
    Ok(())
}

/// All the modules there can be go and come, again and again, faster than they can fade.
fn full_bay(report: &mut Report) -> Result<(), String> {
    let full = |kind: Kind| -> Result<Patch, String> {
        let mut patch = Patch::from_text("osc1 level=0.02\n")?;
        let mut last = patch.find("osc1").map_err(|e| e.to_string())?;
        let first = last;
        for _ in 2..MOST_MODULES {
            let id = patch.add(kind).map_err(|e| e.to_string())?;
            patch.connect(last, id).map_err(|e| e.to_string())?;
            last = id;
        }
        let out = patch.find("out").map_err(|e| e.to_string())?;
        patch.connect(last, out).map_err(|e| e.to_string())?;
        patch.connect(first, out).map_err(|e| e.to_string())?;
        Ok(patch)
    };
    let (filters, echoes) = (full(Kind::Filter)?, full(Kind::Echo)?);
    let mut rig = Rig::new("")?;
    for n in 0..100 {
        let next = if n % 2 == 0 { &echoes } else { &filters };
        rig.bay.patch = next.clone().in_place_of(&rig.bay.patch);
        rig.block(BLOCK)?;
    }
    let (waited, before) = (rig.waited, rig.left.len());
    rig.to(before + SECOND)?;
    report.check(
        "a full bay: when there is no room to fade, a change waits and nothing is lost",
        expect(
            waited > 0 && rig.bay.turn()? && rig.bay.patch.to_text() == filters.to_text(),
            format!("{waited} of 100 changes had to wait, and the last one is what sounds"),
        ),
    );
    let mut fresh = Rig::new(&filters.to_text())?;
    fresh.to(rig.left.len())?;
    let tail = before + SECOND / 2;
    report.check(
        "a full bay: then it sounds like one that was never touched",
        check_null(&rig.left[tail..], &fresh.left[tail..], -80.0),
    );
    Ok(())
}

/// The same audio for any block size.
fn block_sizes(report: &mut Report) -> Result<(), String> {
    let play = |sizes: &[usize]| -> Result<Vec<f32>, String> {
        let mut rig = Rig::new(DEMO)?;
        for size in sizes.iter().cycle() {
            if rig.left.len() >= 2 * SECOND {
                break;
            }
            rig.block(*size)?;
        }
        rig.left.truncate(2 * SECOND);
        Ok(rig.left)
    };
    report.check(
        "block sizes: ragged blocks give the same audio as even ones",
        check_identical(&play(&[1, 7, 255, 256, 31])?, &play(&[256])?),
    );
    Ok(())
}
