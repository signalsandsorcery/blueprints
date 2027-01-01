//! The self-test: the plug is pulled everywhere, and what is left is looked at.
//!
//! 1. **Every step, on a simulated disk.** A session of taps, Undo and saves is cut at every single step, and what the disk
//!    had not yet written for good is lost in every way. Each time the folder must open with edits that the user made, in
//!    their order, with none missing that was called safe.
//! 2. **A real program, on the real disk.** This program starts itself a second time, lets it save, and kills it in the
//!    middle.
//! 3. **A full disk.** The save fails, the program goes on, and once there is room nothing is missing.
//! 4. **The sound.** It is, bit for bit, the same with a save under way and without one, and before and after the plug.

use std::cell::RefCell;
use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use aethergate::Offline;
use blueprint_testkit::{
    AllocWatch, Outcome, Report, as_callback, check_identical, check_noticed, check_same,
    first_sound, largest_step, peak,
};
use tapestry_store::io::RealIo;
use tapestry_store::sim::{CheckReport, CrashPolicy, Fault, SimIo, check_every_crash};
use tapestry_store::{Access, FilePath, LogName, Seq, Store, VolumePolicy};

use crate::keep::{Book, Found, Keeper, options};
use crate::play::{self, Desk};
use crate::plug::{Plug, Plugged};
use crate::tune::{Edit, STEPS, Sketch, Tune};

const RATE: u32 = 48_000;
const BLOCK: usize = 256;

type Scenario = fn(&mut Report) -> Result<(), String>;

/// Run every scenario and return the report.
pub fn run() -> Report {
    if let Some(folder) = std::env::var_os(VICTIM) {
        victim(Path::new(&folder));
    }
    let scenarios: [(&str, Scenario); 6] = [
        ("every step", every_step),
        ("a killed program", killed_program),
        ("a full disk", full_disk),
        ("the beat", beat),
        ("a tap", tap),
        ("sound and saving", sound_and_saving),
    ];
    let mut report = Report::new();
    for (name, scenario) in scenarios {
        match scenario(&mut report) {
            Ok(()) => {}
            Err(error) if refused_disk(cfg!(target_os = "linux"), &error) => {
                report.note(format!("{name}: NOT TRIED on this computer"), error);
            }
            Err(error) => report.check(name, Err(format!("could not run: {error}"))),
        }
    }
    report
}

const NO_FOLDER: &str = "no folder to write in: ";

/// Whether a scenario could not begin because the store does not trust this disk, as it should not: on Linux a disk can be
/// in memory, or mounted so that it does not flush. The disks of Macs and Windows computers are fine, so there it counts.
fn refused_disk(linux: bool, error: &str) -> bool {
    linux
        && error.starts_with(NO_FOLDER)
        && error.contains("volume type")
        && error.contains("is not allowed")
}

fn expect(fine: bool, text: String) -> Outcome {
    if fine { Ok(text) } else { Err(text) }
}

fn put(step: usize, notes: &str) -> Edit {
    Edit::Put {
        step,
        notes: notes.into(),
    }
}

/// What somebody does in an evening. Every one of these changes something.
fn session() -> Vec<Edit> {
    vec![
        put(0, "a-d-g"),
        put(8, "k"),
        Edit::Undo,
        Edit::Redo,
        Edit::Tempo(120),
        put(16, "h-g-f-d"),
        Edit::Undo,
        Edit::Clear,
        Edit::Undo,
        put(60, "s"),
    ]
}

// ───────────────────────── The simulated disk ─────────────────────────

fn simulated(disk: &SimIo) -> impl FnMut() -> std::io::Result<SimIo> + use<> {
    let disk = disk.clone();
    move || Ok(disk.clone())
}

/// Whether what was found is the beginning of `made`, and holds the first `safe` edits at least.
fn whole(found: &Found, made: &[Edit], safe: usize) -> Result<(), String> {
    if !made.starts_with(&found.edits) {
        return Err(format!("nobody did this: {:?}", found.edits));
    }
    if found.edits.len() < safe {
        return Err(format!(
            "{safe} edits were safe, {} came back",
            found.edits.len()
        ));
    }
    Ok(())
}

/// Two edits, a save, and so on. After each save it notes the step on the disk and what is safe from there on. A session
/// that `hurries` calls the edits safe before the save.
fn play_session(
    disk: &SimIo,
    hurries: bool,
    notes: &RefCell<Vec<(usize, usize)>>,
) -> Result<(), String> {
    let edits = session();
    let (mut book, _) = Book::open(simulated(disk))?;
    for upto in (2..=edits.len()).step_by(2) {
        if hurries {
            notes.borrow_mut().push((disk.mark().index(), upto));
        }
        let safe = book.save(&edits[..upto])?;
        notes.borrow_mut().push((disk.mark().index(), safe));
    }
    book.close()
}

/// Cuts a session everywhere, and opens what is left each time. Beside the report it gives how often an edit that was not
/// safe yet was gone, and how often it was there all the same.
fn cut_everywhere(hurries: bool) -> Result<(CheckReport, [usize; 2]), String> {
    let edits = session();
    let notes = RefCell::new(Vec::new());
    let trouble = RefCell::new(Ok(()));
    let mut seen = [0; 2];
    let report = check_every_crash(
        &SimIo::default(),
        // A debug build is slow, and `cargo test` is one: fewer ways to lose something at each step, but every step.
        CrashPolicy {
            max_optional: if cfg!(debug_assertions) { 3 } else { 10 },
            samples: if cfg!(debug_assertions) { 8 } else { 64 },
            ..CrashPolicy::default()
        },
        |disk| *trouble.borrow_mut() = play_session(disk, hurries, &notes),
        |cut, disk| {
            let notes = notes.borrow();
            let safe = notes.iter().rfind(|(step, _)| *step <= cut);
            let safe = safe.map_or(0, |(_, safe)| *safe);
            let (mut book, found) = Book::open(simulated(disk))?;
            whole(&found, &edits, safe)?;
            seen[usize::from(found.edits.len() > safe)] += 1;
            // The rest of the evening goes on from there, and Undo leads all the way back.
            let mut all = edits.clone();
            let mut sketch = Sketch::of(&all);
            while sketch.apply(&Edit::Undo) {
                all.push(Edit::Undo);
            }
            if *sketch.tune() != Tune::default() {
                return Err("Undo does not lead back to the empty tune".into());
            }
            let kept = book.save(&all)?;
            book.close()?;
            let (_, again) = Book::open(simulated(disk))?;
            whole(&again, &all, all.len())?;
            expect(kept == all.len(), format!("{kept} safe")).map(|_| ())
        },
    );
    trouble.into_inner()?;
    Ok((report, seen))
}

fn every_step(report: &mut Report) -> Result<(), String> {
    let (cuts, [gone, there]) = cut_everywhere(false)?;
    report.check(
        "the plug pulled at every step of a session",
        match cuts.failures.first() {
            None => expect(
                gone > 0 && there > 0,
                format!(
                    "{} steps, {} different disks left behind: no safe edit missing, no edit half there; what was not \
                     safe yet was there {there} times",
                    cuts.crash_points, cuts.states
                ),
            ),
            Some((cut, why)) => Err(format!(
                "{} of {} fail, the first at step {cut}: {why}",
                cuts.failures.len(),
                cuts.states
            )),
        },
    );
    let (cuts, _) = cut_everywhere(true)?;
    report.check(
        "called safe before the save: noticed",
        check_noticed(match cuts.failures.first() {
            None => Ok("every cut was fine".into()),
            Some((cut, why)) => Err(format!("at step {cut}: {why}")),
        }),
    );
    report.check(
        "the log and the tune's file saved one after the other: noticed",
        check_noticed(one_after_the_other()),
    );
    Ok(())
}

/// The same edit, but its line and the tune's file are made to last by two commits.
fn one_after_the_other() -> Outcome {
    let edits = session();
    let base = SimIo::default();
    let (mut book, _) = Book::open(simulated(&base))?;
    book.save(&edits[..2])?;
    book.close()?;
    let two = |disk: &SimIo| -> Result<(), Box<dyn std::error::Error>> {
        let log = LogName::new("logs/edits.log")?;
        let (mut store, _) = Store::open(disk.clone(), options())?;
        disk.settle();
        store.append(&log, edits[2].to_string().as_bytes())?;
        let mut commit = store.begin();
        commit.commit_log(log, Seq(3));
        store.commit(commit)?;
        let mut commit = store.begin();
        let page = format!("3 edits\n{}", Sketch::of(&edits[..3]).tune());
        commit.write_file(FilePath::new("tune.txt")?, page.into_bytes());
        store.commit(commit)?;
        Ok(())
    };
    let mut trouble = None;
    let cuts = check_every_crash(
        &base,
        CrashPolicy::sampled(1, 16),
        |disk| trouble = two(disk).err().map(|e| e.to_string()),
        |_, disk| Book::open(simulated(disk)).map(|_| ()),
    );
    match (trouble, cuts.failures.first()) {
        // Not the fault that is looked for: so it counts as not noticed.
        (Some(why), _) => Ok(format!("could not run: {why}")),
        (None, None) => Ok("every cut was fine".into()),
        (None, Some((_, why))) => Err(why.clone()),
    }
}

fn full_disk(report: &mut Report) -> Result<(), String> {
    // A disk that is full, and one that fails while it writes for good. After the second kind nobody knows what is on it,
    // so the book has to be opened again.
    for (name, fault) in [
        (
            "a disk that is full, then has room again",
            Fault::NoSpaceAt as fn(usize) -> Fault,
        ),
        ("a disk that fails once to flush a file", Fault::EioAtFsync),
        (
            "a disk that fails once to flush at all",
            Fault::EioAtBarrier,
        ),
    ] {
        report.check(name, failing_disk(fault));
    }
    report.check("somebody else wrote in the meantime", somebody_else());
    Ok(())
}

fn failing_disk(fault: fn(usize) -> Fault) -> Outcome {
    let edits = session();
    let mut failed = 0;
    for step in 0..200 {
        let disk = SimIo::default();
        let (mut book, _) = Book::open(simulated(&disk))?;
        book.save(&edits[..4])?;
        disk.inject(fault(step));
        let full = book.save(&edits);
        disk.clear_faults();
        if full.is_ok() {
            // The whole save has fewer steps than this.
            break;
        }
        failed += 1;
        let safe = book.save(&edits).map_err(|e| format!("at {step}: {e}"))?;
        book.close()?;
        let (_, found) = Book::open(simulated(&disk))?;
        if safe != edits.len() || found.edits != edits {
            return Err(format!("at {step}: {safe} safe, found {found:?}"));
        }
    }
    expect(
        failed > 0,
        format!(
            "at each of {failed} steps of a save: the next save has every edit, and none twice"
        ),
    )
}

/// The book was put down after a failure, and another program wrote into it. Nothing of that may be written over.
fn somebody_else() -> Outcome {
    let (disk, edits) = (SimIo::default(), session());
    let (mut book, _) = Book::open(simulated(&disk))?;
    book.save(&edits[..2])?;
    disk.inject(Fault::EioAtBarrier(0));
    if book.save(&edits[..3]).is_ok() {
        return Err("the disk did not fail".into());
    }
    let (mut other, found) = Book::open(simulated(&disk))?;
    let mut theirs = found.edits;
    theirs.push(Edit::Tempo(77));
    other.save(&theirs)?;
    other.close()?;
    let refused = book.save(&edits);
    drop(book);
    let (_, found) = Book::open(simulated(&disk))?;
    check_same("edit", &found.edits, &theirs)?;
    match refused {
        Ok(safe) => Err(format!("{safe} edits were written over it")),
        Err(why) => Ok(format!("refused: {why}")),
    }
}

// ───────────────────────── The real disk ─────────────────────────

/// Set for the second program: the folder it writes into, and the step at which it stands still to be killed.
const VICTIM: &str = "UNBREAKABLE_SKETCHPAD_VICTIM";
const VICTIM_STEP: &str = "UNBREAKABLE_SKETCHPAD_VICTIM_STEP";

/// The `n`th edit of a session without an end.
fn endless(n: usize) -> Edit {
    match n % 7 {
        3 => Edit::Undo,
        4 => Edit::Redo,
        6 => Edit::Tempo(60 + (n / 7 % 2) as u16 * 60),
        5 if n % 2 == 1 => Edit::Clear,
        _ => put(n * 5 % STEPS, ["a-d", "s", "f--k", "g"][n / 7 % 4]),
    }
}

fn on_disk(folder: &Path) -> impl FnMut() -> std::io::Result<RealIo> + use<> {
    let folder = folder.to_owned();
    move || RealIo::create_and_open(&folder, Access::ReadWrite, &VolumePolicy::default())
}

/// The second program. It saves without end, says after each save what is safe, and stands still at the chosen step.
fn victim(folder: &Path) -> ! {
    fn stand_still() {
        println!("cut");
        loop {
            std::thread::sleep(Duration::from_secs(60));
        }
    }
    let step = std::env::var(VICTIM_STEP).ok().and_then(|s| s.parse().ok());
    let plug = Plug::new(stand_still);
    plug.pull_at(step.unwrap_or(1));
    let mut disk = on_disk(folder);
    let door = move || disk().map(|io| Plugged::new(io, plug.clone()));
    let work = || -> Result<(), String> {
        let (mut book, found) = Book::open(door)?;
        let mut edits = found.edits;
        loop {
            edits.push(endless(edits.len()));
            println!("safe {}", book.save(&edits)?);
            std::io::stdout().flush().map_err(|e| e.to_string())?;
        }
    };
    println!("{}", work().unwrap_err());
    std::process::exit(1);
}

/// A new folder on a disk that the store accepts, deleted at the end.
struct Folder(PathBuf);

impl Folder {
    fn new(name: &str) -> Result<Folder, String> {
        let name = format!("unbreakable-sketchpad-{name}-{}", std::process::id());
        // On Linux the temporary folder can be in memory, which the store refuses. Then it is made here.
        let mut why = String::new();
        for parent in [std::env::temp_dir(), PathBuf::from(".")] {
            let folder = Folder(parent.join(&name));
            match Book::open(on_disk(&folder.0)) {
                Ok((book, _)) => {
                    book.close()?;
                    std::fs::remove_dir_all(&folder.0).map_err(|e| e.to_string())?;
                    return Ok(folder);
                }
                Err(e) => why = e,
            }
        }
        Err(format!("{NO_FOLDER}{why}"))
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

const KILLS: usize = 40;

fn killed_program(report: &mut Report) -> Result<(), String> {
    let folder = Folder::new("killed")?;
    let program = std::env::current_exe().map_err(|e| e.to_string())?;
    let made: Vec<Edit> = (0..10 * KILLS).map(endless).collect();
    let (mut safe, mut unsaved, mut last) = (0, 0, 0);
    for round in 0..KILLS {
        // From the first step of making the folder to several saves on.
        let mut second = Command::new(&program)
            .arg("--self-test")
            .env(VICTIM, &folder.0)
            .env(VICTIM_STEP, (1 + 3 * round).to_string())
            .stdout(Stdio::piped())
            .spawn()
            .map_err(|e| e.to_string())?;
        let mut said = "nothing".to_string();
        if let Some(out) = second.stdout.take() {
            for line in BufReader::new(out).lines().map_while(Result::ok) {
                if let Some(n) = line.strip_prefix("safe ").and_then(|n| n.parse().ok()) {
                    safe = n;
                }
                said = line;
                if said == "cut" {
                    break;
                }
            }
        }
        second.kill().map_err(|e| e.to_string())?;
        second.wait().map_err(|e| e.to_string())?;
        if said != "cut" {
            return Err(format!(
                "round {round}: the second program ended with: {said}"
            ));
        }
        let (book, found) =
            Book::open(on_disk(&folder.0)).map_err(|e| format!("round {round}: {e}"))?;
        whole(&found, &made, safe).map_err(|e| format!("round {round}: {e}"))?;
        unsaved += usize::from(found.edits.len() > safe);
        last = found.edits.len();
        // It leaves the folder as it is: the next one goes on from there.
        drop(book);
    }
    report.check(
        "this program started again, and killed while it saves",
        expect(
            last > KILLS / 2,
            format!(
                "{KILLS} times on this computer's disk: no safe edit missing of {last}; {unsaved} times there was more than \
                 was safe"
            ),
        ),
    );
    Ok(())
}

// ───────────────────────── The sound ─────────────────────────

struct Rig {
    renderer: Offline,
    desk: Desk,
}

impl Rig {
    fn new(rate: u32) -> Result<Rig, String> {
        let (renderer, desk) = play::offline(rate, BLOCK as u32)?;
        Ok(Rig { renderer, desk })
    }

    /// The left side of so many frames, in blocks of this size.
    fn render(&mut self, frames: usize, block: usize) -> Vec<f32> {
        let mut out = vec![0.0; 2 * frames];
        for piece in out.chunks_mut(2 * block) {
            as_callback(|| self.renderer.render(piece));
        }
        out.as_chunks::<2>()
            .0
            .iter()
            .map(|frame| frame[0])
            .collect()
    }
}

/// A tune, played from its beginning.
fn played(tune: &Tune, frames: usize, block: usize) -> Result<Vec<f32>, String> {
    let mut rig = Rig::new(RATE)?;
    rig.desk.play(tune);
    Ok(rig.render(frames, block))
}

/// The first frame of a step, `rounds` rounds later.
fn frame_of(step: usize, rounds: usize, rate: u32, tempo: u16) -> usize {
    let steps = (step + rounds * STEPS) as u64;
    (steps * u64::from(rate) * 15).div_ceil(u64::from(tempo)) as usize
}

fn beat(report: &mut Report) -> Result<(), String> {
    // One note alone, at tempos and rates that do not divide. It must begin on its frame, in the first round and in the
    // hundredth. A sine begins at zero, so the first sample that is not is the second.
    let mut worst = Ok(0);
    let mut looked = 0;
    for (rate, tempo) in [(48_000, 100), (44_100, 97), (48_000, 239)] {
        let mut sketch = Sketch::default();
        sketch.apply(&put(5, "h"));
        sketch.apply(&Edit::Tempo(tempo));
        let mut rig = Rig::new(rate)?;
        rig.desk.play(sketch.tune());
        let mut at = 0;
        for round in 0..100 {
            let begins = frame_of(5, round, rate, tempo);
            // The note of the round before has rung out by then.
            rig.render(begins - at, BLOCK);
            let sound = rig.render(64, 64);
            at = begins + 64;
            let first = sound.iter().position(|x| x.abs() > 1e-4).unwrap_or(64);
            looked += 1;
            if first > 8 {
                worst = Err(format!(
                    "{rate} Hz, tempo {tempo}, round {round}: silent for {first} frames"
                ));
            }
        }
        // And not a frame too early.
        let early = played(sketch.tune(), 48_000, BLOCK)?;
        if rate == RATE && first_sound(&early).is_none_or(|f| f < frame_of(5, 0, rate, tempo)) {
            worst = Err(format!("tempo {tempo}: too early"));
        }
    }
    report.check(
        "every note on its beat, also after a hundred rounds",
        worst.map(|_| format!("{looked} rounds at three tempos and two rates")),
    );
    let mut full = Sketch::default();
    full.apply(&put(0, &"asdfghjk".repeat(STEPS / 8)));
    let even = played(full.tune(), 200_000, BLOCK)?;
    let ragged = played(full.tune(), 200_000, 77)?;
    report.check(
        "other block sizes, the same sound",
        check_identical(&ragged, &even),
    );
    Ok(())
}

fn tap(report: &mut Report) -> Result<(), String> {
    // A tap 40 ms after a step has begun belongs to that step and sounds at once. One 40 ms before the next belongs to
    // the next and sounds with it. Neither sounds twice.
    let tempo = Tune::default().tempo;
    let begins = |step| frame_of(step, 0, RATE, tempo);
    let mut told = Vec::new();
    for (at, belongs, sounds) in [
        (begins(3) + 1920, 3, begins(3) + 1920),
        (begins(4) - 1920, 4, begins(4)),
    ] {
        let mut rig = Rig::new(RATE)?;
        let mut sound = rig.render(at, BLOCK);
        let step = rig.desk.near();
        let mut sketch = Sketch::default();
        sketch.apply(&put(step, "a"));
        rig.desk.tap(sketch.tune(), step, 1);
        sound.extend(rig.render(3 * RATE as usize, BLOCK));
        let first = first_sound(&sound).unwrap_or(0);
        // The level only falls after the one stroke.
        let later = peak(&sound[first + 12_000..]);
        if step != belongs || first.abs_diff(sounds) > 2 || later > 0.6 * peak(&sound) {
            return Err(format!(
                "tapped at {at}: step {step} for {belongs}, heard at {first} for {sounds}, later {later}"
            ));
        }
        told.push(format!("step {step} at frame {first}"));
    }
    report.check(
        "a tap goes to the nearest sixteenth, and is heard once",
        Ok(told.join(", ")),
    );

    // The same key again and again: no click.
    let mut sketch = Sketch::default();
    sketch.apply(&put(0, &"a".repeat(STEPS)));
    sketch.apply(&Edit::Tempo(240));
    let sound = played(sketch.tune(), 200_000, BLOCK)?;
    let (step, at) = largest_step(&sound);
    // The tone's own steepest step at its loudest, with its third partial.
    let own = 2.0 * std::f32::consts::TAU * 261.63 / RATE as f32 * peak(&sound);
    report.check(
        "a key struck again while it sounds: no click",
        expect(
            step < own,
            format!("largest step {step:.4} at {at}, the tone's own is {own:.4}"),
        ),
    );
    Ok(())
}

fn sound_and_saving(report: &mut Report) -> Result<(), String> {
    // The same changes at the same blocks, once kept on the real disk while it plays and once not kept at all.
    let evening = |keeper: Option<&Keeper>| -> Result<(Vec<f32>, Sketch), String> {
        let (mut rig, mut sketch) = (Rig::new(RATE)?, Sketch::default());
        let (mut sound, mut kept) = (Vec::new(), 0);
        let begun = Instant::now();
        for n in 0..200 {
            let edit = endless(n);
            if sketch.apply(&edit) {
                rig.desk.play(sketch.tune());
                if let Some(keeper) = keeper {
                    keeper.keep(edit);
                    kept += 1;
                }
            }
            sound.extend(rig.render(1024, BLOCK));
            // The disk is far slower than this. Without a stop now and then, all of it would be one save.
            while let Some(keeper) = keeper
                && n % 10 == 9
                && keeper.status().safe < kept
                && keeper.status().trouble.is_none()
            {
                if begun.elapsed() > Duration::from_secs(60) {
                    return Err("the saves do not come to an end".into());
                }
                std::thread::sleep(Duration::from_millis(1));
            }
        }
        Ok((sound, sketch))
    };
    let folder = Folder::new("sound")?;
    let (book, found) = Book::open(on_disk(&folder.0))?;
    let keeper = Keeper::start(book, found.edits);
    let watch = AllocWatch::installed();
    let (with, sketch) = evening(Some(&keeper))?;
    let during = keeper.status();
    let (without, _) = evening(None)?;
    report.check(
        "played while it saves, and without saving",
        check_identical(&with, &without).and_then(|text| {
            expect(
                watch && during.trouble.is_none() && during.safe > 100,
                format!(
                    "{text}; {} edits were saved on the way, in 20 saves or more; no memory asked for in the callback",
                    during.safe
                ),
            )
        }),
    );
    keeper.finish()?;
    let (_, found) = Book::open(on_disk(&folder.0))?;
    report.check(
        "opened again: the same tune and the same Undo",
        check_same(
            "sketch",
            &[Sketch::of(&found.edits)],
            std::slice::from_ref(&sketch),
        )
        .and_then(|text| expect(!found.cut && found.unsaved == 0, text)),
    );
    report.check(
        "opened again: the same sound",
        check_identical(
            &played(Sketch::of(&found.edits).tune(), 100_000, BLOCK)?,
            &played(sketch.tune(), 100_000, BLOCK)?,
        )
        .and_then(|text| {
            let loud = peak(&played(sketch.tune(), 100_000, BLOCK)?);
            expect(loud > 0.05, format!("{text}, peak {loud:.2}"))
        }),
    );
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_disk_that_the_store_refuses_on_linux_is_no_failure() {
        let refused = "no folder to write in: refused: volume type \"ext4\" is not allowed: drive-cache flushes are disabled on this volume";
        assert!(refused_disk(true, refused));
        assert!(!refused_disk(false, refused));
        assert!(!refused_disk(
            true,
            "no folder to write in: permission denied"
        ));
        assert!(!refused_disk(
            true,
            "round 3: volume type \"ext4\" is not allowed"
        ));
    }
}
