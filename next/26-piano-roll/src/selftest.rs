//! The self-test: the whole engine, run with no audio device, and proof of what it rendered.
//!
//! 1. **The log.** The audio side writes down the frame of every note's start and end. It must equal a list worked out
//!    here from the notes and the tempo with whole numbers alone.
//! 2. **The null test.** That list goes to a second sampler which knows nothing of sequencers. The engine's output minus
//!    that sampler's must be 90 dB down or more.
//! 3. **Changing notes while they sound**, which is what this blueprint proves and no other does: the note that was
//!    changed ends where it should, every other one sounds on, and no key hangs.

use std::collections::BTreeMap;
use std::sync::Arc;

use aethergate::Offline;
use blueprint_testkit::{
    AllocWatch, Outcome, Report, check_fingerprint, check_identical, check_no_clicks,
    check_noticed, check_null, check_same, check_silent, peak,
};
use cantrips::sampler::{NoteId, Pool, SamplerConfig};
use procession::{PPQ, Ticks};

use crate::clip::{self, Clip, MOST_NOTES, Note, TEMPOS};
use crate::document::Document;
use crate::engine::{self, Control, Heard, STOPPED};
use crate::sound::Sounds;

const RATE: u32 = 48_000;
const BLOCK: usize = 256;
const NULL_DB: f64 = -90.0;
/// The largest jump the rendered audio may have that the reference does not.
const JUMP: f32 = 1e-4;

type Scenario = fn(&mut Report) -> Result<(), String>;

/// Run every scenario and return the report.
pub fn run() -> Report {
    let scenarios: [(&str, Scenario); 8] = [
        ("two bars", two_bars),
        ("changed while it sounds", while_it_sounds),
        ("a storm of changes", storm),
        ("tempo and length", tempo_and_length),
        ("without a loop", without_a_loop),
        ("keys by hand", by_hand),
        ("block sizes", block_sizes),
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
    left: Vec<f32>,
    right: Vec<f32>,
    log: Vec<Heard>,
    scratch: Vec<f32>,
}

impl Rig {
    fn new(clip: &Clip) -> Result<Rig, String> {
        let (renderer, mut control) = engine::offline(true, RATE, BLOCK as u32)?;
        control.apply(clip)?;
        Ok(Rig {
            renderer,
            control,
            left: Vec::new(),
            right: Vec::new(),
            log: Vec::new(),
            scratch: vec![0.0; 2 * BLOCK],
        })
    }

    fn frames(&self) -> u64 {
        self.left.len() as u64
    }

    fn render_to(&mut self, until: u64, sizes: &[usize]) -> Result<(), String> {
        for size in sizes.iter().cycle() {
            let left = until.saturating_sub(self.frames()) as usize;
            if left == 0 {
                break;
            }
            self.control.pump()?;
            let block = &mut self.scratch[..2 * left.min(*size)];
            self.renderer.render(block);
            for frame in block.as_chunks::<2>().0 {
                self.left.push(frame[0]);
                self.right.push(frame[1]);
            }
        }
        self.control.take_log(&mut self.log);
        Ok(())
    }

    /// The log in order of time.
    fn log(&self) -> Vec<Heard> {
        let mut log = self.log.clone();
        log.sort_unstable();
        log
    }

    fn counters(&self) -> Outcome {
        let stats = self.control.stats();
        match stats.trouble {
            0 => Ok(format!(
                "{} notes; nothing stolen, late or dropped",
                stats.notes
            )),
            n => Err(format!("{n} notes stolen, late or dropped")),
        }
    }
}

/// A note as this test works it out: its frames, its key and how hard.
#[derive(Clone, Copy)]
struct Expected {
    from: u64,
    to: u64,
    key: u8,
    velocity: u8,
    note: u32,
}

/// The first frame at or after a tick. A quarter note has `PPQ` ticks.
fn frame_of(tick: Ticks, tempo: u32) -> u64 {
    let numerator = tick as u128 * 60 * u128::from(RATE);
    numerator.div_ceil(PPQ as u128 * u128::from(tempo)) as u64
}

/// Every note of a clip that begins before frame `end`, if its first bar begins on frame `origin` and it goes round.
fn expected(clip: &Clip, origin: u64, end: u64) -> Vec<Expected> {
    let mut out = Vec::new();
    let mut origin = origin;
    while origin < end {
        let at = |tick| origin + frame_of(tick, clip.tempo);
        out.extend(clip.notes.iter().map(|n| Expected {
            from: at(n.start),
            to: at(n.start + n.length),
            key: n.key,
            velocity: n.velocity,
            note: n.id,
        }));
        origin = at(clip.length());
    }
    out.retain(|note| note.from < end);
    out
}

/// What the log must be, up to frame `end`.
fn as_log(notes: &[Expected], end: u64) -> Vec<Heard> {
    let mut log = Vec::new();
    for note in notes {
        for (frame, on) in [(note.from, true), (note.to, false)] {
            if frame < end {
                log.push(Heard {
                    frame,
                    on,
                    key: note.key,
                    note: note.note,
                });
            }
        }
    }
    log.sort_unstable();
    log
}

/// The notes played by a sampler alone, from one moment to the next.
fn reference(notes: &[Expected], frames: usize) -> Result<Vec<f32>, String> {
    let sounds = Sounds::new(RATE);
    let mut pool: Pool<Arc<[f32]>> = Pool::new(RATE, 256, SamplerConfig::DEFAULT);
    let mut moments: Vec<(u64, bool, usize)> = Vec::new();
    for (n, note) in notes.iter().enumerate() {
        moments.push((note.from, true, n));
        moments.push((note.to, false, n));
    }
    moments.sort_unstable();
    let mut out = vec![0.0f32; frames];
    let mut done = 0;
    let mut moments = moments.into_iter().peekable();
    while done < frames {
        while let Some((_, on, n)) = moments.next_if(|(at, ..)| *at <= done as u64) {
            let id = NoteId(n as u64);
            if !on {
                pool.note_off(id, 0);
                continue;
            }
            let velocity = f32::from(clip::strength(notes[n].velocity)) / 65_535.0;
            let (sound, how) = sounds.note(notes[n].key, velocity).ok_or("no such sound")?;
            if pool.note_on(id, sound, &how, 0).is_err() {
                return Err("the reference has too few voices".into());
            }
        }
        let next = moments.peek().map_or(frames, |(at, ..)| *at as usize);
        let until = next.min(frames).min(done + 4096);
        let mut other = vec![0.0f32; until - done];
        pool.process(&mut [&mut out[done..until], &mut other])
            .map_err(|e| format!("{e:?}"))?;
        pool.collect_finished();
        done = until;
    }
    Ok(out)
}

/// Hold what was rendered to a list of notes.
fn prove(report: &mut Report, name: &str, rig: &Rig, notes: &[Expected]) -> Result<(), String> {
    let end = rig.frames();
    report.check(
        format!("{name}: every note starts and ends on its frame"),
        check_same("entries", &rig.log(), &as_log(notes, end)),
    );
    let reference = reference(notes, end as usize)?;
    let quiet = rig.control.stats().reduction_db == 0.0;
    report.check(
        format!("{name}: the limiter had nothing to do"),
        quiet
            .then(|| format!("the loudest sample is {:.3}", peak(&rig.left)))
            .ok_or("it turned the output down".into()),
    );
    report.check(
        format!("{name}: null test"),
        check_null(&rig.left, &reference, NULL_DB),
    );
    report.check(
        format!("{name}: no clicks"),
        check_no_clicks(&rig.left, &reference, JUMP),
    );
    report.check(
        format!("{name}: left and right are the same"),
        check_identical(&rig.left, &rig.right),
    );
    report.check(format!("{name}: counters"), rig.counters());
    Ok(())
}

/// The clip a visitor finds, round and round.
fn two_bars(report: &mut Report) -> Result<(), String> {
    let name = "two bars";
    let clip = Clip::demo();
    let mut rig = Rig::new(&clip)?;
    let origin = rig.control.play(0)?;
    rig.render_to(origin + 14 * u64::from(RATE), &[BLOCK])?;
    let notes = expected(&clip, origin, rig.frames());
    prove(report, name, &rig, &notes)?;
    report.check(
        format!("{name}: fingerprint"),
        check_fingerprint(&rig.left, 0xbdd9_f3d1_87ea_ad04),
    );
    // By hand: a quarter note at 100 a minute is 28 800 frames, so two bars are 230 400.
    let starts = rig.log.iter().filter(|h| h.on && h.key == 45);
    let starts: Vec<u64> = starts.map(|h| h.frame - origin).collect();
    report.check(
        format!("{name}: the first note comes every 230 400 frames"),
        check_same("starts", &starts, &[0, 230_400, 460_800]),
    );

    // From the middle: a note that began before is not begun part-way.
    let mut rig = Rig::new(&clip)?;
    let from = 5 * PPQ;
    let origin = rig.control.play(from)?;
    rig.render_to(origin + 2 * u64::from(RATE), &[BLOCK])?;
    let first = rig.log.iter().find(|h| h.on).map(|h| h.frame - origin);
    let next = clip.notes.iter().map(|n| n.start).find(|at| *at >= from);
    let next = next.map(|at| frame_of(at, clip.tempo) - frame_of(from, clip.tempo));
    report.check(
        format!("{name}: played from the sixth quarter"),
        if first == next {
            Ok(format!("the first note comes after {first:?} frames"))
        } else {
            Err(format!(
                "the first note comes after {first:?} frames, not {next:?}"
            ))
        },
    );
    Ok(())
}

/// Four long notes. Each is changed in another way while all sound.
fn while_it_sounds(report: &mut Report) -> Result<(), String> {
    let name = "changed while it sounds";
    let mut clip = Clip::empty();
    clip.tempo = 120; // A quarter note is 24 000 frames.
    for (id, key) in (1..).zip([48, 55, 60, 64]) {
        clip.notes.push(Note {
            id,
            start: 0,
            length: 8 * PPQ,
            key,
            velocity: 90,
        });
    }
    let mut document = Document::new(clip.clone());
    let mut rig = Rig::new(&clip)?;
    let origin = rig.control.play(0)?;
    let mut notes = expected(&clip, origin, origin + 1);
    let quarter = |n: u64| origin + n * 24_000;
    let mut change = |rig: &mut Rig, at: u64, id: u32, how: &dyn Fn(&mut Document) -> bool| {
        rig.render_to(at, &[BLOCK])?;
        document.choose(&[id]);
        if !how(&mut document) {
            return Err(format!("note {id} was not changed"));
        }
        rig.control.apply(document.clip())
    };

    // The first is taken out: it ends at once.
    notes[0].to = change(&mut rig, quarter(1), 1, &Document::remove)?;
    // The second gets an end that is still to come, and the third a later one.
    change(&mut rig, quarter(2) + 77, 2, &|d| {
        d.grab() && d.stretch(-3 * PPQ) && d.release()
    })?;
    notes[1].to = quarter(5);
    change(&mut rig, quarter(3), 3, &|d| {
        d.grab() && d.stretch(2 * PPQ) && d.release()
    })?;
    notes[2].to = quarter(10);
    // The fourth is moved to another key: it ends at once, and comes on the new one the next time round.
    let moved = change(&mut rig, quarter(6) + 1_000, 4, &|d| {
        d.grab() && d.drag(0, 3) && d.release()
    })?;
    notes[3].to = moved;
    // An end that is already past ends it now.
    notes[2].to = change(&mut rig, quarter(9), 3, &|d| {
        d.grab() && d.stretch(-6 * PPQ) && d.release()
    })?;
    rig.render_to(quarter(16) + 60_000, &[BLOCK])?;
    let round = expected(document.clip(), quarter(16), rig.frames());
    notes.extend(round);
    prove(report, name, &rig, &notes)?;

    // The deliberate break: the same null test, if the note that was taken out had sounded on.
    let mut hangs = notes.clone();
    hangs[0].to = quarter(8);
    report.check(
        format!("{name}: a note that sounds on after it was taken out is noticed"),
        check_noticed(check_null(
            &rig.left,
            &reference(&hangs, rig.left.len())?,
            NULL_DB,
        )),
    );
    Ok(())
}

/// Numbers that look like chance and are the same every time.
struct Chance(u32);

impl Chance {
    fn below(&mut self, most: u32) -> u32 {
        self.0 = self.0.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        ((u64::from(self.0) * u64::from(most)) >> 32) as u32
    }
}

/// What sounds, going by the log: each key with its note.
#[derive(Default)]
struct Sounding(BTreeMap<u8, u32>);

impl Sounding {
    /// Take an entry in. False if a key began that had not ended, or ended without having begun.
    fn take(&mut self, heard: &Heard) -> bool {
        if heard.on {
            self.0.insert(heard.key, heard.note).is_none()
        } else {
            self.0.remove(&heard.key) == Some(heard.note)
        }
    }
}

/// One change as a visitor might make it. True if the clip is another one now.
fn change(document: &mut Document, chance: &mut Chance) -> bool {
    let grid = PPQ / 4;
    let some: Vec<u32> = document
        .clip()
        .notes
        .iter()
        .map(|n| n.id)
        .filter(|_| chance.below(4) == 0)
        .collect();
    document.choose(&some);
    let ticks = Ticks::from(chance.below(17)) - 8;
    match chance.below(12) {
        0 | 1 => {
            let start = Ticks::from(chance.below(32)) * grid;
            let length = Ticks::from(1 + chance.below(12)) * grid;
            let key = 40 + chance.below(40) as u8;
            document.add(start, length, key, 90).is_some()
        }
        2 => document.remove(),
        3 => document.duplicate(ticks.abs() * grid),
        4 => document.undo(),
        5 => document.redo(),
        6 => document.quantize(2 * grid, 1.0),
        7 => document.set_velocity(1 + chance.below(127) as u8),
        8 => document.copy() && document.paste(Ticks::from(chance.below(32)) * grid),
        9 => document.grab() && document.stretch(ticks * grid),
        _ => document.grab() && document.drag(ticks * 1_111, ticks as i32),
    }
}

/// Half a minute of changes, several a second, as fast as a hand can drag.
fn storm(report: &mut Report) -> Result<(), String> {
    let name = "a storm of changes";
    let mut document = Document::new(Clip::demo());
    let mut chance = Chance(26);
    let mut rig = Rig::new(document.clip())?;
    rig.control.play(0)?;
    let (mut changes, mut wrong) = (0, Vec::new());
    let mut sounding = Sounding::default();
    let mut seen = 0;
    while rig.frames() < 30 * u64::from(RATE) {
        let mut heard_from = 0;
        if change(&mut document, &mut chance) {
            heard_from = rig.control.apply(document.clip())?;
            changes += 1;
        }
        // From 5 to 105 ms until the next one.
        let next = rig.frames() + 256 + u64::from(chance.below(4_800));
        rig.render_to(next.max(heard_from + 1), &[128])?;
        for heard in &rig.log[seen..] {
            if !sounding.take(heard) {
                wrong.push(format!("{heard:?} does not follow from what was before"));
            }
        }
        seen = rig.log.len();
        // Every key that sounds must belong to a note that is there now, on that key, at this place.
        let tick = rig.control.tick_at(rig.frames() - 1).unwrap_or(-1);
        for (key, id) in &sounding.0 {
            let there = document
                .clip()
                .notes
                .iter()
                .any(|n| n.id == *id && n.key == *key && (n.start..n.end()).contains(&tick));
            if !there {
                wrong.push(format!(
                    "note {id} still sounds on key {key} at tick {tick}",
                ));
            }
        }
        if chance.below(3) == 0 {
            document.release();
        }
    }
    report.check(
        format!("{name}: what sounds is always a note that is there"),
        match wrong.first() {
            None => Ok(format!(
                "{changes} changes, {} notes begun",
                rig.control.stats().notes
            )),
            Some(first) => Err(format!("{} times; first {first}", wrong.len())),
        },
    );
    let stopped = rig.control.stop()?;
    rig.render_to(stopped + u64::from(RATE), &[BLOCK])?;
    let left = rig.log[seen..].iter().all(|heard| sounding.take(heard));
    report.check(
        format!("{name}: after Stop no key hangs"),
        if left && sounding.0.is_empty() {
            Ok(format!(
                "{} entries, each start with its end",
                rig.log.len()
            ))
        } else {
            Err(format!("still sounding: {:?}", sounding.0))
        },
    );
    let quiet = (stopped + u64::from(RATE) / 2) as usize;
    report.check(
        format!("{name}: half a second after it is silent"),
        check_silent(&rig.left, quiet..rig.left.len()),
    );
    report.check(format!("{name}: counters"), rig.counters());
    Ok(())
}

/// The playhead that a page draws, held to the frames the notes sound on.
fn tempo_and_length(report: &mut Report) -> Result<(), String> {
    let name = "tempo and length";
    let mut clip = Clip::demo();
    let mut rig = Rig::new(&clip)?;
    rig.control.play(0)?;
    let mut turns = Vec::new();
    // Frame, tick and ticks per frame of the last step, as a page is told them.
    let mut told = (0, 0, 0.0);
    let (mut last, mut largest) = (STOPPED, 0.0f64);
    while rig.frames() < 20 * u64::from(RATE) {
        let from = rig.frames();
        let next = match from {
            192_000 => Some((180, 2)),
            384_000 => Some((67, 2)),
            576_000 => Some((67, 1)),
            _ => None,
        };
        if let Some((tempo, bars)) = next {
            (clip.tempo, clip.bars) = (tempo, bars);
            clip.tidy(&[]);
            rig.control.apply(&clip)?;
        }
        rig.render_to(from + 128, &[128])?;
        for frame in from..from + 128 {
            let step = rig.control.step_at(frame);
            let Some(tick) = rig.control.tick_at(frame) else {
                continue;
            };
            if step != last {
                if tick < 100 {
                    turns.push(frame);
                }
                told = (frame, tick, rig.control.ticks_per_frame());
                last = step;
            }
            let drawn = told.1 as f64 + (frame - told.0) as f64 * told.2;
            largest = largest.max((drawn - tick as f64).abs());
        }
    }
    // A frame at 180 beats a minute is 1.7 ticks. A pixel is a few hundred.
    report.check(
        format!("{name}: a page that is told each step draws the playhead where it is"),
        if largest < 4.0 {
            Ok(format!("at most {largest:.2} ticks beside it"))
        } else {
            Err(format!("{largest:.2} ticks beside it"))
        },
    );
    let first = clip
        .notes
        .iter()
        .find(|n| n.start == 0)
        .ok_or("no first note")?;
    let starts = rig.log.iter().filter(|h| h.on && h.note == first.id);
    let starts: Vec<u64> = starts.map(|h| h.frame).collect();
    report.check(
        format!("{name}: each time round begins with the first note"),
        // The playhead names the next tick that sounds, so it can be there one frame before.
        if turns.len() == starts.len()
            && turns
                .iter()
                .zip(&starts)
                .all(|(t, s)| (*t..=t + 1).contains(s))
        {
            Ok(format!("{} rounds", turns.len()))
        } else {
            Err(format!("{turns:?} against {starts:?}"))
        },
    );
    report.check(format!("{name}: counters"), rig.counters());
    Ok(())
}

fn without_a_loop(report: &mut Report) -> Result<(), String> {
    let name = "without a loop";
    let clip = Clip::demo();
    let mut rig = Rig::new(&clip)?;
    rig.control.set_looping(false)?;
    let origin = rig.control.play(0)?;
    let end = origin + 230_400;
    rig.render_to(end + 2 * u64::from(RATE), &[BLOCK])?;
    let notes = expected(&clip, origin, end);
    report.check(
        format!("{name}: it plays once"),
        check_same("entries", &rig.log(), &as_log(&notes, u64::MAX)),
    );
    let over = !rig.control.is_playing()
        && rig
            .control
            .tick_at(end - 1)
            .is_none_or(|tick| tick < clip.length())
        && rig.control.step_at(end) == STOPPED;
    report.check(
        format!("{name}: and then it is over"),
        over.then(|| "it stopped at the end".into())
            .ok_or("it still says that it plays".into()),
    );
    report.check(format!("{name}: counters"), rig.counters());
    Ok(())
}

/// Two keys pressed by hand, one of them twice, with nothing else playing.
fn by_hand(report: &mut Report) -> Result<(), String> {
    let name = "keys by hand";
    let mut rig = Rig::new(&Clip::empty())?;
    let mut taken = true;
    let presses = [
        (1_000, 60, 100),
        (5_000, 67, 70),
        (20_000, 60, 40),
        (30_000, 60, 0),
        (41_000, 67, 0),
        // Pressed and let go before the next block: a quick tap while the page is busy.
        (60_000, 72, 100),
        (60_000, 72, 0),
    ];
    for (at, key, velocity) in presses {
        rig.render_to(at, &[BLOCK])?;
        taken &= match velocity {
            0 => rig.control.let_go(key),
            velocity => rig.control.press(key, velocity),
        };
    }
    taken &= !rig.control.press(128, 100);
    rig.render_to(96_000, &[BLOCK])?;
    let note = |from, to, key, velocity: f32| Expected {
        from,
        to,
        key,
        velocity: velocity as u8,
        note: 0,
    };
    let notes = [
        note(1_000, 20_000, 60, 100.0),
        note(5_000, 41_000, 67, 70.0),
        note(20_000, 30_000, 60, 40.0),
        note(60_000, 60_960, 72, 100.0),
    ];
    report.check(
        format!("{name}: each sounds from its press until it is let go, and for 20 ms at least"),
        if taken {
            check_null(&rig.left, &reference(&notes, rig.left.len())?, NULL_DB)
        } else {
            Err("a press was wrongly taken or refused".into())
        },
    );
    report.check(format!("{name}: counters"), rig.counters());
    Ok(())
}

fn block_sizes(report: &mut Report) -> Result<(), String> {
    let play = |sizes: &[usize]| {
        let mut rig = Rig::new(&Clip::demo())?;
        rig.control.play(0)?;
        rig.render_to(6 * u64::from(RATE), sizes)?;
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

/// Once it plays, nothing allocates: not the callback, and not the control side unless the notes are changed.
fn allocations(report: &mut Report) -> Result<(), String> {
    let (mut renderer, mut control) = engine::offline(false, RATE, BLOCK as u32)?;
    // As many notes as there can be, four at a time.
    let mut clip = Clip::empty();
    clip.bars = 16;
    clip.tempo = TEMPOS.0;
    let step = clip.length() / (MOST_NOTES as Ticks / 4);
    clip.notes = (0..MOST_NOTES as u32)
        .map(|n| Note {
            id: n + 1,
            start: Ticks::from(n / 4) * step,
            length: step / 2,
            key: 36 + (n * 7 % 60) as u8,
            velocity: 60,
        })
        .collect();
    clip.tidy(&[]);
    control.apply(&clip)?;
    control.play(0)?;
    let mut block = vec![0.0f32; 2 * BLOCK];
    let mut run = |blocks: usize| -> Result<(), String> {
        for n in 0..blocks {
            match n % 100 {
                0 => _ = control.press(90, 80),
                50 => _ = control.let_go(90),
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
    report.check("allocations: none in 21 s of the fullest clip", outcome);
    let stats = control.stats();
    report.check(
        "allocations: and it was playing",
        if stats.notes > 200 && stats.trouble == 0 {
            Ok(format!("{} notes", stats.notes))
        } else {
            Err(format!("{stats:?}"))
        },
    );
    Ok(())
}
