//! The self-test: the whole engine, run with no audio device, and proof of what it rendered.
//!
//! 1. **The log.** The audio side writes down the frame of every note's start and end. It must equal a list worked out
//!    here from the chords, the meters and the tempo with whole numbers alone.
//! 2. **The null test.** That list goes to a second sampler which knows nothing of sequencers. The engine's output minus
//!    that sampler's must be 90 dB down or more.
//! 3. **The counters.** Nothing late, stolen, refused or dropped, and no allocation while it plays.

use std::sync::Arc;

use aethergate::Offline;
use blueprint_testkit::{
    AllocWatch, Outcome, Report, check_fingerprint, check_identical, check_no_clicks,
    check_noticed, check_null, check_same, check_silent, peak,
};
use cantrips::sampler::{Note, NoteId, Pool, SamplerConfig};
use procession::PPQ;

use crate::engine::{self, CLICK, Control, Heard, TONE};
use crate::song::{Bar, Song};
use crate::sound::Sounds;
use crate::theory::{Key, Scale};

const RATE: u32 = 48_000;
const BLOCK: usize = 256;
const NULL_DB: f64 = -90.0;
/// The largest jump the rendered audio may have that the reference does not.
const JUMP: f32 = 1e-4;

type Scenario = fn(&mut Report) -> Result<(), String>;

/// Run every scenario and return the report.
pub fn run() -> Report {
    let scenarios: [(&str, Scenario); 7] = [
        ("four chords", four_chords),
        ("odd meters", odd_meters),
        ("block sizes", block_sizes),
        ("changes while playing", changes),
        ("chords by hand", by_hand),
        ("beat light", light),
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
    fn new(song: &Song) -> Result<Rig, String> {
        let (renderer, mut control) = engine::offline(true, RATE, BLOCK as u32)?;
        control.apply(song)?;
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

    /// The log in order of time. Which key an end belongs to is not written down.
    fn log(&self) -> Vec<Heard> {
        let mut log = self.log.clone();
        log.sort();
        log
    }
}

/// A note as this test works it out: its frames, its key and how hard.
struct Expected {
    from: u64,
    to: u64,
    click: bool,
    key: u8,
    velocity: f32,
}

/// The first frame at or after a tick. A quarter note has `PPQ` ticks.
fn frame_of(tick: i64, tempo: u32) -> u64 {
    let numerator = tick as u128 * 60 * u128::from(RATE);
    numerator.div_ceil(PPQ as u128 * u128::from(tempo)) as u64
}

/// Every note of a song that begins before frame `end`, if its first bar begins on frame `origin`.
fn expected(song: &Song, origin: u64, end: u64) -> Vec<Expected> {
    let whole: i64 = song.bars[..song.count]
        .iter()
        .map(|b| i64::from(b.meter().beats) * 4 * PPQ / i64::from(b.meter().unit))
        .sum();
    let mut out = Vec::new();
    let mut origin = origin;
    while origin < end {
        let at = |tick: i64| origin + frame_of(tick, song.tempo);
        let mut bar_at = 0;
        for bar in &song.bars[..song.count] {
            let meter = bar.meter();
            let beat = 4 * PPQ / i64::from(meter.unit);
            let keys = song.key.chord(bar.degree, song.sevenths).keys();
            let length = i64::from(meter.beats) * beat;
            let mut add = |click: bool, from: i64, holds: i64, key: u8, velocity: u16| {
                out.push(Expected {
                    from: at(bar_at + from),
                    to: at(bar_at + from + holds),
                    click,
                    key,
                    velocity: f32::from(velocity) / 65_535.0,
                });
            };
            let mut group_at = 0;
            let mut group_starts = Vec::new();
            for group in meter.groups {
                let (from, holds) = (group_at * beat, i64::from(*group) * beat * 7 / 8);
                let velocity = if group_at == 0 { 58_000 } else { 46_000 };
                for key in &keys[1..] {
                    if song.chords {
                        add(false, from, holds, *key, velocity);
                    }
                }
                group_starts.push(group_at);
                group_at += i64::from(*group);
            }
            if song.chords {
                add(false, 0, length * 15 / 16, keys[0], 58_000);
            }
            for n in 0..i64::from(meter.beats) {
                let number = match n {
                    0 => 0,
                    n if group_starts.contains(&n) => 1,
                    _ => 2,
                };
                if song.clicks {
                    add(true, n * beat, 0, number, u16::MAX);
                }
            }
            bar_at += length;
        }
        origin += frame_of(whole, song.tempo);
    }
    out.retain(|note| note.from < end);
    out
}

/// What the log must be, up to frame `end`.
fn as_log(notes: &[Expected], end: u64) -> Vec<Heard> {
    let mut log = Vec::new();
    for note in notes {
        log.push(Heard {
            frame: note.from,
            on: true,
            click: note.click,
            key: note.key,
        });
        if !note.click && note.to < end {
            log.push(Heard {
                frame: note.to,
                on: false,
                click: false,
                key: 0,
            });
        }
    }
    log.sort();
    log
}

/// The notes played by a sampler alone, one frame at a time.
fn reference(notes: &[Expected], frames: usize) -> Result<Vec<f32>, String> {
    let sounds = Sounds::new(RATE);
    let mut pool: Pool<Arc<[f32]>> = Pool::new(RATE, 256, SamplerConfig::DEFAULT);
    let mut moments: Vec<(u64, bool, usize)> = Vec::new();
    for (n, note) in notes.iter().enumerate() {
        moments.push((note.from, true, n));
        if !note.click {
            moments.push((note.to, false, n));
        }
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
            let note = &notes[n];
            let (sound, how) = match note.click {
                true => (sounds.click(note.key), CLICK),
                false => (sounds.tone(note.key), TONE),
            };
            let how = Note {
                velocity: note.velocity,
                ..how
            };
            let started = pool.note_on(id, sound.ok_or("no such sound")?, &how, 0);
            if started.is_err() {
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

fn check_counters(rig: &Rig) -> Outcome {
    let stats = rig.control.stats();
    match stats.trouble {
        0 => Ok(format!(
            "{} notes; nothing stolen, late or dropped",
            stats.notes
        )),
        n => Err(format!("{n} notes stolen, late or dropped")),
    }
}

/// Play a song from its start and hold it to the list and the reference.
fn prove(report: &mut Report, name: &str, song: &Song, seconds: u64) -> Result<Rig, String> {
    let mut rig = Rig::new(song)?;
    let origin = rig.control.play()?;
    let end = origin + seconds * u64::from(RATE);
    rig.render_to(end, &[BLOCK])?;
    let notes = expected(song, origin, end);
    report.check(
        format!("{name}: every note starts and ends on its frame"),
        check_same("entries", &rig.log(), &as_log(&notes, end)),
    );
    let reference = reference(&notes, end as usize)?;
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
    report.check(format!("{name}: counters"), check_counters(&rig));
    Ok(rig)
}

/// C, G, Am, F at 100 beats a minute, twice round and on.
fn four_chords(report: &mut Report) -> Result<(), String> {
    let name = "four chords";
    let song = Song::demo();
    let rig = prove(report, name, &song, 22)?;
    report.check(
        format!("{name}: fingerprint"),
        check_fingerprint(&rig.left, 0x7273_f6f5_f45d_af6c),
    );
    // The deliberate break: the same null test, with one note starting one frame late.
    let end = rig.frames();
    let start = rig.log.iter().map(|h| h.frame).min().unwrap_or(0);
    let mut late = expected(&song, start, end);
    let middle = late.len() / 2;
    late[middle].from += 1;
    report.check(
        format!("{name}: one note a single frame late is noticed"),
        check_noticed(check_null(
            &rig.left,
            &reference(&late, end as usize)?,
            NULL_DB,
        )),
    );
    // By hand: a beat at 100 a minute is 28 800 frames, so a bar is 115 200. Middle C is in C, Am and F.
    let origin = rig.log.iter().map(|h| h.frame).min().unwrap_or(0);
    let mut cs: Vec<u64> = rig
        .log()
        .iter()
        .filter(|h| h.on && !h.click && h.key == 60)
        .map(|h| (h.frame - origin) / 57_600)
        .collect();
    cs.truncate(6);
    report.check(
        format!("{name}: middle C is struck where the book has it"),
        check_same("half bars", &cs, &[0, 1, 4, 5, 6, 7]),
    );
    let bars = rig
        .log
        .iter()
        .filter(|h| h.click && h.key == 0)
        .map(|h| h.frame);
    let bars: Vec<u64> = bars.collect();
    let apart: Vec<u64> = bars.windows(2).map(|w| w[1] - w[0]).collect();
    report.check(
        format!("{name}: a bar is 115 200 frames"),
        check_same("bars", &apart, &vec![115_200; apart.len()]),
    );
    Ok(())
}

/// Five bars in five meters, in E flat minor, with sevenths.
fn odd_meters(report: &mut Report) -> Result<(), String> {
    let mut song = Song::of(&[(0, 4), (5, 2), (3, 3), (4, 1), (4, 0)]);
    song.key = Key::on(3, Scale::HarmonicMinor);
    song.sevenths = true;
    song.tempo = 133;
    prove(report, "odd meters", &song, 25)?;
    Ok(())
}

fn block_sizes(report: &mut Report) -> Result<(), String> {
    let song = Song::of(&[(0, 4), (4, 1)]);
    let play = |sizes: &[usize]| {
        let mut rig = Rig::new(&song)?;
        rig.control.play()?;
        rig.render_to(6 * u64::from(RATE), sizes)?;
        Ok::<_, String>(rig.left)
    };
    let even = play(&[BLOCK])?;
    for (label, sizes) in [("64", &[64][..]), ("ragged", &[1, 7, 255, 256, 31][..])] {
        report.check(
            format!("block sizes: {label} gives the same audio as 256"),
            check_identical(&play(sizes)?, &even),
        );
    }
    Ok(())
}

fn changes(report: &mut Report) -> Result<(), String> {
    let name = "changes while playing";
    let song = Song::demo();
    let rate = u64::from(RATE);

    // Change the third bar while the first one sounds: until then nothing may differ.
    let mut plain = Rig::new(&song)?;
    let origin = plain.control.play()?;
    let third = origin + 2 * 115_200;
    plain.render_to(third + rate, &[BLOCK])?;
    let mut edited = Rig::new(&song)?;
    edited.control.play()?;
    edited.render_to(origin + rate / 2, &[BLOCK])?;
    let mut other = song;
    other.bars[2].degree = 1;
    edited.control.apply(&other)?;
    edited.render_to(third + rate, &[BLOCK])?;
    let upto = third as usize;
    report.check(
        format!("{name}: a chord changed two bars ahead leaves what sounds alone"),
        check_identical(&edited.left[..upto], &plain.left[..upto]),
    );
    let notes = expected(&other, origin, edited.frames());
    report.check(
        format!("{name}: and is heard in its bar"),
        check_null(
            &edited.left,
            &reference(&notes, edited.left.len())?,
            NULL_DB,
        ),
    );

    // Another tempo in the middle of a chord, a bar more, and then only the first bar, while the third one plays.
    let mut rig = Rig::new(&song)?;
    rig.control.play()?;
    rig.render_to(origin + rate, &[BLOCK])?;
    let mut now = song;
    now.tempo = 180;
    rig.control.apply(&now)?;
    now.count = 5;
    now.bars[4] = Bar {
        degree: 4,
        meter: 4,
    };
    rig.control.apply(&now)?;
    rig.render_to(origin + 4 * rate, &[BLOCK])?;
    let beat = rig.control.beat_at(rig.control.earliest());
    now.count = 1;
    let asked = rig.frames();
    rig.control.apply(&now)?;
    let restarts = rig.control.earliest();
    rig.render_to(asked + 6 * rate, &[BLOCK])?;
    let after = |h: &&Heard| h.click && h.key == 0 && h.frame >= asked;
    let firsts: Vec<u64> = rig.log.iter().filter(after).map(|h| h.frame).collect();
    let apart: Vec<u64> = firsts.windows(2).map(|w| w[1] - w[0]).collect();
    report.check(
        format!("{name}: a loop cut shorter than where it is starts again at once"),
        if beat >= Some(4)
            && firsts.first() == Some(&restarts)
            && apart.iter().all(|a| *a == 64_000)
        {
            Ok(format!(
                "it was at beat {beat:?}; {} bars of 64 000 frames follow",
                firsts.len()
            ))
        } else {
            Err(format!("beat {beat:?}, bars on {firsts:?}, not {restarts}"))
        },
    );

    // Stop: every note must end.
    rig.control.stop()?;
    let stopped = rig.frames();
    rig.render_to(stopped + 2 * rate, &[BLOCK])?;
    let quiet = (stopped + rate / 2) as usize;
    report.check(
        format!("{name}: half a second after a stop it is silent"),
        check_silent(&rig.left, quiet..rig.left.len()),
    );
    report.check(format!("{name}: counters"), check_counters(&rig));
    Ok(())
}

/// Two chords struck by hand, the second in place of the first.
fn by_hand(report: &mut Report) -> Result<(), String> {
    let name = "chords by hand";
    let song = Song::demo();
    let mut rig = Rig::new(&song)?;
    rig.render_to(1_000, &[BLOCK])?;
    let (g, c) = (
        song.key.chord(4, true).keys(),
        song.key.chord(0, false).keys(),
    );
    let taken = rig.control.press(&g);
    rig.render_to(25_000, &[BLOCK])?;
    let taken = taken && rig.control.press(&c) && !rig.control.press(&[60; 6]);
    rig.render_to(96_000, &[BLOCK])?;
    let notes = |keys: &[u8], from: u64, to: u64| -> Vec<Expected> {
        keys.iter()
            .map(|key| Expected {
                from,
                to,
                click: false,
                key: *key,
                velocity: 58_000.0 / 65_535.0,
            })
            .collect()
    };
    let mut both = notes(&g, 1_000, 25_000);
    both.extend(notes(&c, 25_000, u64::MAX));
    report.check(
        format!("{name}: a press sounds in the next block and lets go of the one before"),
        if taken {
            check_null(&rig.left, &reference(&both, rig.left.len())?, NULL_DB)
        } else {
            Err("a press was wrongly taken or refused".into())
        },
    );
    report.check(format!("{name}: counters"), check_counters(&rig));
    Ok(())
}

/// The beat a page lights must change on the frames the clicks sound on.
fn light(report: &mut Report) -> Result<(), String> {
    for tempo in [240, 97] {
        let mut song = Song::of(&[(0, 4), (3, 1), (4, 3)]);
        song.tempo = tempo;
        let mut rig = Rig::new(&song)?;
        rig.control.play()?;
        let mut lit = Vec::new();
        let mut last = None;
        while rig.frames() < 12 * u64::from(RATE) {
            let from = rig.frames();
            rig.render_to(from + 128, &[128])?;
            for frame in from..from + 128 {
                let beat = rig.control.beat_at(frame);
                if beat != last {
                    lit.push((frame, beat));
                    last = beat;
                }
            }
        }
        let clicks = rig.log.iter().filter(|h| h.click).enumerate();
        let heard: Vec<_> = clicks.map(|(n, h)| (h.frame, Some(n % 16))).collect();
        report.check(
            format!("beat light: it moves on the frame of each click, tempo {tempo}"),
            check_same("beats", &lit, &heard),
        );
    }
    Ok(())
}

/// Once it plays, nothing allocates: not the callback, and not the control side unless the song is changed.
fn allocations(report: &mut Report) -> Result<(), String> {
    let (mut renderer, mut control) = engine::offline(false, RATE, BLOCK as u32)?;
    control.apply(&Song::fullest())?;
    control.play()?;
    let mut block = vec![0.0f32; 2 * BLOCK];
    let mut run = |blocks: usize| -> Result<(), String> {
        for n in 0..blocks {
            if n % 50 == 0 {
                control.press(&[48, 60, 64, 67]);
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
    report.check("allocations: none in 21 s of the fullest song", outcome);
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
