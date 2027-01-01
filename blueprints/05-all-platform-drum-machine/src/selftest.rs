//! The self-test: the whole engine, run with no audio device, and proof of what it rendered.
//!
//! Each scenario builds the same engine the live app uses, renders through `aethergate`'s offline renderer, and
//! checks the result three ways:
//!
//! 1. **The hit log.** The audio side logs every hit with the frame it started on. The log must equal a list worked
//!    out here from the pattern and the tempo map alone.
//! 2. **The null test.** A reference is made by the simplest means there is: paste each sound into an empty buffer
//!    at its frame, times its gain. The rendered audio minus the reference must be 90 dB down or more. A hit one
//!    frame out, a wrong gain or a click fails by a wide margin.
//! 3. **The counters.** No stolen voice, no late event, no dropped note, and no allocation while it plays.
//!
//! The rule used for "which frame": inside one stretch of playing that starts at output frame `A` on tick `p`, tick
//! `t` sounds on frame `A + F(t) − F(p)`, where `F` is the tempo map's tick-to-frame function. The bar then repeats
//! every `F(bar)` frames. A tempo change starts a new stretch at its own frame and tick. An edit of the steps does
//! not: it only changes which notes exist from its frame on.

use std::sync::Arc;
use std::time::Instant;

use aethergate::Offline;
use blueprint_testkit::{
    AllocWatch, Outcome, Report, check_ceiling, check_fingerprint, check_identical,
    check_no_clicks, check_noticed, check_null, check_same, check_silent, from_db, peak,
};
use orrery_time::TempoMap;
use procession::Ticks;

use crate::engine::{self, Control, Hit, Settings, Stats};
use crate::kit::{KITS, Kit, PAD_INFO, PADS, SYNTH, Sounds, velocity_gain};
use crate::pattern::{Meter, Pattern, Step};
use crate::shuffle::Shuffle;

/// The sample rate of every scenario.
pub const RATE: u32 = 48_000;
/// The largest block a scenario renders.
const BLOCK: usize = 256;
/// The null test's limit, in dB below the reference.
const NULL_DB: f64 = -90.0;
/// The largest jump the rendered audio may have that the reference does not.
const CLICK: f32 = 1e-4;

/// One scenario: it adds its checks to the report, or says why it could not run at all.
type Scenario = fn(&mut Report) -> Result<(), String>;

/// Run every scenario and return the report. Print it with [`Report::render`]; exit with [`Report::exit_code`].
pub fn run() -> Report {
    let scenarios: [(&str, Scenario); 10] = [
        ("4/4 straight", straight),
        ("sampled kits", sampled_kits),
        ("shuffle while playing", shuffle_while_playing),
        ("block sizes", block_sizes),
        ("3/4 and 6/8 with swing", other_meters),
        ("hi-hat choke", choke),
        ("changes while playing", live_changes),
        ("pads and step light", pads_and_light),
        ("limiter", ceiling),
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

/// The engine with no device, and everything it has rendered so far.
struct Rig {
    renderer: Offline,
    control: Control,
    kit: Kit,
    left: Vec<f32>,
    right: Vec<f32>,
    hits: Vec<Hit>,
    scratch: Vec<f32>,
    turn: usize,
}

impl Rig {
    /// The synthesized kit, which needs no files: its fingerprint depends on arithmetic alone.
    fn new() -> Result<Rig, String> {
        Rig::with([SYNTH; PADS])
    }

    fn with(sounds: Sounds) -> Result<Rig, String> {
        let settings = Settings {
            log_hits: true,
            ..Settings::default()
        };
        let (renderer, mut control) = engine::offline(settings, RATE, BLOCK as u32)?;
        if !control.choose(sounds) {
            return Err(format!("the sounds {sounds:?} were refused"));
        }
        Ok(Rig {
            renderer,
            control,
            kit: Kit::new(RATE)?,
            left: Vec::new(),
            right: Vec::new(),
            hits: Vec::new(),
            scratch: vec![0.0; BLOCK * 2],
            turn: 0,
        })
    }

    /// Frames rendered so far.
    fn frames(&self) -> u64 {
        self.left.len() as u64
    }

    /// Render until `until` frames exist, in blocks whose sizes are taken from `sizes` in turn. The control side is
    /// pumped before every block, as the live app's control thread does between callbacks.
    fn render_to(&mut self, until: u64, sizes: &[usize]) -> Result<(), String> {
        while self.frames() < until {
            let remaining = (until - self.frames()) as usize;
            let size = sizes[self.turn % sizes.len()]
                .clamp(1, BLOCK)
                .min(remaining);
            self.turn += 1;
            self.control.pump()?;
            let block = &mut self.scratch[..size * 2];
            self.renderer.render(block);
            for frame in block.as_chunks::<2>().0 {
                self.left.push(frame[0]);
                self.right.push(frame[1]);
            }
        }
        self.control.take_hits(&mut self.hits);
        Ok(())
    }

    /// Render `frames` more without keeping the audio or reading the log: the loop the allocation count watches.
    fn render_quietly(&mut self, frames: u64) -> Result<(), String> {
        let mut done = 0;
        while done < frames {
            self.control.pump()?;
            self.renderer.render(&mut self.scratch);
            done += BLOCK as u64;
        }
        Ok(())
    }

    fn sorted_hits(&self) -> Vec<Hit> {
        let mut hits = self.hits.clone();
        hits.sort();
        hits
    }
}

/// One stretch of playing in which the tempo does not change.
struct Stretch<'a> {
    pattern: &'a Pattern,
    map: &'a TempoMap,
    sounds: Sounds,
    /// The output frame the stretch starts on, and the tick that sounds there.
    start: (u64, Ticks),
    /// Only hits from this frame up to (not including) the second one are listed.
    window: (u64, u64),
}

/// The hits of a stretch, by the rule in this module's documentation.
fn expected(stretch: &Stretch<'_>) -> Vec<Hit> {
    let bar = stretch.pattern.meter.bar_ticks();
    let hits = stretch.pattern.hits();
    let (mut pass_frame, mut pass_tick) = stretch.start;
    let mut out = Vec::new();
    loop {
        let base = stretch.map.frame_at(pass_tick);
        for hit in hits.iter().filter(|h| h.tick >= pass_tick) {
            let frame = pass_frame + (stretch.map.frame_at(hit.tick) - base);
            if frame >= stretch.window.0 && frame < stretch.window.1 {
                out.push(Hit {
                    frame,
                    pad: hit.pad as u8,
                    sound: stretch.sounds[hit.pad],
                    velocity: hit.velocity,
                });
            }
        }
        let next = pass_frame + (stretch.map.frame_at(bar) - base);
        if next >= stretch.window.1 {
            break;
        }
        (pass_frame, pass_tick) = (next, 0);
    }
    out.sort();
    out
}

/// The reference: each sound pasted at its frame, times its gain. Nothing else.
fn paste(kit: &Kit, hits: &[Hit], frames: usize) -> Vec<f32> {
    let mut out = vec![0.0f32; frames];
    for hit in hits {
        let gain = velocity_gain(hit.velocity);
        let sound = kit.samples(usize::from(hit.pad), hit.sound);
        for (o, s) in out.iter_mut().skip(hit.frame as usize).zip(sound) {
            *o += s * gain;
        }
    }
    out
}

/// The pasted reference has no fade in it, so it is only right for hits that never choke one another: two hits of
/// one choke group must not overlap.
fn check_no_choke(kit: &Kit, hits: &[Hit]) -> Outcome {
    let mut last: Option<&Hit> = None;
    for hit in hits {
        if PAD_INFO[usize::from(hit.pad)].choke.is_none() {
            continue;
        }
        if let Some(before) = last {
            let ends =
                before.frame + kit.samples(usize::from(before.pad), before.sound).len() as u64;
            if hit.frame < ends {
                return Err(format!(
                    "the hi-hat at frame {} starts before the one at frame {} has ended (frame {ends})",
                    hit.frame, before.frame
                ));
            }
        }
        last = Some(hit);
    }
    Ok("no two hi-hat hits overlap, so the pasted reference is exact".into())
}

fn check_clean(stats: &Stats) -> Outcome {
    let counts = [
        ("stolen voices", stats.steals),
        ("refused hits", stats.refused),
        ("late events", stats.late_events),
        ("late changes", stats.late_changes),
        ("dropped note starts", stats.overflowed),
        ("blocks with a full queue", stats.waits),
        ("hits missing from the log", stats.log_dropped),
    ];
    let bad: Vec<String> = counts
        .iter()
        .filter(|(_, n)| *n > 0)
        .map(|(what, n)| format!("{n} {what}"))
        .collect();
    if bad.is_empty() {
        Ok("nothing stolen, refused, late or dropped".into())
    } else {
        Err(bad.join(", "))
    }
}

fn check_limiter_idle(stats: &Stats) -> Outcome {
    if stats.reduction_db == 0.0 {
        Ok("the limiter never acted, so the mix went out unchanged".into())
    } else {
        Err(format!(
            "the limiter turned the mix down by {:.2} dB; this scenario needs it idle",
            stats.reduction_db
        ))
    }
}

/// The checks every exact scenario shares: the log, the reference's validity, the null test, clicks, the two
/// channels, and the counters.
fn prove(report: &mut Report, name: &str, rig: &Rig, expected_hits: &[Hit]) {
    let reference = paste(&rig.kit, expected_hits, rig.left.len());
    let stats = rig.control.stats();
    report.check(
        format!("{name}: every hit on its exact frame"),
        check_same("hits", &rig.sorted_hits(), expected_hits),
    );
    report.check(
        format!("{name}: the reference is valid"),
        check_no_choke(&rig.kit, expected_hits),
    );
    report.check(format!("{name}: limiter idle"), check_limiter_idle(&stats));
    report.check(
        format!("{name}: null test"),
        check_null(&rig.left, &reference, NULL_DB),
    );
    report.check(
        format!("{name}: no clicks"),
        check_no_clicks(&rig.left, &reference, CLICK),
    );
    report.check(
        format!("{name}: left and right are the same"),
        check_identical(&rig.left, &rig.right),
    );
    report.check(format!("{name}: counters"), check_clean(&stats));
}

/// Apply a pattern, press play, and render `bars` bars and a little more. Returns the rig and the frame the first
/// bar starts on.
fn play(pattern: &Pattern, bars: u64, sizes: &[usize]) -> Result<(Rig, u64), String> {
    play_with([SYNTH; PADS], pattern, bars, sizes)
}

fn play_with(
    sounds: Sounds,
    pattern: &Pattern,
    bars: u64,
    sizes: &[usize],
) -> Result<(Rig, u64), String> {
    let mut rig = Rig::with(sounds)?;
    rig.control.apply(pattern)?;
    let origin = rig.control.play()?.effective;
    let bar = rig.control.map().frame_at(pattern.meter.bar_ticks());
    rig.render_to(origin + bars * bar + u64::from(RATE) / 10, sizes)?;
    Ok((rig, origin))
}

fn whole(pattern: &Pattern, rig: &Rig, origin: u64) -> Vec<Hit> {
    expected(&Stretch {
        pattern,
        map: rig.control.map(),
        sounds: *rig.control.sounds(),
        start: (origin, 0),
        window: (0, rig.frames()),
    })
}

/// Four bars of the demo beat at 120 beats per minute.
fn straight(report: &mut Report) -> Result<(), String> {
    let name = "4/4 straight";
    let pattern = Pattern::demo();
    let clock = Instant::now();
    let (rig, origin) = play(&pattern, 4, &[BLOCK])?;
    let took = clock.elapsed().as_secs_f64();
    let hits = whole(&pattern, &rig, origin);

    report.check(
        format!("{name}: silent until the bar starts"),
        check_silent(&rig.left, 0..origin as usize),
    );
    // Worked out without the tempo map: at 120 beats per minute a sixteenth note is 6 000 frames at 48 kHz, and the
    // demo's kick is on steps 1, 5, 11 and 13.
    let by_hand = [origin, origin + 24_000, origin + 60_000, origin + 72_000];
    let kicks: Vec<u64> = rig
        .sorted_hits()
        .iter()
        .filter(|h| h.pad == 0 && h.frame < origin + 96_000)
        .map(|h| h.frame)
        .collect();
    report.check(
        format!("{name}: the first bar's kicks, worked out by hand"),
        check_same("kicks", &kicks, &by_hand),
    );
    prove(report, name, &rig, &hits);
    // The deliberate break: the same null test, with one hit pasted one frame late.
    let mut late = hits.clone();
    let middle = late.len() / 2;
    late[middle].frame += 1;
    let broken = paste(&rig.kit, &late, rig.left.len());
    report.check(
        format!("{name}: one hit a single frame late is noticed"),
        check_noticed(check_null(&rig.left, &broken, NULL_DB)),
    );

    let seconds = rig.frames() as f64 / f64::from(RATE);
    report.note(
        format!("{name}: speed"),
        format!(
            "{seconds:.1} s of audio built and rendered in {:.1} ms ({:.0} times real time, in this build)",
            took * 1000.0,
            seconds / took.max(1e-9)
        ),
    );
    prove_fingerprint(report, name, &rig);
    Ok(())
}

/// The first bars of each kit as every platform renders them: the synth, then the kits made of samples.
const FINGERPRINTS: [(&str, u64); 4] = [
    ("4/4 straight", 0xaf8f_2daf_325b_861f),
    ("4/4 straight, acoustic kit", 0xa9ed_2f45_0c75_c379),
    ("4/4 straight, electronic kit", 0xb372_f1dc_8942_f0ac),
    ("4/4 straight, trap kit", 0x7024_5335_67ce_93a7),
];

fn prove_fingerprint(report: &mut Report, name: &str, rig: &Rig) {
    let expected = FINGERPRINTS.iter().find(|(n, _)| *n == name);
    report.check(
        format!("{name}: fingerprint"),
        match expected {
            Some((_, expected)) => check_fingerprint(&rig.left, *expected),
            None => Err("none is written down".into()),
        },
    );
}

/// The same four bars with each of the kits made of samples.
fn sampled_kits(report: &mut Report) -> Result<(), String> {
    for (kit, sounds) in KITS.iter().filter(|(_, s)| s[0] != SYNTH) {
        let name = format!("4/4 straight, {kit} kit");
        let pattern = Pattern::demo();
        let (rig, origin) = play_with(*sounds, &pattern, 4, &[BLOCK])?;
        prove(report, &name, &rig, &whole(&pattern, &rig, origin));
        prove_fingerprint(report, &name, &rig);
    }
    Ok(())
}

/// Two hundred presses of Shuffle, one every 40 ms or so, while a busy pattern plays. A hit has the sound that was on
/// when its block was rendered, and keeps it to its end however many presses follow.
fn shuffle_while_playing(report: &mut Report) -> Result<(), String> {
    let name = "shuffle while playing";
    let pattern = Pattern::empty()
        .with_tempo(133_700)
        .with_row("kick", "X..x....x..x....")
        .with_row("snare", "....X..x....X...")
        .with_row("hat", "x.x...x...x.x...")
        .with_row("rim", ".x.......x....x.")
        .with_row("lotom", ".....x...x......")
        .with_row("hitom", "..........x....x");
    let mut shuffle = Shuffle::new(KITS[0].1, 1);
    let mut rig = Rig::with(shuffle.sounds())?;
    rig.control.apply(&pattern)?;
    let origin = rig.control.play()?.effective;

    // The sounds that are on, and the frame from which on.
    let mut chosen = vec![(0, shuffle.sounds())];
    for press in 0..200usize {
        rig.render_to(
            rig.frames() + 1_700 + 100 * (press as u64 % 7),
            &[BLOCK, 64],
        )?;
        // Every tenth press is "shuffle all".
        let sounds = match press % 10 {
            9 => shuffle.all(),
            _ => shuffle.pad(press % PADS),
        };
        if !rig.control.choose(sounds) {
            return Err(format!("press {press} was refused"));
        }
        chosen.push((rig.frames(), sounds));
    }
    rig.render_to(rig.frames() + u64::from(RATE), &[BLOCK])?;

    let mut hits = whole(&pattern, &rig, origin);
    for hit in &mut hits {
        let on = chosen.iter().rev().find(|(from, _)| *from <= hit.frame);
        hit.sound = on.map_or(0, |(_, sounds)| sounds[usize::from(hit.pad)]);
    }
    let mut heard: Vec<(u8, u8)> = hits.iter().map(|h| (h.pad, h.sound)).collect();
    heard.sort_unstable();
    heard.dedup();
    let rings_on = |h: &&Hit| {
        let end = h.frame + rig.kit.samples(usize::from(h.pad), h.sound).len() as u64;
        let changed = |(from, sounds): &(u64, Sounds)| {
            (h.frame + 1..end).contains(from) && sounds[usize::from(h.pad)] != h.sound
        };
        chosen.iter().any(changed)
    };
    let ringing = hits.iter().filter(rings_on).count();
    report.check(
        format!("{name}: the scenario changes sounds that are heard and that ring"),
        if heard.len() >= 40 && ringing >= 20 {
            Ok(format!(
                "{} hits with {} different sounds; {ringing} were still ringing when their pad was changed",
                hits.len(),
                heard.len()
            ))
        } else {
            Err(format!("{} sounds, {ringing} ringing", heard.len()))
        },
    );
    prove(report, name, &rig, &hits);
    Ok(())
}

/// The same four bars rendered in blocks of 64, of 256 and of ragged sizes must be the same audio and the same log.
fn block_sizes(report: &mut Report) -> Result<(), String> {
    let name = "block sizes";
    let pattern = Pattern::demo();
    let (even, _) = play(&pattern, 4, &[BLOCK])?;
    for (label, sizes) in [
        ("64", &[64usize][..]),
        ("ragged", &[1, 7, 64, 255, 256, 3, 129, 31][..]),
    ] {
        let (other, _) = play(&pattern, 4, sizes)?;
        report.check(
            format!("{name}: blocks of {label} give the same audio as blocks of 256"),
            check_identical(&other.left, &even.left),
        );
        report.check(
            format!("{name}: blocks of {label} give the same hits"),
            check_same("hits", &other.sorted_hits(), &even.sorted_hits()),
        );
    }
    Ok(())
}

/// Four bars of 3/4 and of 6/8 at 133.7 beats per minute with 62 % swing: nothing lands on a round number. The two bars are
/// equally long, so each has a drum that sounds only on its beats.
fn other_meters(report: &mut Report) -> Result<(), String> {
    meter_with_swing(report, Meter::ThreeFour, "X...x...x...", 3)?;
    meter_with_swing(report, Meter::SixEight, "X.....x.....", 2)
}

fn meter_with_swing(
    report: &mut Report,
    meter: Meter,
    beats: &str,
    count: usize,
) -> Result<(), String> {
    let name = &format!("{meter} with swing");
    let pattern = Pattern::empty()
        .with_meter(meter)
        .with_tempo(133_700)
        .with_swing(62)
        .with_row("kick", beats)
        .with_row("snare", "...X....X..x")
        .with_row("hat", "x.xxx.x.x.xx")
        .with_row("rim", ".......x....")
        .with_row("clap", "..........x.");
    let (rig, origin) = play(&pattern, 4, &[BLOCK])?;
    let hits = whole(&pattern, &rig, origin);
    let map = Arc::clone(rig.control.map());

    // Three checks that do not use the pattern's own step arithmetic. A bar is three quarter notes in both.
    let bar = map.frame_at(meter.bar_ticks());
    let quarter = 60.0 / 133.7 * f64::from(RATE);
    report.check(
        format!("{name}: a bar is three quarter notes"),
        within("the bar", bar, 3.0 * quarter, 1.0),
    );
    let of = |pad: u8| rig.sorted_hits().into_iter().filter(move |h| h.pad == pad);
    let far = of(0).enumerate().map(|(n, hit)| {
        let into_the_bar = (n % count) as f64 * 3.0 * quarter / count as f64;
        let by_hand = (n / count) as f64 * bar as f64 + into_the_bar;
        ((hit.frame - origin) as f64 - by_hand).abs()
    });
    let (kicks, far) = far.fold((0, 0.0f64), |(n, most), x| (n + 1, most.max(x)));
    let text = format!("{kicks} kicks, at most {far:.2} frames from where they are by hand");
    report.check(
        format!("{name}: four bars of {count} beats"),
        // And the first beat of the bar after them.
        if kicks == 4 * count + 1 && far <= 1.0 {
            Ok(text)
        } else {
            Err(text)
        },
    );
    // The hi-hat row is "x.xxx...": its second hit is on an eighth note and its third is the swung step after it.
    let hats: Vec<u64> = of(2).map(|h| h.frame).collect();
    let eighth = quarter / 2.0;
    let swung = match hats.as_slice() {
        [_, on, off, ..] if off > on => {
            within("the swung hi-hat's delay", off - on, 0.62 * eighth, 2.0)
        }
        _ => Err(format!("the hi-hats were not found: {hats:?}")),
    };
    report.check(
        format!("{name}: the off-beat hi-hat is 62 % of an eighth late"),
        swung,
    );
    let kicks: Vec<u64> = rig
        .sorted_hits()
        .iter()
        .filter(|h| h.pad == 0 && h.velocity == Step::Accent.velocity())
        .map(|h| h.frame)
        .collect();
    let apart: Vec<u64> = kicks.windows(2).map(|w| w[1] - w[0]).collect();
    report.check(
        format!("{name}: every bar is the same length to the frame"),
        check_same(
            "bar lengths",
            &apart,
            &vec![bar; kicks.len().saturating_sub(1)],
        ),
    );
    prove(report, name, &rig, &hits);
    Ok(())
}

/// A frame count against a figure worked out by hand, which is not rounded the way the tempo map rounds.
fn within(what: &str, frames: u64, by_hand: f64, tolerance: f64) -> Outcome {
    if (frames as f64 - by_hand).abs() <= tolerance {
        Ok(format!("{what} is {frames} frames; by hand {by_hand:.2}"))
    } else {
        Err(format!("{what} is {frames} frames; by hand {by_hand:.2}"))
    }
}

/// An open hi-hat, then a closed one while it rings. The closed one must fade the open one out: not cut it, and
/// not leave it ringing.
fn choke(report: &mut Report) -> Result<(), String> {
    let name = "hi-hat choke";
    let pattern = Pattern::empty()
        .with_row("open", "X...............")
        .with_row("hat", ".X..............");
    let mut rig = Rig::new()?;
    rig.control.apply(&pattern)?;
    let origin = rig.control.play()?.effective;
    // Less than a bar, so each pad sounds once.
    rig.render_to(origin + 60_000, &[BLOCK])?;

    let open = Hit {
        frame: origin,
        pad: 3,
        sound: SYNTH,
        velocity: Step::Accent.velocity(),
    };
    let closed = Hit {
        frame: origin + 6_000,
        pad: 2,
        sound: SYNTH,
        velocity: Step::Accent.velocity(),
    };
    let frames = rig.left.len();
    let cut = closed.frame as usize;
    report.check(
        format!("{name}: both hits on their frames"),
        check_same("hits", &rig.sorted_hits(), &[open, closed]),
    );
    let both = paste(&rig.kit, &[open, closed], frames);
    let open_alone = paste(&rig.kit, &[open], frames);
    let closed_alone = paste(&rig.kit, &[closed], frames);
    report.check(
        format!("{name}: untouched before the closed hat"),
        check_null(&rig.left[..cut], &both[..cut], NULL_DB),
    );

    // From the closed hat on, what is left of the open hat is `rendered − closed hat`. Divided by the open hat as
    // it would have rung, that is the gain the sampler faded it with.
    let gains: Vec<(usize, f64)> = (cut..frames)
        .filter(|i| open_alone[*i].abs() >= 0.004)
        .map(|i| {
            let left_over = f64::from(rig.left[i]) - f64::from(closed_alone[i]);
            (i - cut, left_over / f64::from(open_alone[i]))
        })
        .collect();
    report.check(format!("{name}: a fade, not a cut"), check_fade(&gains));

    // 10 ms after the closed hat (twice the sampler's 5 ms fade) only the closed hat is left.
    let after = cut + (RATE as usize) / 100;
    report.check(
        format!("{name}: the open hat is gone after the fade"),
        check_null(&rig.left[after..], &closed_alone[after..], NULL_DB),
    );
    report.check(
        format!("{name}: counters"),
        check_clean(&rig.control.stats()),
    );
    Ok(())
}

/// Pads struck by hand, stopped and playing, and the step a front end lights for a frame.
fn pads_and_light(report: &mut Report) -> Result<(), String> {
    let name = "pads and step light";
    let mut rig = Rig::new()?;
    // Stopped: a tap sounds on the first frame of the next block.
    rig.render_to(1_000, &[BLOCK])?;
    let accepted = rig.control.tap(4, Step::Accent)
        && !rig.control.tap(PAD_INFO.len(), Step::On)
        && !rig.control.tap(0, Step::Off);
    rig.render_to(1_000 + 48_000, &[BLOCK])?;
    let tap = Hit {
        frame: 1_000,
        pad: 4,
        sound: SYNTH,
        velocity: Step::Accent.velocity(),
    };
    report.check(
        format!("{name}: a tap sounds on the next block's first frame"),
        if accepted {
            check_same("hits", &rig.sorted_hits(), &[tap])
        } else {
            Err("a tap was wrongly taken or refused".into())
        },
    );
    report.check(
        format!("{name}: the tap's audio equals the reference"),
        check_null(&rig.left, &paste(&rig.kit, &[tap], rig.left.len()), NULL_DB),
    );

    // Playing, a hit on every step: the light must move on exactly the frames the hits are logged on. At the first
    // tempo several ticks can share a frame. At the second there are frames with no tick.
    for (meter, tempo, swing) in [
        (Meter::ThreeFour, 133_700, 62),
        (Meter::SixEight, 97_000, 71),
    ] {
        let mut rig = Rig::new()?;
        let pattern = Pattern::empty()
            .with_row("kick", "xxxxxxxxxxxxxxxx")
            .with_meter(meter)
            .with_tempo(tempo)
            .with_swing(swing);
        rig.control.apply(&pattern)?;
        let origin = rig.control.play()?.effective;
        let bars = 2 * rig.control.map().frame_at(meter.bar_ticks());
        let mut lit = Vec::new();
        let mut last = None;
        while rig.frames() < origin + bars {
            let from = rig.frames();
            rig.render_to(from + 128, &[128])?;
            for frame in from..from + 128 {
                let step = rig.control.step_at(frame);
                if step != last {
                    lit.push((frame, step));
                    last = step;
                }
            }
        }
        let heard: Vec<_> = rig
            .sorted_hits()
            .iter()
            .enumerate()
            .map(|(n, hit)| (hit.frame, Some(n % 12)))
            .collect();
        report.check(
            format!(
                "{name}: the light moves on the frame each step sounds, {meter}, tempo {tempo}"
            ),
            check_same("steps", &lit, &heard),
        );
    }
    report.check(
        format!("{name}: counters"),
        check_clean(&rig.control.stats()),
    );
    Ok(())
}

/// `gains` are (frames after the choke, gain of the choked sound). A fade starts near 1, only goes down, passes
/// through the middle and reaches 0 within 10 ms but not within the first millisecond.
fn check_fade(gains: &[(usize, f64)]) -> Outcome {
    let slack = 1e-3;
    let ms = RATE as usize / 1000;
    let Some(&(first_at, first)) = gains.first() else {
        return Err("the open hat was too quiet to measure".into());
    };
    if first_at > 8 || first < 0.9 {
        return Err(format!(
            "{first_at} frames after the closed hat the open hat is at gain {first:.3}: it was cut, not faded"
        ));
    }
    if let Some(pair) = gains.windows(2).find(|w| w[1].1 > w[0].1 + slack) {
        return Err(format!(
            "the gain goes up from {:.4} to {:.4} at frame {}",
            pair[0].1, pair[1].1, pair[1].0
        ));
    }
    if let Some((at, gain)) = gains
        .iter()
        .find(|(_, g)| !(-slack..=1.0 + slack).contains(g))
    {
        return Err(format!("gain {gain:.4} at frame {at} is outside 0 to 1"));
    }
    let Some(&(gone_at, _)) = gains.iter().find(|(_, g)| *g <= slack) else {
        return Err("the open hat never reaches silence".into());
    };
    if gone_at < ms {
        return Err(format!("silent after {gone_at} frames: that is a cut"));
    }
    if gone_at > 10 * ms {
        return Err(format!(
            "still sounding {gone_at} frames after the closed hat"
        ));
    }
    if !gains.iter().any(|(_, g)| *g > 0.05 && *g < 0.95) {
        return Err("no gain between 0.05 and 0.95 was seen: that is a cut".into());
    }
    Ok(format!(
        "gain falls from {first:.3} to 0 over {gone_at} frames ({:.1} ms), never rising",
        gone_at as f64 * 1000.0 / f64::from(RATE)
    ))
}

/// A tempo change and then an edit of the steps, both while playing. Everything before each change must play as
/// if it had never been asked for, and everything after it must be exact too.
fn live_changes(report: &mut Report) -> Result<(), String> {
    let name = "changes while playing";
    let first = Pattern::demo();
    let mut rig = Rig::new()?;
    rig.control.apply(&first)?;
    let origin = rig.control.play()?.effective;
    let fast = Arc::clone(rig.control.map());
    let fast_bar = fast.frame_at(first.meter.bar_ticks());
    rig.render_to(origin + fast_bar + fast_bar / 2, &[BLOCK])?;

    // 120 to 90 beats per minute, a bar and a half in.
    let slower = first.with_tempo(90_000);
    let asked = rig.frames();
    let change = rig
        .control
        .apply(&slower)?
        .tempo
        .ok_or("the tempo change was not reported")?
        .effective;
    let tick = rig
        .control
        .playhead_at(change)
        .ok_or("no playhead at the tempo change")?;
    let slow = Arc::clone(rig.control.map());
    let slow_bar = slow.frame_at(first.meter.bar_ticks());
    rig.render_to(change + 2 * slow_bar + 1_000, &[BLOCK])?;

    // Add a clap on step 7 and take away the second snare.
    let edited = slower.with_step(4, 6, Step::On).with_step(1, 12, Step::Off);
    let edit = rig
        .control
        .apply(&edited)?
        .steps
        .ok_or("the edit was not reported")?
        .effective;
    rig.render_to(edit + 2 * slow_bar, &[BLOCK])?;
    let end = rig.frames();

    report.check(
        format!("{name}: the tempo change is heard soon, and not in the past"),
        if change > asked && change - asked <= u64::from(RATE) / 20 {
            Ok(format!(
                "asked at frame {asked}, heard from frame {change} ({:.1} ms later), at tick {tick} of the bar",
                (change - asked) as f64 * 1000.0 / f64::from(RATE)
            ))
        } else {
            Err(format!("asked at frame {asked}, effective at frame {change}"))
        },
    );
    report.check(
        format!("{name}: 90 beats per minute is 128 000 frames a bar"),
        check_same("bar lengths", &[fast_bar, slow_bar], &[96_000, 128_000]),
    );

    let mut hits = expected(&Stretch {
        pattern: &first,
        map: &fast,
        sounds: [SYNTH; PADS],
        start: (origin, 0),
        window: (0, change),
    });
    hits.extend(expected(&Stretch {
        pattern: &slower,
        map: &slow,
        sounds: [SYNTH; PADS],
        start: (change, tick),
        window: (change, edit),
    }));
    hits.extend(expected(&Stretch {
        pattern: &edited,
        map: &slow,
        sounds: [SYNTH; PADS],
        start: (change, tick),
        window: (edit, end),
    }));
    hits.sort();

    let claps = hits.iter().filter(|h| h.pad == 4).count();
    let early_claps = hits.iter().filter(|h| h.pad == 4 && h.frame < edit).count();
    report.check(
        format!("{name}: the scenario has an edit to hear"),
        if claps > 0 && early_claps == 0 {
            Ok(format!("{claps} claps, all from frame {edit} on"))
        } else {
            Err(format!(
                "{claps} claps, {early_claps} of them before the edit"
            ))
        },
    );
    prove(report, name, &rig, &hits);
    Ok(())
}

/// Every pad at full level on one step is far above the ceiling. The output must stay under it.
fn ceiling(report: &mut Report) -> Result<(), String> {
    let name = "limiter";
    let mut pattern = Pattern::empty();
    for pad in 0..PAD_INFO.len() {
        pattern = pattern
            .with_step(pad, 0, Step::Accent)
            .with_step(pad, 8, Step::Accent);
    }
    let (rig, origin) = play(&pattern, 1, &[BLOCK])?;
    let limit = from_db(f64::from(Settings::default().ceiling_db)) as f32;
    let unlimited = peak(&paste(
        &rig.kit,
        &whole(&pattern, &rig, origin),
        rig.left.len(),
    ));
    let stats = rig.control.stats();

    report.check(
        format!("{name}: the scenario is loud enough to need it"),
        if unlimited > limit * 1.2 {
            Ok(format!(
                "the mix would peak at {unlimited:.2}; the ceiling is {limit:.3}"
            ))
        } else {
            Err(format!(
                "the mix only peaks at {unlimited:.2}; the ceiling is {limit:.3}"
            ))
        },
    );
    report.check(
        format!("{name}: the output stays under the ceiling"),
        check_ceiling(&rig.left, limit),
    );
    report.check(
        format!("{name}: it did turn the mix down, and not to nothing"),
        if stats.reduction_db > 1.0 && peak(&rig.left) > limit * 0.5 {
            Ok(format!(
                "up to {:.1} dB of reduction; the output peaks at {:.3}",
                stats.reduction_db,
                peak(&rig.left)
            ))
        } else {
            Err(format!(
                "{:.2} dB of reduction; the output peaks at {:.3}",
                stats.reduction_db,
                peak(&rig.left)
            ))
        },
    );
    Ok(())
}

/// Once it is playing, four bars must not allocate at all: not in the callback, and not on the control side
/// either (compiling events, feeding the ring, choosing sounds).
fn allocations(report: &mut Report) -> Result<(), String> {
    let name = "allocations";
    let pattern = Pattern::demo().with_tempo(174_000).with_swing(58);
    let mut rig = Rig::new()?;
    rig.control.apply(&pattern)?;
    rig.control.play()?;
    let bar = rig.control.map().frame_at(pattern.meter.bar_ticks());
    // A bar to warm up: every voice, queue and table has been used once.
    rig.render_quietly(bar)?;
    let before = rig.control.stats();
    let kits: Vec<Sounds> = KITS.iter().map(|(_, sounds)| *sounds).collect();
    let watch = AllocWatch::start();
    // Another kit every sixteenth note or so.
    for turn in 0..64 {
        rig.control.choose(kits[turn % kits.len()]);
        rig.render_quietly(bar / 16)?;
    }
    let outcome = watch.check_none();
    let after = rig.control.stats();
    report.check(
        format!("{name}: none in four bars of playing with 64 changes of the kit"),
        outcome,
    );
    report.check(
        format!("{name}: and it was playing"),
        if after.hits > before.hits + 40 {
            Ok(format!("{} hits in the window", after.hits - before.hits))
        } else {
            Err(format!(
                "only {} hits in the window",
                after.hits - before.hits
            ))
        },
    );
    report.check(format!("{name}: counters"), check_clean(&after));
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::pattern::STEP_TICKS;

    #[test]
    fn the_expected_list_follows_the_rule_by_hand() {
        // 120 beats per minute at 48 kHz: a sixteenth is 6 000 frames, a bar 96 000.
        let pattern = Pattern::empty().with_row("kick", "X...x...........");
        let map = pattern.tempo_map(RATE).unwrap();
        let hits = expected(&Stretch {
            pattern: &pattern,
            map: &map,
            sounds: [SYNTH; PADS],
            start: (1_000, 0),
            window: (0, 200_000),
        });
        let frames: Vec<u64> = hits.iter().map(|h| h.frame).collect();
        assert_eq!(frames, [1_000, 25_000, 97_000, 121_000, 193_000]);
        // A stretch that starts in the middle of the bar skips what is behind it.
        let late = expected(&Stretch {
            pattern: &pattern,
            map: &map,
            sounds: [SYNTH; PADS],
            start: (500, 2 * STEP_TICKS),
            window: (0, 100_000),
        });
        let frames: Vec<u64> = late.iter().map(|h| h.frame).collect();
        assert_eq!(frames, [500 + 12_000, 500 + 84_000]);
    }

    #[test]
    fn the_reference_is_the_sound_at_its_frame_times_its_gain() {
        let kit = Kit::new(RATE).unwrap();
        let hit = Hit {
            frame: 10,
            pad: 0,
            sound: SYNTH,
            velocity: Step::On.velocity(),
        };
        let out = paste(&kit, &[hit], 100);
        assert!(out[..10].iter().all(|s| *s == 0.0));
        let gain = velocity_gain(hit.velocity);
        assert_eq!(
            out[10..100],
            kit.samples(0, SYNTH)[..90]
                .iter()
                .map(|s| s * gain)
                .collect::<Vec<_>>()[..]
        );
    }

    #[test]
    fn overlapping_hats_make_the_reference_invalid() {
        let kit = Kit::new(RATE).unwrap();
        let hat = |frame| Hit {
            frame,
            pad: 2,
            sound: SYNTH,
            velocity: u16::MAX,
        };
        assert!(check_no_choke(&kit, &[hat(0), hat(1_920)]).is_ok());
        assert!(check_no_choke(&kit, &[hat(0), hat(1_919)]).is_err());
    }

    #[test]
    fn a_fade_passes_and_a_cut_or_a_ring_fails() {
        let fade: Vec<(usize, f64)> = (0..600)
            .map(|i| (i, (1.0 - i as f64 / 240.0).max(0.0)))
            .collect();
        assert!(check_fade(&fade).is_ok(), "{:?}", check_fade(&fade));
        let cut: Vec<(usize, f64)> = (0..600).map(|i| (i, 0.0)).collect();
        assert!(check_fade(&cut).is_err());
        let ring: Vec<(usize, f64)> = (0..600).map(|i| (i, 1.0)).collect();
        assert!(check_fade(&ring).is_err());
        let sudden: Vec<(usize, f64)> = (0..600)
            .map(|i| (i, if i < 20 { 1.0 } else { 0.0 }))
            .collect();
        assert!(check_fade(&sudden).is_err());
    }
}
