//! The self-test: the engine run with no audio device, and proof from the sound alone of when things were heard.
//!
//! Nothing here asks the engine what it did. Each scenario renders, and reads the samples.
//!
//! 1. **The notes.** The voice gives exactly nought until a note begins, so the frame a note began on can be read off
//!    the samples. With a tempo line of ramps and jumps, every note of two rounds begins on the frame that
//!    `orrery-time`'s map gives its tick. The deliberate break begins each note at the next edge of a block of 64
//!    frames, as an engine does that looks at its notes once a block.
//! 2. **The loop's pitch.** The loop is a sine of 440 Hz. While the tempo goes from 76 to 139 beats a minute and
//!    jumps back to 88, every tenth of a second of the output is at 440 Hz. The deliberate break plays the sine as a
//!    tape does, faster and therefore higher.
//! 3. **The loop's place.** The loop is a click on every sixteenth. Every click is heard within [`NEAR_MS`]
//!    milliseconds of the frame the map gives its sixteenth, at the end of a round as at its beginning. The
//!    deliberate break plays the clicks at the loop's own tempo.
//! 4. **The block has no say:** blocks of 1, 128, 1024 and of mixed sizes give the same samples, to the bit.

use aethergate::Offline;
use blueprint_testkit::{
    AllocWatch, Outcome, Report, as_callback, check_ceiling, check_fingerprint, check_identical,
    check_noticed, check_same, check_silent, deinterleave, peak,
};
use cantrips_synth::Noise;
use orrery_time::TempoMap;
use scriptorium_codec::{SampleFormat, encode_wav};

use crate::engine::{self, Control};
use crate::loops::Loop;
use crate::song::{BEAT, BEATS, LENGTH, Note, NoteId, Song, Tempo, Ticks};

const RATE: u32 = 48_000;
const BLOCK: usize = 256;
/// How near a click of the loop must be to its frame, in milliseconds. `cantrips`' stretch lays an attack within 4 ms of
/// its time, and after a jump of the tempo it takes a new speed in within 35 ms.
const NEAR_MS: f64 = 6.0;
/// How near the sine must stay to its pitch: half a percent, which is a twelfth of a semitone.
const PITCH: f64 = 0.005;
/// Sixteenths in the song.
const SIXTEENTHS: u64 = 128;
/// Three and a half bars: the part of [`line`] with a ramp over the whole range and a jump.
const HALF: Ticks = 14 * BEAT;
/// What the first two seconds of the notes and the loop it comes with must add up to under [`line`], left and right. The engine uses `+ − × ÷`,
/// the square root and `cantrips`' own functions alone, so every system should give this number. Seen on one so far.
const FINGERPRINT: u64 = 0xa906_14bc_b9f7_33d1;

type Scenario = fn(&mut Report) -> Result<(), String>;

/// Run every scenario and return the report.
pub fn run() -> Report {
    let scenarios: [(&str, Scenario); 9] = [
        ("the notes", the_notes),
        ("the loop's pitch", the_pitch),
        ("the loop's place", the_place),
        ("a new line while it plays", a_new_line),
        ("a loop from a file", a_file),
        ("stop and play", stop_and_play),
        ("the levels", the_levels),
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

/// The engine with no device, and everything it rendered.
struct Rig {
    renderer: Offline,
    control: Control,
    /// The output, left and right in turn.
    sound: Vec<f32>,
    /// The sizes of the blocks, in turn.
    sizes: Vec<usize>,
    /// The control side is awake for every block with this number.
    wake: usize,
    blocks: usize,
}

impl Rig {
    fn new(song: &Song) -> Result<Rig, String> {
        Rig::with(song, RATE, &[BLOCK], 1)
    }

    fn with(song: &Song, rate: u32, sizes: &[usize], wake: usize) -> Result<Rig, String> {
        let (renderer, mut control) = engine::offline(rate, BLOCK as u32)?;
        control.apply(song)?;
        Ok(Rig {
            renderer,
            control,
            sound: Vec::new(),
            sizes: sizes.to_vec(),
            wake,
            blocks: 0,
        })
    }

    fn frames(&self) -> u64 {
        self.sound.len() as u64 / 2
    }

    /// Render up to an output frame, exactly: the last block is as short as it must be.
    fn render_to(&mut self, frame: u64) -> Result<(), String> {
        while self.frames() < frame {
            let size = self.sizes[self.blocks % self.sizes.len()];
            let size = size.min((frame - self.frames()) as usize);
            if self.blocks.is_multiple_of(self.wake) {
                self.control.pump()?;
            }
            self.blocks += 1;
            let from = self.sound.len();
            self.sound.resize(from + 2 * size, 0.0);
            self.renderer.render(&mut self.sound[from..]);
        }
        Ok(())
    }

    /// Only the notes or only the loop, and Play once that is so. Returns the frame the song begins on.
    fn play_one(&mut self, notes: bool) -> Result<u64, String> {
        let levels = if notes { (1.0, 0.0) } else { (0.0, 1.0) };
        self.control.set_levels(levels.0, levels.1)?;
        self.render_to(self.frames() + u64::from(RATE) / 10)?;
        self.control.play(0)
    }

    fn left(&self) -> Vec<f32> {
        self.sound.iter().step_by(2).copied().collect()
    }

    /// Nothing went wrong on the audio side, and every sample is a number under the ceiling.
    fn check_sound(&self) -> Outcome {
        let stats = self.control.stats();
        if stats.trouble != 0 {
            return Err(format!("{stats:?}"));
        }
        check_ceiling(&self.sound, 1.0)
    }
}

/// A tempo line with everything in it: a ramp over nearly the whole range in two bars, a jump down, a steady bar,
/// another ramp, and the jump back at the end of the round. Its first three and a half bars have a ramp and a jump.
fn line() -> Song {
    let bar = BEATS * BEAT;
    let line = [
        Tempo::new(0, 76.0, true),
        Tempo::new(2 * bar, 139.0, false),
        Tempo::new(3 * bar, 88.0, false),
        Tempo::new(4 * bar, 88.0, true),
        Tempo::new(6 * bar, 132.0, false),
    ];
    Song::new(&line).expect("a line that can be")
}

/// A short note on every beat. Every second one lies a third of a beat and a tick later, between two frames.
fn sparse() -> Vec<Note> {
    (0..32)
        .map(|n| {
            let late = Ticks::from(n % 2) * (BEAT / 3 + 1);
            let start = Ticks::from(n) * BEAT + late;
            Note::new(NoteId(n), start, BEAT / 8, 45 + (n % 12) as u8, u16::MAX)
        })
        .collect()
}

fn frames_of(rate: u32, bpm: f64, beats: u32) -> usize {
    (f64::from(beats) * 60.0 / bpm * f64::from(rate)).round() as usize
}

/// A loop with a short burst of noise on every sixteenth.
fn clicks(rate: u32, bpm: f64, beats: u32) -> Result<Loop, String> {
    let frames = frames_of(rate, bpm, beats);
    let mut samples = vec![0.0f32; frames];
    let mut noise = Noise::new(5);
    let hits = 4 * beats as usize;
    for hit in 0..hits {
        let mut level = 0.8f32;
        for n in 0..rate as usize / 50 {
            samples[(hit * frames / hits + n) % frames] += level * noise.tick();
            level *= 1.0 - 1.0 / (0.004 * rate as f32);
        }
    }
    Loop::new(rate, vec![samples])
}

/// A loop that is one tone. Its length is a whole number of the tone's rounds, so the loop's end meets its beginning.
fn sine(rate: u32, bpm: f64, beats: u32, hz: f64) -> Result<Loop, String> {
    let turn = std::f64::consts::TAU * hz / f64::from(rate);
    let samples = (0..frames_of(rate, bpm, beats))
        .map(|n| (0.5 * (turn * n as f64).sin()) as f32)
        .collect();
    Loop::new(rate, vec![samples])
}

/// The frames on which sound begins after exact silence.
fn beginnings(x: &[f32]) -> Vec<u64> {
    (1..x.len())
        .filter(|&i| x[i] != 0.0 && x[i - 1] == 0.0)
        .map(|i| i as u64)
        .collect()
}

/// The frames on which it gets loud after 40 ms that were not.
fn hits(x: &[f32], rate: u32) -> Vec<u64> {
    let loud = 0.3 * peak(x);
    let mut last = None::<usize>;
    let mut found = Vec::new();
    for (i, sample) in x.iter().enumerate() {
        if sample.abs() > loud {
            if last.is_none_or(|last| i - last > rate as usize / 25) {
                found.push(i as u64);
            }
            last = Some(i);
        }
    }
    found
}

/// The pitch of each tenth of a second, from where the signal goes up through nought.
fn pitches(x: &[f32], rate: u32) -> Vec<f64> {
    x.chunks_exact(rate as usize / 10)
        .map(|window| {
            let ups: Vec<f64> = (1..window.len())
                .filter(|&i| window[i - 1] < 0.0 && window[i] >= 0.0)
                .map(|i| i as f64 - f64::from(window[i]) / f64::from(window[i] - window[i - 1]))
                .collect();
            match (ups.first(), ups.last()) {
                (Some(first), Some(last)) if last > first => {
                    (ups.len() - 1) as f64 * f64::from(rate) / (last - first)
                }
                _ => 0.0,
            }
        })
        .collect()
}

/// The frame of each note up to tick `until`, which may lie in a later round, as the map says, counted from the frame
/// the song began on. The voice's first sample is nought, as a saw's is, so the first sample that is not nought is the
/// next one.
fn note_frames(song: &Song, map: &TempoMap, begun: u64, until: Ticks) -> Vec<u64> {
    let round = map.frame_at(LENGTH);
    let mut starts: Vec<Ticks> = song.notes().iter().map(|note| note.start).collect();
    starts.sort_unstable();
    (0..=until / LENGTH)
        .flat_map(|n| starts.iter().map(move |start| (n, *start)))
        .filter(|(n, start)| n * LENGTH + start < until)
        .map(|(n, start)| begun + n as u64 * round + map.frame_at(start) + 1)
        .collect()
}

fn the_notes(report: &mut Report) -> Result<(), String> {
    let song = line().with_notes(sparse());
    let map = song.tempo_map(RATE)?;
    let mut rig = Rig::new(&song)?;
    let begun = rig.play_one(true)?;
    // The eight bars and the first bar again: so the round's end is in it.
    let until = LENGTH + BEATS * BEAT;
    rig.render_to(begun + map.frame_at(LENGTH) + map.frame_at(BEATS * BEAT))?;
    let heard = beginnings(&rig.left());
    let due = note_frames(&song, &map, begun, until);
    report.check(
        "the notes: each begins on the frame the tempo map gives its tick, over ramps, jumps and the round's end",
        check_same("the frames", &heard, &due),
    );
    let late: Vec<u64> = heard
        .iter()
        .map(|frame| frame.next_multiple_of(64))
        .collect();
    report.check(
        "the notes: begun at the next edge of a block of 64 frames, it is noticed (deliberate break)",
        check_noticed(check_same("the frames", &late, &due)),
    );
    report.check("the notes: and the sound is whole", rig.check_sound());

    // Play from the middle of a note. The sequencer says that the note sounds there, and the voice does not begin it
    // again: the first sound is the next note, on its frame.
    let mut rig = Rig::new(&song)?;
    rig.control.set_levels(1.0, 0.0)?;
    rig.render_to(u64::from(RATE) / 10)?;
    let from = 4 * BEAT + BEAT / 16;
    let begun = rig.control.play(from)?;
    rig.render_to(begun + u64::from(RATE))?;
    let next = song
        .notes()
        .iter()
        .map(|note| note.start)
        .find(|start| *start > from);
    let due = next.map(|start| begun + map.frame_at(start) - map.frame_at(from) + 1);
    report.check(
        "the notes: Play from the middle of a note does not begin the note again, and the next one is on its frame",
        check_same("the first sound", &[beginnings(&rig.left()).first().copied()], &[due]),
    );

    // Two notes that overlap: the second begins a beat before the first ends. The voice plays one note at a time, and
    // the end of the first is not the end of the second.
    let two = vec![
        Note::new(NoteId(0), 0, 2 * BEAT, 45, u16::MAX),
        Note::new(NoteId(1), BEAT, 2 * BEAT, 52, u16::MAX),
    ];
    let mut rig = Rig::new(&Song::steady(120.0)?.with_notes(two))?;
    rig.control.set_levels(1.0, 0.0)?;
    let begun = rig.control.play(0)?;
    rig.render_to(begun + 2 * u64::from(RATE))?;
    let second = begun as usize + RATE as usize;
    let held = peak(&rig.left()[second + RATE as usize / 5..second + 2 * RATE as usize / 5]);
    report.check(
        "the notes: the end of a note does not end the note that took over from it",
        if held > 0.05 {
            Ok(format!("a peak of {held:.3} after the first note's end"))
        } else {
            Err(format!("a peak of {held}"))
        },
    );
    Ok(())
}

fn check_pitch(x: &[f32], hz: f64) -> Outcome {
    let found = pitches(x, RATE);
    let (low, high) = found.iter().fold((f64::MAX, 0.0f64), |(low, high), hz| {
        (low.min(*hz), high.max(*hz))
    });
    let text = format!(
        "{low:.2} to {high:.2} Hz in {} tenths of a second",
        found.len()
    );
    if found.len() > 60 && low >= hz * (1.0 - PITCH) && high <= hz * (1.0 + PITCH) {
        Ok(text)
    } else {
        Err(text)
    }
}

fn the_pitch(report: &mut Report) -> Result<(), String> {
    const HZ: f64 = 440.0;
    let song = line();
    let map = song.tempo_map(RATE)?;
    let mut rig = Rig::new(&song)?;
    rig.control.set_loop(sine(RATE, 100.0, 4, HZ)?)?;
    let begun = rig.play_one(false)?;
    rig.render_to(begun + map.frame_at(HALF))?;
    let left = rig.left();
    report.check(
        "the loop's pitch: a sine of 440 Hz stays at 440 Hz while the tempo goes from 76 to 139 and jumps to 88",
        check_pitch(&left[begun as usize..], HZ),
    );
    // A tape: as much faster as the tempo is, and as much higher.
    let mut turn = 0.0f64;
    let tape: Vec<f32> = (0..left.len() as u64 - begun)
        .map(|frame| {
            let bpm = f64::from(map.milli_bpm_at(map.tick_at_or_after(frame) % LENGTH)) / 1000.0;
            turn += std::f64::consts::TAU * HZ / f64::from(RATE) * bpm / 100.0;
            (0.5 * turn.sin()) as f32
        })
        .collect();
    report.check(
        "the loop's pitch: played as a tape plays it, faster and higher, it is noticed (deliberate break)",
        check_noticed(check_pitch(&tape, HZ)),
    );
    let level = peak(&left[(begun + u64::from(RATE)) as usize..]);
    report.check(
        "the loop's pitch: and it is as loud as it was",
        if (0.45..0.55).contains(&level) {
            Ok(format!("a peak of {level:.3} for 0.5"))
        } else {
            Err(format!("a peak of {level:.3} for 0.5"))
        },
    );
    report.check(
        "the loop's pitch: and the sound is whole",
        rig.check_sound(),
    );
    Ok(())
}

/// Every click of the first `sixteenths` sixteenths was heard, each near its frame.
fn check_place(heard: &[u64], map: &TempoMap, begun: u64, sixteenths: u64) -> Outcome {
    let round = map.frame_at(LENGTH);
    let due: Vec<u64> = (0..sixteenths)
        .map(|n| {
            let tick = (n % SIXTEENTHS) as Ticks * (BEAT / 4);
            begun + n / SIXTEENTHS * round + map.frame_at(tick)
        })
        .collect();
    if heard.len() != due.len() {
        return Err(format!(
            "{} clicks were heard of {}",
            heard.len(),
            due.len()
        ));
    }
    let ms = |n: usize| (heard[n] as f64 - due[n] as f64) * 1000.0 / f64::from(RATE);
    let worst = |from: usize| (from..due.len()).map(|n| ms(n).abs()).fold(0.0, f64::max);
    // Above nought the clicks are late on the whole.
    let mean = (0..due.len()).map(ms).sum::<f64>() / due.len() as f64;
    let text = format!(
        "{} clicks, at most {:.2} ms from their frames and {:.2} ms in the last bar; on the whole {:.2} ms {}",
        due.len(),
        worst(0),
        worst(due.len().saturating_sub(16)),
        mean.abs(),
        if mean < 0.0 { "early" } else { "late" }
    );
    if worst(0) <= NEAR_MS {
        Ok(text)
    } else {
        Err(text)
    }
}

fn the_place(report: &mut Report) -> Result<(), String> {
    let song = line();
    let map = song.tempo_map(RATE)?;
    // A loop near the middle of the tempos for a round and a bar, and one near each end for three and a half bars.
    let (long, short) = (SIXTEENTHS + 16, (HALF / (BEAT / 4)) as u64);
    for (bpm, beats, sixteenths) in [(100.0, 4, long), (137.0, 8, short), (71.0, 2, short)] {
        let mut rig = Rig::new(&song)?;
        rig.control.set_loop(clicks(RATE, bpm, beats)?)?;
        let begun = rig.play_one(false)?;
        // Up to just before the next click.
        let end = sixteenths / SIXTEENTHS * map.frame_at(LENGTH)
            + map.frame_at((sixteenths % SIXTEENTHS) as Ticks * (BEAT / 4));
        rig.render_to(begun + end - u64::from(RATE) / 20)?;
        let heard = hits(&rig.left(), RATE);
        report.check(
            format!("the loop's place: clicks recorded at {bpm} are heard where the tempo line puts them"),
            check_place(&heard, &map, begun, sixteenths),
        );
        let stats = rig.control.stats();
        report.check(
            format!("the loop's place: at {bpm} the recording never had to jump to its place"),
            if stats.jumps == 0 {
                Ok(format!("{stats:?}"))
            } else {
                Err(format!("{stats:?}"))
            },
        );
        if bpm == 100.0 {
            let own = frames_of(RATE, bpm, 1) as u64 / 4;
            let plain: Vec<u64> = (0..heard.len() as u64).map(|n| begun + n * own).collect();
            report.check(
                "the loop's place: played at its own tempo, it is noticed (deliberate break)",
                check_noticed(check_place(&plain, &map, begun, sixteenths)),
            );
        }
        report.check(
            format!("the loop's place: at {bpm} the sound is whole"),
            rig.check_sound(),
        );
    }
    Ok(())
}

fn a_new_line(report: &mut Report) -> Result<(), String> {
    let old = Song::steady(100.0)?.with_notes(sparse());
    let new = line().with_notes(sparse());
    let (old_map, new_map) = (old.tempo_map(RATE)?, new.tempo_map(RATE)?);
    let mut rig = Rig::new(&old)?;
    let begun = rig.play_one(true)?;
    rig.render_to(begun + 5 * u64::from(RATE) / 2)?;
    let changed = rig.control.apply(&new)?;
    let tick = rig.control.tick_at(changed).ok_or("it does not play")?;
    rig.render_to(changed + new_map.frame_at(LENGTH) - new_map.frame_at(tick))?;
    let heard = beginnings(&rig.left());
    let before: Vec<u64> = note_frames(&old, &old_map, begun, LENGTH)
        .into_iter()
        .filter(|frame| *frame <= changed)
        .collect();
    report.check(
        "a new line while it plays: up to the change the notes are where the old line put them",
        check_same(
            "the frames",
            &heard[..before.len().min(heard.len())],
            &before,
        ),
    );
    // From the change on, the new map counts from the tick that was played then. A tick is a frame and a half long
    // at these tempos, and the playhead is told in whole ticks, so this is good to two frames.
    let after: Vec<u64> = new
        .notes()
        .iter()
        .filter(|note| note.start > tick)
        .map(|note| changed + new_map.frame_at(note.start) - new_map.frame_at(tick) + 1)
        .collect();
    let rest = &heard[before.len().min(heard.len())..];
    let off = rest
        .iter()
        .zip(&after)
        .map(|(heard, due)| heard.abs_diff(*due))
        .max()
        .unwrap_or(u64::MAX);
    let text = format!(
        "{} notes before the change and {} after, at most {off} frames from where the new line puts them",
        before.len(),
        rest.len()
    );
    report.check(
        "a new line while it plays: from the change on they are where the new line puts them, from the same place in the bars",
        if rest.len() == after.len() && !after.is_empty() && off <= 2 { Ok(text) } else { Err(text) },
    );
    report.check(
        "a new line while it plays: and the sound is whole",
        rig.check_sound(),
    );

    // The loop: from the slowest tempo to the fastest at once. It is at its place again within a second.
    let mut rig = Rig::new(&Song::steady(70.0)?)?;
    rig.control.set_loop(clicks(RATE, 100.0, 4)?)?;
    let begun = rig.play_one(false)?;
    rig.render_to(begun + 2 * u64::from(RATE))?;
    let changed = rig.control.apply(&Song::steady(140.0)?)?;
    rig.render_to(changed + u64::from(RATE))?;
    let stats = rig.control.stats();
    report.check(
        "a new line while it plays: the loop is at its place again a second after the tempo doubled",
        if stats.off_ms.abs() < 2.0 && stats.trouble == 0 { Ok(format!("{stats:?}")) } else { Err(format!("{stats:?}")) },
    );
    Ok(())
}

fn a_file(report: &mut Report) -> Result<(), String> {
    const RATE: u32 = 44_100;
    let made = clicks(RATE, 120.0, 2)?;
    let side = &made.samples()[0];
    let quiet: Vec<f32> = side.iter().map(|x| 0.5 * x).collect();
    let bytes =
        encode_wav(&[side.clone(), quiet], RATE, SampleFormat::I24).map_err(|e| e.to_string())?;
    let read = Loop::read(&bytes)?;
    let about = (read.rate(), read.len(), read.beats(), read.samples().len());
    report.check(
        "a loop from a file: a WAV file is read with its rate, its length, its beats and both channels",
        check_same("what was read", &[about], &[(RATE, 44_100, 2, 2)]),
    );
    // Two engines play the same song. One is given the file after a second.
    let song = Song::steady(96.0)?;
    let mut plain = Rig::with(&song, RATE, &[BLOCK], 1)?;
    let mut given = Rig::with(&song, RATE, &[BLOCK], 1)?;
    let begun = plain.play_one(false)?;
    given.play_one(false)?;
    plain.render_to(begun + 2 * u64::from(RATE))?;
    given.render_to(begun + u64::from(RATE))?;
    let at = given.control.set_loop(read.clone())?;
    given.render_to(begun + 2 * u64::from(RATE))?;
    let differs = plain
        .sound
        .iter()
        .zip(&given.sound)
        .position(|(a, b)| a != b);
    let first = differs.map(|sample| sample as u64 / 2);
    let sides = deinterleave(&given.sound[2 * at as usize..], 2);
    let text = format!(
        "due from frame {at}, heard from {first:?}; left {:.3} and right {:.3}",
        peak(&sides[0]),
        peak(&sides[1])
    );
    report.check(
        "a loop from a file: it is heard from the frame it was due on and not before, and its right side is the quieter one",
        if first.is_some_and(|first| (at..at + 64).contains(&first)) && peak(&sides[1]) < 0.6 * peak(&sides[0]) { Ok(text) } else { Err(text) },
    );
    report.check(
        "a loop from a file: and the sound is whole",
        given.check_sound(),
    );
    let mut other = Rig::new(&song)?;
    let refused = other.control.set_loop(read).err().unwrap_or_default();
    report.check(
        "a loop from a file: an engine at another sample rate refuses it in words",
        check_same(
            "the refusal",
            &[refused.as_str()],
            &["the loop is at 44100 Hz and the device at 48000 Hz"],
        ),
    );
    Ok(())
}

fn stop_and_play(report: &mut Report) -> Result<(), String> {
    let song = line().with_notes(sparse());
    let map = song.tempo_map(RATE)?;
    let mut rig = Rig::new(&song)?;
    let outside = [rig.control.play(LENGTH), rig.control.play(-1)];
    report.check(
        "stop and play: it does not play from a place outside the song",
        check_same(
            "the answers",
            &outside,
            &[
                Err("it does not play from there".into()),
                Err("it does not play from there".into()),
            ],
        ),
    );
    rig.control.set_loop(clicks(RATE, 100.0, 4)?)?;
    rig.render_to(u64::from(RATE) / 10)?;
    let begun = rig.control.play(0)?;
    rig.render_to(begun + u64::from(RATE))?;
    let stopped = rig.control.stop()?;
    // The loop fades in 5 ms and the note in 50.
    let silent = stopped + u64::from(RATE) / 4;
    rig.render_to(silent + u64::from(RATE))?;
    report.check(
        "stop and play: a quarter of a second after Stop it is silent, and stays so",
        check_silent(&rig.left(), silent as usize..rig.frames() as usize),
    );
    // From the fifth bar. A note and a click lie on its first beat.
    let from = 4 * BEATS * BEAT;
    let again = rig.control.play(from)?;
    rig.render_to(again + u64::from(RATE))?;
    let left = rig.left();
    let first = beginnings(&left[silent as usize..])
        .first()
        .map(|frame| silent + frame);
    let next = map.frame_at(from + BEAT / 4) - map.frame_at(from);
    let click = hits(&left[again as usize..], RATE);
    let text = format!(
        "Play from frame {again}: sound from {first:?}, clicks {:?} frames later, the second due after {next}",
        &click[..click.len().min(2)]
    );
    let near =
        |heard: u64, due: u64| heard.abs_diff(due) as f64 * 1000.0 / f64::from(RATE) <= NEAR_MS;
    report.check(
        "stop and play: Play from the fifth bar begins on its frame, with the bar's first click and the next one in time",
        if first == Some(again) && click.len() > 2 && near(click[0], 0) && near(click[1], next) { Ok(text) } else { Err(text) },
    );
    report.check("stop and play: and the sound is whole", rig.check_sound());

    // One note as long as the song, and Stop in the middle of it.
    let long = vec![Note::new(NoteId(0), 0, LENGTH, 45, u16::MAX)];
    let mut rig = Rig::new(&line().with_notes(long))?;
    rig.control.set_levels(1.0, 0.0)?;
    let begun = rig.control.play(0)?;
    rig.render_to(begun + u64::from(RATE))?;
    let stopped = rig.control.stop()?;
    let silent = stopped + u64::from(RATE) / 4;
    rig.render_to(silent + u64::from(RATE))?;
    let sounding = peak(&rig.left()[..stopped as usize]) > 0.1;
    report.check(
        "stop and play: Stop in the middle of a long note lets the note go",
        if sounding {
            check_silent(&rig.left(), silent as usize..rig.frames() as usize)
        } else {
            Err("no note".into())
        },
    );
    Ok(())
}

/// One second of the notes alone at a level, from Play.
fn at_level(notes: f32) -> Result<Vec<f32>, String> {
    let mut rig = Rig::new(&Song::demo())?;
    rig.control.set_levels(notes, 0.0)?;
    rig.render_to(u64::from(RATE) / 10)?;
    let begun = rig.control.play(0)?;
    rig.render_to(begun + u64::from(RATE))?;
    Ok(rig.sound)
}

fn the_levels(report: &mut Report) -> Result<(), String> {
    let mut rig = Rig::new(&Song::demo())?;
    let refused = [
        rig.control.set_levels(f32::NAN, 1.0),
        rig.control.set_levels(1.0, f32::NAN),
    ];
    report.check(
        "the levels: one that is not a number is refused in words",
        check_same(
            "the answers",
            &refused,
            &[
                Err("that is not a number".into()),
                Err("that is not a number".into()),
            ],
        ),
    );
    // A gain goes from 0 to 2. Beyond that it is the range's end: the same samples.
    let (most, beyond, least, below) = (
        at_level(2.0)?,
        at_level(50.0)?,
        at_level(0.0)?,
        at_level(-3.0)?,
    );
    report.check(
        "the levels: a gain above 2 is 2, to the bit",
        check_identical(&beyond, &most),
    );
    report.check(
        "the levels: and one below nought is nought, which is silence",
        check_identical(&below, &least).and(check_silent(&least, 0..least.len())),
    );
    report.check(
        "the levels: and at 2 the notes are heard, under the ceiling",
        if peak(&most) > 0.2 {
            check_ceiling(&most, 1.0)
        } else {
            Err(format!("a peak of {}", peak(&most)))
        },
    );
    Ok(())
}

/// Everything at once: the song it comes with, the loop turned off and on again, another line, another loop, Stop,
/// and Play from a bar. The moments are odd numbers of frames, inside a block of any size.
fn performance(sizes: &[usize], wake: usize) -> Result<Vec<f32>, String> {
    let tenth = u64::from(RATE) / 10 + 7;
    let mut rig = Rig::with(&Song::demo(), RATE, sizes, wake)?;
    rig.control.play(0)?;
    rig.render_to(3 * tenth)?;
    rig.control.set_levels(0.7, 0.0)?;
    rig.render_to(5 * tenth)?;
    rig.control.set_levels(0.7, 0.9)?;
    rig.render_to(7 * tenth)?;
    rig.control.apply(&line())?;
    rig.render_to(10 * tenth)?;
    rig.control.set_loop(clicks(RATE, 120.0, 2)?)?;
    rig.render_to(15 * tenth)?;
    rig.control.stop()?;
    rig.render_to(17 * tenth)?;
    rig.control.play(3 * BEATS * BEAT)?;
    rig.render_to(24 * tenth)?;
    rig.check_sound()?;
    Ok(rig.sound)
}

fn block_sizes(report: &mut Report) -> Result<(), String> {
    let even = performance(&[BLOCK], 1)?;
    let sizes = [
        ("1", &[1][..]),
        ("128", &[128][..]),
        ("mixed sizes", &[1, 7, 255, 256, 31, 64][..]),
        // Four times what the engine was promised: it renders such a call in pieces.
        ("1024", &[1024][..]),
    ];
    for (label, sizes) in sizes {
        report.check(
            format!("block sizes: {label} gives the same sound as 256, to the bit"),
            check_identical(&performance(sizes, 1)?, &even),
        );
    }
    report.check(
        "block sizes: and it is sound",
        if peak(&even) > 0.2 {
            Ok(format!("a peak of {:.3}", peak(&even)))
        } else {
            Err("nothing to compare".into())
        },
    );
    // A device asks for blocks of its own size, and the control side wakes when the system lets it. Here: blocks of
    // 128 frames, and a control side that is awake for every eighth of them, which is every 21 ms.
    report.check(
        "as a device calls it: blocks of 128 and a control side awake every 21 ms give the same sound, to the bit",
        check_identical(&performance(&[128], 8)?, &even),
    );
    Ok(())
}

/// Once it plays, nothing allocates: not the callback, and not the control side unless something is changed.
fn allocations(report: &mut Report) -> Result<(), String> {
    let (mut renderer, mut control) = engine::offline(RATE, BLOCK as u32)?;
    control.apply(&line())?;
    control.play(0)?;
    let mut block = vec![0.0f32; 2 * BLOCK];
    let mut sound = Vec::new();
    let mut run = |control: &mut Control, blocks: usize, keep: bool| -> Result<(), String> {
        for _ in 0..blocks {
            control.pump()?;
            // As the callback: memory that is asked for or freed in it ends the program.
            as_callback(|| renderer.render(&mut block));
            if keep {
                sound.extend_from_slice(&block);
            }
        }
        Ok(())
    };
    // Two seconds are kept for the fingerprint below. The rest only plays.
    run(&mut control, 375, true)?;
    // Two loops, one after the other. The audio side lets go of the first when it takes the second, and frees
    // nothing: the control side keeps a handle of each.
    control.set_loop(clicks(RATE, 100.0, 4)?)?;
    run(&mut control, 40, false)?;
    control.set_loop(clicks(RATE, 120.0, 2)?)?;
    run(&mut control, 40, false)?;
    let watch = AllocWatch::start();
    run(&mut control, 1_045, false)?;
    let outcome = watch.check_none();
    report.check(
        "allocations: none in 5.6 s of the notes and the loop, over a ramp and a jump of the tempo, and nothing is freed when a loop takes another's place",
        outcome,
    );
    let stats = control.stats();
    report.check(
        "allocations: and it was playing",
        if stats.frames == 1_500 * BLOCK as u64 && stats.trouble == 0 && peak(&sound) > 0.2 {
            Ok(format!("{} frames", stats.frames))
        } else {
            Err(format!("{stats:?}"))
        },
    );
    report.check(
        "every system: the first two seconds are the same numbers as on the system this was written on",
        check_fingerprint(&sound, FINGERPRINT),
    );
    Ok(())
}
