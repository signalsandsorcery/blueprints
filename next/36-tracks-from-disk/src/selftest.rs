//! The self-test: 24 tracks of an hour each with no audio device, read from a disk that is as slow as the test wants.
//!
//! What this blueprint proves and no other does is **sound that is read while it plays, by many readers that stay together**.
//! Each track is noise that no other track has and that never repeats, so a sum that is right to the bit has every track in
//! it on its own frame. The deliberate break moves one track by a single frame.
//!
//! The disk's time is counted and not waited for: a read is over when the player has rendered so many frames. So a disk that
//! hangs for three seconds is the same in every run.

use std::io::{Seek, SeekFrom, Write};
use std::ops::Range;
use std::time::{Duration, Instant};

use aethergate::Offline;
use blueprint_testkit::{
    AllocWatch, Outcome, Report, as_callback, check_fingerprint, check_identical, check_noticed,
    check_same, check_silent, check_zero, largest_step, peak,
};
use scriptorium_codec::{DecodeError, SampleFormat, Source, WavStream};
use scriptorium_stream::{FileFrames, FsSource, Next};

use crate::engine::{self, Control, STEP};
use crate::feeding::Feeding;
use crate::paper::Paper;
use crate::track::{MOST_TRACKS, Track, open};
use crate::{demo, engine::Report as Place};

const RATE: u32 = 48_000;
const SECOND: u64 = RATE as u64;
const HOUR: u64 = 3_600 * SECOND;
/// The disk looks for work after so many frames.
const BLOCK: usize = 256;
/// How long the sound falls or rises: 5 ms in whole steps.
const EDGE: usize = 256;
/// What a track of [`steady`] sounds like.
const LEVEL: f32 = 1.0 / 32.0;

type Scenario = fn(&mut Report) -> Result<(), String>;

/// Run every scenario and return the report.
pub fn run() -> Report {
    let scenarios: [(&str, Scenario); 15] = [
        ("together", together),
        ("a jump on a slow disk", slow_jump),
        ("a disk that hangs", hanging_disk),
        ("a busy disk", busy_disk),
        ("a bad place on the disk", bad_place),
        ("mute", mute),
        ("the end", the_end),
        ("stop and play", stop_and_play),
        ("hands", hands),
        ("block sizes", block_sizes),
        ("a thread and a slow source", thread),
        ("a file on the disk", real_file),
        ("the demo", the_demo),
        ("allocations", allocations),
        ("refusals", refusals),
    ];
    let mut report = Report::new();
    for (name, scenario) in scenarios {
        if let Err(error) = scenario(&mut report) {
            report.check(name, Err(format!("could not run: {error}")));
        }
    }
    report
}

/// The sample that a track has on a frame. It looks like chance, and no two tracks or frames have it from each other.
fn noise(track: usize, frame: u64) -> i16 {
    let mut x = (frame << 5 | track as u64).wrapping_mul(0x9e37_79b9_7f4a_7c15);
    x = (x ^ (x >> 31)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
    (x >> 53) as i16 - 1_024
}

fn heard(sample: i16) -> f32 {
    f32::from(sample) / 32_768.0
}

fn name(track: usize) -> String {
    format!("track {}", track + 1)
}

/// `count` tracks of noise, an hour each. `late` is by how many frames the last one lies wrong.
fn noises(count: usize, late: u64) -> Result<Vec<Track<Paper>>, String> {
    let one = |track| {
        let late = if track + 1 == count { late } else { 0 };
        let sound = move |frame| noise(track, frame + late);
        open(&name(track), Paper::new(RATE, HOUR, Box::new(sound))?)
    };
    (0..count).map(one).collect()
}

/// 24 tracks that rise to one level and stay there. The sum says how many are heard, and any jump in it is a click.
fn steady() -> Result<Vec<Track<Paper>>, String> {
    let sound = |frame: u64| (frame / 2).min((LEVEL * 32_768.0) as u64) as i16;
    let one = |track| open(&name(track), Paper::new(RATE, HOUR, Box::new(sound))?);
    (0..MOST_TRACKS).map(one).collect()
}

/// A disk that takes its time, counted in rendered frames.
struct Disk<B: Source> {
    feeding: Feeding<FileFrames<B>>,
    /// How long one read takes.
    read: u64,
    /// No read is over in these frames.
    hangs: Range<u64>,
    /// The read that is on its way: for which track, and when it is over.
    busy: Option<(usize, u64)>,
    /// Until when the disk has worked.
    clock: u64,
    said: Vec<String>,
}

impl<B: Source> Disk<B> {
    fn work(&mut self, now: u64) {
        loop {
            match self.busy {
                Some((track, over)) if over <= now => {
                    self.said.extend(self.feeding.serve(track).err());
                    (self.clock, self.busy) = (over, None);
                }
                Some(_) => return,
                None => match self.feeding.turn() {
                    Next::Serve(track) => {
                        let mut over = self.clock + self.read;
                        if over > self.hangs.start && self.clock < self.hangs.end {
                            over = self.hangs.end + self.read;
                        }
                        self.busy = Some((track, over));
                    }
                    Next::Wait(_) => {
                        self.clock = now;
                        return;
                    }
                },
            }
        }
    }
}

/// The player, its disk, and everything that was heard.
struct Rig<B: Source> {
    renderer: Offline,
    control: Control,
    disk: Disk<B>,
    out: Vec<f32>,
    /// Frames on which the right channel was not the left one.
    apart: u64,
    reports: Vec<Place>,
}

impl<B: Source> Rig<B> {
    /// Playing from the start. One read of the disk takes this many milliseconds.
    fn new(tracks: Vec<Track<B>>, read_ms: u64) -> Result<Rig<B>, String> {
        let (renderer, mut control, feeding) = engine::offline(tracks, 512)?;
        control.play()?;
        Ok(Rig {
            renderer,
            control,
            disk: Disk {
                feeding,
                read: read_ms * SECOND / 1_000,
                hangs: 0..0,
                busy: None,
                clock: 0,
                said: Vec::new(),
            },
            out: Vec::new(),
            apart: 0,
            reports: Vec::new(),
        })
    }

    fn render(&mut self, frames: u64) {
        self.render_in(frames, &[BLOCK], BLOCK);
    }

    /// Render in blocks of these sizes. The disk works every `period` frames.
    fn render_in(&mut self, frames: u64, sizes: &[usize], period: usize) {
        let end = self.out.len() + frames as usize;
        let mut scratch = [0.0; 1_024];
        for size in sizes.iter().cycle() {
            let now = self.out.len();
            if now == end {
                break;
            }
            if now.is_multiple_of(period) {
                self.disk.work(now as u64);
            }
            let block = (end - now).min(*size).min(period - now % period);
            let block = &mut scratch[..2 * block];
            self.renderer.render(block);
            for pair in block.as_chunks::<2>().0 {
                self.out.push(pair[0]);
                self.apart += u64::from(pair[0] != pair[1]);
            }
            while let Some(report) = self.control.report() {
                self.reports.push(report);
            }
        }
    }

    fn now(&self) -> u64 {
        self.out.len() as u64
    }

    /// Which frame of the song an output frame is, from the reports.
    fn place(&self, frame: u64) -> Option<u64> {
        let after = self.reports.partition_point(|report| report.frame <= frame);
        let report = self.reports[..after].last().filter(|report| report.plays)?;
        u64::try_from(report.at + (frame - report.frame) as i64).ok()
    }

    /// The first report after this output frame that says the song is just before `to`: where a jump landed.
    fn landed(&self, after: u64, to: u64) -> Result<u64, String> {
        let at = to as i64 - EDGE as i64;
        let mut reports = self.reports.iter();
        let report = reports.find(|r| r.plays && r.frame >= after && r.at == at);
        let report = report.ok_or_else(|| format!("no jump to frame {to} was reported"))?;
        Ok(report.frame)
    }

    /// Whether these output frames are the sum of all noise tracks but `without`, to the bit, each on its own frame.
    fn check_sum(&self, frames: Range<u64>, without: &[usize]) -> Outcome {
        let range = frames.start as usize..frames.end as usize;
        let Some(out) = self.out.get(range).filter(|out| !out.is_empty()) else {
            return Err("nothing was rendered there".into());
        };
        let tracks: Vec<usize> = (0..self.control.tracks())
            .filter(|track| !without.contains(track))
            .collect();
        let mut due = Vec::new();
        for n in frames {
            let place = self
                .place(n)
                .ok_or(format!("it stood still on frame {n}"))?;
            due.push(
                tracks
                    .iter()
                    .fold(0.0, |sum, track| sum + heard(noise(*track, place))),
            );
        }
        check_identical(out, &due)
    }
}

/// Join checks of several stretches to one line.
fn all(checks: impl IntoIterator<Item = Outcome>) -> Outcome {
    let mut count = 0;
    for check in checks {
        check.map_err(|e| format!("stretch {}: {e}", count + 1))?;
        count += 1;
    }
    Ok(format!("{count} stretches, each to the bit"))
}

fn ms(frames: u64) -> f64 {
    frames as f64 * 1_000.0 / SECOND as f64
}

/// 24 tracks from the first frame on, and after every jump.
fn together(report: &mut Report) -> Result<(), String> {
    let places = [
        2_400 * SECOND,
        17,
        HOUR - SECOND,
        2_400 * SECOND + 1,
        0,
        100,
        1_800 * SECOND,
    ];
    let play = |late| {
        let mut rig = Rig::new(noises(MOST_TRACKS, late)?, 0)?;
        rig.render(SECOND);
        let mut checks = Vec::new();
        let (mut from, mut slowest) = (rig.landed(0, 0)? + EDGE as u64, 0);
        for to in places {
            let asked = rig.now();
            rig.control.jump(to)?;
            rig.render(SECOND / 2);
            let landed = rig.landed(asked, to)?;
            slowest = slowest.max(landed - asked);
            // The old place to the bit until it falls, the new one from the frame that was asked for.
            checks.push(rig.check_sum(from..landed - EDGE as u64, &[]));
            from = landed + EDGE as u64;
            checks.push(check_same("place", &[rig.place(from)], &[Some(to)]));
        }
        checks.push(rig.check_sum(from..rig.now(), &[]));
        Ok::<_, String>((rig, all(checks), slowest))
    };
    let (rig, checks, slowest) = play(0)?;
    report.check(
        "24 tracks of an hour, each on its frame, and after 7 jumps",
        checks,
    );
    report.check(
        "both channels have the same",
        check_zero("frames apart", rig.apart),
    );
    report.check(
        "nobody was late",
        check_zero("late frames", late(&rig.control)),
    );
    report.check(
        "every report was read",
        check_zero("unread", rig.control.unread()),
    );
    report.note(
        "a jump, with a disk that takes no time",
        format!(
            "{:.1} ms from the order to the new place, at the most",
            ms(slowest)
        ),
    );
    let (_, checks, _) = play(1)?;
    report.check(
        "one track of 24 a single frame late is noticed",
        check_noticed(checks),
    );
    Ok(())
}

/// The frames that all tracks together were due and not heard.
fn late(control: &Control) -> u64 {
    (0..control.tracks()).map(|track| control.late(track)).sum()
}

/// A read takes 8 ms. The old place plays until all tracks have the new one.
fn slow_jump(report: &mut Report) -> Result<(), String> {
    let mut rig = Rig::new(noises(MOST_TRACKS, 0)?, 8)?;
    rig.render(5 * SECOND);
    let (asked, to) = (rig.now(), 1_234 * SECOND);
    rig.control.jump(to)?;
    rig.render(4 * SECOND);
    let landed = rig.landed(asked, to)?;
    let edge = EDGE as u64;
    let start = rig.landed(0, 0)? + edge;
    report.check(
        "a jump when a read takes 8 ms: the old place plays on until all have the new one",
        all([
            rig.check_sum(start..landed - edge, &[]),
            rig.check_sum(landed + edge..rig.now(), &[]),
            check_zero("late frames", late(&rig.control)),
        ]),
    );
    // If one track got its two seconds in full before the next one got anything, this would be more than a second.
    let (took, reads) = (ms(landed - asked), 8 * MOST_TRACKS);
    let outcome = format!("{took:.0} ms, and one read for each track is {reads} ms");
    report.check(
        "and it waits for hardly more than one read for each track",
        if took <= reads as f64 + 10.0 {
            Ok(outcome)
        } else {
            Err(outcome)
        },
    );
    Ok(())
}

/// Nothing comes from the disk for three seconds: what is heard, and where the tracks are afterwards.
fn hanging_disk(report: &mut Report) -> Result<(), String> {
    let hang = 5 * SECOND..8 * SECOND;
    let play = |tracks| {
        let mut rig = Rig::new(tracks, 8)?;
        rig.disk.hangs = hang.clone();
        rig.render(10 * SECOND);
        Ok::<_, String>(rig)
    };
    let rig = play(steady()?)?;
    let start = rig.landed(0, 0)? as usize + SECOND as usize;
    let all_heard = MOST_TRACKS as f32 * LEVEL;
    let find = |from: usize, wanted: fn(f32, f32) -> bool| {
        let found = rig.out[from..].iter().position(|x| wanted(*x, all_heard));
        found.map(|n| from + n).ok_or("it never came to that")
    };
    let first_out = find(start, |x, all| x < all)?;
    let silent = find(first_out, |x, _| x == 0.0)?;
    let first_back = find(silent, |x, _| x > 0.0)?;
    let all_back = find(first_back, |x, all| x == all)?;
    let into = |frame: usize| (frame as f64 - hang.start as f64) / SECOND as f64;
    report.note(
        "the disk hangs for 3 s",
        format!(
            "all 24 are heard for {:.2} s of it, some until {:.2} s, then silence; the first is back at {:.3} s and all at {:.3} s",
            into(first_out),
            into(silent),
            into(first_back),
            into(all_back)
        ),
    );
    let (step, at) = largest_step(&rig.out[start..]);
    // All of them at once are 24 levels in 5 ms. A single one that stops at once is a whole level.
    let outcome = format!(
        "the largest step is {step:.4}, at frame {}; a click is {LEVEL:.4}",
        start + at
    );
    report.check(
        "they go and come without a click",
        if step < LEVEL / 4.0 {
            Ok(outcome)
        } else {
            Err(outcome)
        },
    );
    report.check(
        "the disk may hang for a second and nobody hears it",
        if first_out as u64 >= hang.start + SECOND {
            Ok(String::new())
        } else {
            Err(format!("{:.2} s", into(first_out)))
        },
    );
    let rig = play(noises(MOST_TRACKS, 0)?)?;
    report.check(
        "afterwards every track is on the frame where it would have been without that",
        rig.check_sum(all_back as u64..rig.now(), &[]),
    );
    Ok(())
}

/// The disk has work for three quarters of its time, and then for more than all of it.
fn busy_disk(report: &mut Report) -> Result<(), String> {
    let mut rig = Rig::new(noises(MOST_TRACKS, 0)?, 16)?;
    rig.render(12 * SECOND);
    let start = rig.landed(0, 0)? + EDGE as u64;
    report.check(
        "12 s of 24 tracks when a read takes 16 ms",
        all([
            rig.check_sum(start..rig.now(), &[]),
            check_zero("late frames", late(&rig.control)),
        ]),
    );
    let mut rig = Rig::new(steady()?, 25)?;
    rig.render(12 * SECOND);
    let missing = (0..MOST_TRACKS).map(|track| rig.control.late(track));
    let (least, most) = (missing.clone().min(), missing.max());
    report.note(
        "a disk that is too slow for 24 tracks, 25 ms a read, for 12 s",
        format!(
            "the track that lacks least lacks {:.2} s, the one that lacks most {:.2} s",
            ms(least.unwrap_or(0)) / 1_000.0,
            ms(most.unwrap_or(0)) / 1_000.0
        ),
    );
    Ok(())
}

/// One track cannot be read from its 20th second on.
fn bad_place(report: &mut Report) -> Result<(), String> {
    const BAD: usize = 5;
    let tracks = (0..MOST_TRACKS).map(|track| {
        let paper = Paper::new(RATE, HOUR, Box::new(move |frame| noise(track, frame)))?;
        let paper = match track {
            BAD => paper.bad_from(20 * SECOND),
            _ => paper,
        };
        open(&name(track), paper)
    });
    let mut rig = Rig::new(tracks.collect::<Result<_, _>>()?, 0)?;
    let edge = EDGE as u64;
    rig.render(25 * SECOND);
    let start = rig.landed(0, 0)? + edge;
    let mut checks = vec![
        rig.check_sum(start..19 * SECOND, &[]),
        rig.check_sum(start + 20 * SECOND..rig.now(), &[BAD]),
    ];
    let said = rig.disk.said.clone();
    // Into the bad part: the others wait for it, but not for ever.
    let (asked, to) = (rig.now(), 100 * SECOND);
    rig.control.jump(to)?;
    rig.render(3 * SECOND);
    let landed = rig.landed(asked, to)?;
    checks.push(rig.check_sum(landed + edge..rig.now(), &[BAD]));
    // And back to where it can be read.
    let (again, to) = (rig.now(), 5 * SECOND);
    rig.control.jump(to)?;
    rig.render(3 * SECOND);
    let back = rig.landed(again, to)?;
    checks.push(rig.check_sum(back + edge..rig.now(), &[]));
    checks.push(match back - again {
        soon if soon < SECOND / 10 => Ok(String::new()),
        late => Err(format!("back only after {:.0} ms", ms(late))),
    });
    report.check(
        "one bad track falls silent, and the other 23 play on to the bit",
        all(checks),
    );
    report.check(
        "it is said once, with the track's name",
        match said.as_slice() {
            [one] if one.starts_with(&name(BAD)) => Ok(one.clone()),
            other => Err(format!("{other:?}")),
        },
    );
    report.note(
        "a jump to a place that one track cannot read",
        format!("the others wait {:.0} ms for it", ms(landed - asked)),
    );
    Ok(())
}

fn mute(report: &mut Report) -> Result<(), String> {
    let mut rig = Rig::new(noises(MOST_TRACKS, 0)?, 0)?;
    rig.render(SECOND);
    let edge = (EDGE + STEP) as u64;
    let muted = [0, 7, 23];
    for track in muted {
        rig.control.mute(track, true)?;
    }
    let silent = rig.now();
    rig.render(SECOND);
    for track in muted {
        rig.control.mute(track, false)?;
    }
    let back = rig.now();
    rig.render(SECOND);
    report.check(
        "a muted track is gone after 5 ms, keeps its place, and comes back on its frame",
        all([
            rig.check_sum(rig.landed(0, 0)? + edge..silent, &[]),
            rig.check_sum(silent + edge..back, &muted),
            rig.check_sum(back + edge..rig.now(), &[]),
        ]),
    );
    Ok(())
}

/// Tracks of different lengths. The song is as long as the longest.
fn the_end(report: &mut Report) -> Result<(), String> {
    let lengths = [SECOND, 2 * SECOND + 17, SECOND + 5];
    let tracks = lengths.iter().enumerate().map(|(track, frames)| {
        let sound = move |frame| noise(track, frame);
        open(&name(track), Paper::new(RATE, *frames, Box::new(sound))?)
    });
    let mut rig = Rig::new(tracks.collect::<Result<_, _>>()?, 0)?;
    rig.render(3 * SECOND);
    let start = (rig.landed(0, 0)? + EDGE as u64) as usize;
    let sum = |from: usize| {
        let song = from as u64..lengths[1];
        let due = song.map(|frame| {
            let sounding = (0..3).filter(|track| frame < lengths[*track]);
            sounding.fold(0.0, |sum, track| sum + heard(noise(track, frame)))
        });
        due.collect::<Vec<f32>>()
    };
    let whole = sum(0);
    let end = start + whole.len();
    report.check(
        "three tracks of different lengths, each to its last frame",
        check_identical(&rig.out[start..end], &whole),
    );
    report.check("then it stands", check_silent(&rig.out, end..rig.out.len()));
    // The next Play begins again. A jump behind the end of two of them is a jump like any other.
    let again = rig.now();
    rig.control.play()?;
    rig.render(SECOND / 2);
    let first = (rig.landed(again, 0)? + EDGE as u64) as usize;
    let (jumped, to) = (rig.now(), SECOND + SECOND / 2);
    rig.control.jump(to)?;
    rig.render(SECOND);
    let second = (rig.landed(jumped, to)? + EDGE as u64) as usize;
    let rest = sum(to as usize);
    report.check(
        "Play begins again, and a jump past the end of two tracks lands on its frame",
        all([
            check_identical(
                &rig.out[first..jumped as usize],
                &whole[..jumped as usize - first],
            ),
            check_identical(&rig.out[second..second + rest.len()], &rest),
            check_zero("late frames", late(&rig.control)),
        ]),
    );
    Ok(())
}

fn stop_and_play(report: &mut Report) -> Result<(), String> {
    let mut rig = Rig::new(noises(MOST_TRACKS, 0)?, 0)?;
    let edge = (EDGE + STEP) as u64;
    rig.render(SECOND);
    let start = rig.landed(0, 0)? + EDGE as u64;
    rig.control.stop()?;
    rig.render(SECOND);
    let stands = rig.reports.last().copied().ok_or("no reports")?;
    rig.control.play()?;
    let went = rig.now();
    rig.render(SECOND);
    let goes = rig.reports.iter().find(|report| report.frame >= went);
    report.check(
        "Stop falls silent in 5 ms, and Play goes on where it stood",
        all([
            rig.check_sum(start..SECOND, &[]),
            check_silent(&rig.out, (SECOND + edge) as usize..went as usize),
            check_same("place", &[goes.map(|report| report.at)], &[Some(stands.at)]),
            rig.check_sum(went + edge..rig.now(), &[]),
        ]),
    );
    rig.control.stop()?;
    rig.render(SECOND / 2);
    let (stood, to) = (rig.now(), 2_000 * SECOND + 3);
    rig.control.jump(to)?;
    rig.render(SECOND / 2);
    let quiet = check_silent(&rig.out, stood as usize..rig.out.len());
    let played = rig.now();
    rig.control.play()?;
    rig.render(SECOND);
    let landed = rig.landed(played, to)?;
    report.check(
        "a jump while it stands is silent, and Play begins there",
        all([
            quiet,
            check_zero("steps until it plays", (landed - played) / STEP as u64),
            rig.check_sum(landed + EDGE as u64..rig.now(), &[]),
        ]),
    );
    Ok(())
}

/// Numbers that look like chance and are the same each time.
struct Chance(u32);

impl Chance {
    fn below(&mut self, most: u64) -> u64 {
        self.0 = self.0.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        (u64::from(self.0) * most) >> 32
    }

    /// Anything a hand can do.
    fn order(&mut self, control: &mut Control) -> Result<(), String> {
        match self.below(8) {
            0 => control.stop(),
            1..=3 => control.play(),
            4 | 5 => control.jump(self.below(HOUR)),
            _ => {
                let track = self.below(MOST_TRACKS as u64) as usize;
                control.mute(track, self.below(2) == 0)
            }
        }
    }
}

/// Twenty seconds with a hand on every control and a disk that needs 4 ms for a read.
fn hands(report: &mut Report) -> Result<(), String> {
    let play = |tracks| {
        let mut rig = Rig::new(tracks, 4)?;
        let mut chance = Chance(36);
        while rig.now() < 20 * SECOND {
            chance.order(&mut rig.control)?;
            rig.render(BLOCK as u64 * chance.below(80));
        }
        for track in 0..MOST_TRACKS {
            rig.control.mute(track, false)?;
        }
        rig.control.play()?;
        rig.control.jump(1_000 * SECOND)?;
        rig.render(2 * SECOND);
        Ok::<_, String>(rig)
    };
    let rig = play(steady()?)?;
    let (step, at) = largest_step(&rig.out);
    let outcome = format!("the largest step is {step:.4}, at frame {at}; a click is {LEVEL:.4}");
    report.check(
        "twenty seconds of jumps, mutes, Stop and Play makes no click",
        if step < LEVEL / 2.0 {
            Ok(outcome)
        } else {
            Err(outcome)
        },
    );
    report.check(
        "it is never louder than all tracks together",
        if peak(&rig.out) <= MOST_TRACKS as f32 * LEVEL {
            Ok(String::new())
        } else {
            Err(format!("{}", peak(&rig.out)))
        },
    );
    let rig = play(noises(MOST_TRACKS, 0)?)?;
    let last = rig.landed(20 * SECOND, 1_000 * SECOND)?;
    report.check(
        "and after it all 24 are together",
        rig.check_sum(last + EDGE as u64..rig.now(), &[]),
    );
    Ok(())
}

fn block_sizes(report: &mut Report) -> Result<(), String> {
    let play = |sizes: &[usize]| {
        let mut rig = Rig::new(noises(MOST_TRACKS, 0)?, 8)?;
        let mut chance = Chance(63);
        for _ in 0..40 {
            chance.order(&mut rig.control)?;
            rig.render_in(4_096 * (1 + chance.below(4)), sizes, 4_096);
        }
        Ok::<_, String>(rig.out)
    };
    let whole = play(&[512])?;
    let others = [&[128][..], &[441], &[1, 300, 7, 64, 511, 63]];
    let checks = others.map(|sizes| check_identical(&play(sizes)?, &whole));
    report.check(
        "blocks of 128, 441, 512 and ragged sizes give the same",
        all(checks),
    );
    Ok(())
}

/// A file whose reads really take time.
struct Slow<B>(B);

impl<B: Source> Source for Slow<B> {
    fn len(&self) -> u64 {
        self.0.len()
    }

    fn read_exact_at(&mut self, offset: u64, buf: &mut [u8]) -> Result<(), DecodeError> {
        std::thread::sleep(Duration::from_millis(1));
        self.0.read_exact_at(offset, buf)
    }
}

/// The app's own thread, at the speed of a clock.
fn thread(report: &mut Report) -> Result<(), String> {
    let tracks = (0..MOST_TRACKS).map(|track| {
        let sound = move |frame| noise(track, frame);
        open(&name(track), Slow(Paper::new(RATE, HOUR, Box::new(sound))?))
    });
    let (renderer, mut control, feeding) = engine::offline(tracks.collect::<Result<_, _>>()?, 512)?;
    let worker = std::thread::spawn(move || {
        let mut said = Vec::new();
        feeding.run(|error| said.push(error));
        said
    });
    control.play()?;
    // The feeding is in the other thread, so this rig has a disk with nothing to do.
    let mut rig = Rig {
        renderer,
        control,
        disk: Disk {
            feeding: Feeding::new(Vec::<(String, _)>::new()),
            read: 0,
            hangs: 0..0,
            busy: None,
            clock: 0,
            said: Vec::new(),
        },
        out: Vec::new(),
        apart: 0,
        reports: Vec::new(),
    };
    let _: &Rig<Paper> = &rig;
    let start = Instant::now();
    let follow = |rig: &mut Rig<Paper>, seconds: u64| {
        let end = rig.now() + seconds * SECOND;
        while rig.now() < end {
            rig.render(BLOCK as u64);
            let due = Duration::from_secs_f64(rig.now() as f64 / SECOND as f64);
            std::thread::sleep(due.saturating_sub(start.elapsed()));
        }
    };
    follow(&mut rig, 1);
    let to = 3_000 * SECOND;
    rig.control.jump(to)?;
    follow(&mut rig, 1);
    let landed = rig.landed(SECOND, to)?;
    let missing = late(&rig.control);
    report.check(
        "24 tracks, fed by the app's thread while a clock runs",
        all([
            rig.check_sum(landed + EDGE as u64..rig.now(), &[]),
            check_zero("late frames", missing),
        ]),
    );
    drop(rig);
    let said = worker.join().map_err(|_| "the thread panicked")?;
    report.check(
        "the thread ends when the player is gone",
        check_same("errors", &said, &[]),
    );
    Ok(())
}

/// A true file of an hour. Only a few of its bytes were ever written, so it takes hardly any room.
fn real_file(report: &mut Report) -> Result<(), String> {
    let path = std::env::temp_dir().join(format!("tracks-from-disk-{}.wav", std::process::id()));
    let to = 3_590 * SECOND;
    let write = || {
        let header = WavStream::new(1, RATE, SampleFormat::I16).map_err(|e| e.to_string())?;
        let header = header.header_for(HOUR);
        let last: Vec<u8> = (to..to + SECOND)
            .flat_map(|frame| noise(0, frame).to_le_bytes())
            .collect();
        let front = header.as_bytes().len() as u64;
        let file = || {
            let mut file = std::fs::File::create(&path)?;
            file.write_all(header.as_bytes())?;
            file.set_len(front + 2 * HOUR)?;
            file.seek(SeekFrom::Start(front + 2 * to))?;
            file.write_all(&last)?;
            file.sync_all()
        };
        file().map_err(|e| e.to_string())
    };
    let play = || {
        write()?;
        let file = FsSource::open(&path).map_err(|e| e.to_string())?;
        let mut rig = Rig::new(vec![open("a file", file)?], 0)?;
        rig.render(SECOND);
        rig.control.jump(to)?;
        rig.render(SECOND / 2);
        let landed = rig.landed(SECOND, to)?;
        Ok::<_, String>(all([
            check_silent(&rig.out, 0..SECOND as usize),
            rig.check_sum(landed + EDGE as u64..rig.now(), &[]),
        ]))
    };
    let played = play();
    // Whatever happened, the file goes.
    let gone = std::fs::remove_file(&path);
    report.check(
        "a WAV file of an hour, played from its 3590th second",
        played?,
    );
    gone.map_err(|e| format!("{}: {e}", path.display()))
}

/// The song that comes with the app: 8 seconds from its tenth minute.
fn the_demo(report: &mut Report) -> Result<(), String> {
    let tracks = demo::tracks(demo::MINUTES)?;
    let tracks = tracks.into_iter().map(|(name, paper)| open(&name, paper));
    let mut rig = Rig::new(tracks.collect::<Result<_, _>>()?, 0)?;
    rig.render(SECOND);
    let to = 600 * SECOND;
    rig.control.jump(to)?;
    rig.render(9 * SECOND);
    let first = (rig.landed(SECOND, to)? + EDGE as u64) as usize;
    let part = &rig.out[first..first + 8 * SECOND as usize];
    let loud = format!("its peak is {:.2}", peak(part));
    report.check(
        "the demo is neither silent nor too loud",
        if (0.1..0.95).contains(&peak(part)) {
            Ok(loud)
        } else {
            Err(loud)
        },
    );
    report.check(
        "the demo has not changed",
        check_fingerprint(part, 0xc9d6_53ce_00ed_701e),
    );
    Ok(())
}

/// Forty seconds of everything in the callback.
fn allocations(report: &mut Report) -> Result<(), String> {
    let (mut renderer, mut control, mut feeding) = engine::offline(noises(MOST_TRACKS, 0)?, 512)?;
    let (mut chance, mut block) = (Chance(3), [0.0; 2 * BLOCK]);
    let (mut asked, mut unheard) = (0u64, 0u64);
    control.play()?;
    let watch = AllocWatch::start();
    for n in 0..40 * SECOND / BLOCK as u64 {
        if n % 40 == 0 {
            chance.order(&mut control)?;
            asked += 1;
        }
        feeding.catch_up()?;
        as_callback(|| renderer.render(&mut block));
        while let Some(report) = control.report() {
            unheard += u64::from(!report.plays);
        }
    }
    let seen = watch.check_none();
    report.check(
        format!("40 seconds, {asked} orders: neither the callback nor the reading allocates"),
        seen,
    );
    report.check(
        "every report was read",
        check_zero("unread", control.unread())
            .map(|text| format!("{text}; it stood {unheard} times")),
    );
    Ok(())
}

fn refusals(report: &mut Report) -> Result<(), String> {
    let paper = |rate, frames| Paper::new(rate, frames, Box::new(|_| 0));
    let refused = |what: &str, seen: Result<(), String>, why: &str| match seen {
        Err(text) if text.contains(why) => Ok(text),
        Err(text) => Err(format!("{what}: {text}")),
        Ok(()) => Err(format!("{what} was taken")),
    };
    let player = |tracks| engine::offline::<Paper>(tracks, 512).map(|_| ());
    let mixed = vec![
        open("one", paper(48_000, 10)?)?,
        open("two", paper(44_100, 10)?)?,
    ];
    let mut many = noises(MOST_TRACKS, 0)?;
    many.extend(noises(1, 0)?);
    let mut rig = Rig::new(noises(1, 0)?, 0)?;
    let text = scriptorium_codec::SliceSource(b"this is no sound");
    let checks = [
        refused("two rates", player(mixed), "must be alike"),
        refused("25 tracks", player(many), "at most 24"),
        refused("no tracks", player(Vec::new()), "no tracks"),
        refused(
            "an empty song",
            player(vec![open("none", paper(48_000, 0)?)?]),
            "no sound",
        ),
        refused("a text", open("notes.txt", text).map(|_| ()), "notes.txt"),
        refused(
            "a low rate",
            open("low", paper(4_000, 10)?).map(|_| ()),
            "8000 to",
        ),
        refused("a jump past the end", rig.control.jump(HOUR), "over after"),
        refused("track 2 of 1", rig.control.mute(1, true), "1 tracks"),
    ];
    let count = checks.len();
    let mut outcome = Ok(format!("{count} of them, each with its reason"));
    for check in checks {
        if let Err(error) = check {
            outcome = Err(error);
        }
    }
    report.check("what cannot be played is refused", outcome);
    Ok(())
}
