//! The checks: sick plug-ins, one for each verdict, and no sound card.
//!
//! First with Summoner's stand-in host, whose "plug-ins" are one line of arithmetic. With a folder of Summoner's lab
//! plug-ins and its real host program, a second time with VST3 plug-ins that crash and hang on purpose.

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use blueprint_testkit::{Outcome, Report, check_noticed, check_same};
use plugin_host::find;
use plugin_host::host::{Host, News, Setup};
use plugin_host::player::player;
use plugin_host::render::BLOCK;
use plugin_host::selftest::Lab;

use crate::exam::{self, Exam, RATE, Step, Verdict, examine};
use crate::files;

const PATIENCE: Duration = Duration::from_secs(30);

/// All checks. `stand_in` is this app's own program, which can be the stand-in too.
pub fn run(stand_in: &Path, lab: Option<&Lab>) -> Report {
    let mut report = Report::new();
    report.check(
        "a folder's plug-in files are found, and nothing inside them",
        folder(),
    );
    let setup = |knobs: &str| {
        let text = format!(r#"{{"format":"fake","fake":{{"name":"test",{knobs}}}}}"#);
        Setup {
            program: stand_in.into(),
            plugin: serde_json::from_str(&text).expect("a plug-in of the stand-in"),
            rate: RATE,
            most_frames: BLOCK,
            stand_in: true,
        }
    };
    let one = |knobs: &str, effect: bool| examine("test", &setup(knobs), effect, None);
    let mut check = |what: &str, exam: Exam, expected: Verdict| {
        report.check(format!("stand-in: {what}"), verdict(&exam, &expected));
    };
    check(
        "a good instrument",
        one(r#""synth":"1""#, false),
        Verdict::Good,
    );
    check("a good effect", one(r#""gain":"0.5""#, true), Verdict::Good);
    check(
        "a silent one",
        one(r#""gain":"0.0""#, true),
        Verdict::Silent,
    );
    let crashing = one(r#""crash-load":"1""#, true);
    check(
        "one that crashes",
        crashing,
        Verdict::Crashed(Step::Playing),
    );
    let loud = one(r#""gain":"100.0""#, true);
    let right = matches!(loud.verdict, Verdict::Loud(peak) if peak > exam::LOUD);
    let outcome = if right {
        Ok(loud.to_string())
    } else {
        Err(loud.to_string())
    };
    report.check("stand-in: one that is far too loud", outcome);
    // The deliberate break: a good effect whose saved sound is lost on the way. The same check as above has to fail.
    let lost = exam::examine_and_lose_the_sound("test", &setup(r#""gain":"0.5""#), true);
    let outcome = match lost.verdict {
        Verdict::Forgets(_) => check_noticed(verdict(&lost, &Verdict::Good)),
        _ => Err(format!("{lost}; expected: forgets")),
    };
    report.check(
        "stand-in: a saved sound that is lost on the way is noticed",
        outcome,
    );
    match lab {
        None => report.note(
            "real plug-ins",
            "not checked: give --plug-ins <folder of Summoner's lab plug-ins> and --host <summoner-host>",
        ),
        Some(lab) => real(&mut report, lab),
    }
    report
}

fn verdict(exam: &Exam, expected: &Verdict) -> Outcome {
    if exam.verdict == *expected {
        Ok(exam.to_string())
    } else {
        Err(format!("{exam}; expected: {}", expected.word()))
    }
}

/// A folder with bundles, a bundle in a bundle, a plain file and a text.
fn folder() -> Outcome {
    let top = std::env::temp_dir().join(format!("plugin-clinic-{}", std::process::id()));
    let made = || -> std::io::Result<()> {
        fs::create_dir_all(top.join("Maker/Organ.vst3/Contents/Inside.vst3"))?;
        fs::create_dir_all(top.join("Empty"))?;
        fs::write(top.join("Echo.VST3"), "")?;
        fs::write(top.join("read me.txt"), "")
    };
    made().map_err(|e| e.to_string())?;
    let (found, unread) = files::plug_ins(&top);
    let (none, missing) = files::plug_ins(&top.join("nowhere"));
    let gone = fs::remove_dir_all(&top);
    let expected: Vec<PathBuf> = ["Echo.VST3", "Maker/Organ.vst3"]
        .map(|p| top.join(p))
        .into();
    check_same("files", &found, &expected)?;
    if !unread.is_empty() || !none.is_empty() || missing.len() != 1 {
        return Err(format!(
            "unread: {unread:?}; a missing folder: {none:?}, {missing:?}"
        ));
    }
    gone.map_err(|e| e.to_string())?;
    Ok(format!("{} files", found.len()))
}

const EDITOR: &str = "summoner-lab-editor.vst3";

/// The lab plug-ins: some as they are, and one that is made sick by its knobs.
fn real(report: &mut Report, lab: &Lab) {
    let file = |name: &str| exam::file(&lab.host, &lab.plug_ins.join(name)).swap_remove(0);
    // Summoner builds the plug-in with a window on macOS and Windows only, until it has one for X11.
    let windowless = cfg!(target_os = "linux") && !lab.plug_ins.join(EDITOR).exists();
    if windowless {
        report.note(
            "lab: editor, a good one",
            "not checked: Summoner has no such lab plug-in on Linux",
        );
    }
    let mut check = |what: &str, exam: Exam, expected: &Verdict| {
        report.check(format!("lab: {what}"), verdict(&exam, expected));
    };
    for name in ["synth", "gain", "editor"] {
        if windowless && name == "editor" {
            continue;
        }
        let exam = file(&format!("summoner-lab-{name}.vst3"));
        check(&format!("{name}, a good one"), exam, &Verdict::Good);
    }
    let hostile = file("summoner-lab-hostile.vst3");
    check(
        "one that crashes while it is opened",
        hostile,
        &Verdict::Crashed(Step::Opening),
    );
    let hanging = file("summoner-lab-hang.vst3");
    check(
        "one that hangs while it is opened",
        hanging,
        &Verdict::Hung(Step::Opening),
    );
    let bad = file("summoner-lab-badstate.vst3");
    let refused = match &bad.verdict {
        Verdict::Refused(Step::Opening, _) => Ok(bad.to_string()),
        other => Err(format!("{other:?}")),
    };
    // The knobs of `summoner-lab-knobs`: 1 crashes, 4 hangs, 5 burns time, 6 gives no numbers.
    let mut sick = Vec::new();
    for (what, knob, value) in [
        ("one that crashes while it plays", 1, 1.0),
        ("one that hangs while it plays", 4, 1.0),
        ("a slow one", 5, 0.08),
        ("one whose samples are no numbers", 6, 1.0),
    ] {
        let exam = with_knob(lab, knob, value);
        let outcome = exam.and_then(|exam| {
            let right = match knob {
                1 => exam.verdict == Verdict::Crashed(Step::Playing),
                4 => exam.verdict == Verdict::Hung(Step::Playing),
                5 => matches!(exam.verdict, Verdict::Slow(part) if (0.7..1.5).contains(&part)),
                _ => matches!(exam.verdict, Verdict::NotNumbers(n) if n > 0),
            };
            if right {
                Ok(exam.to_string())
            } else {
                Err(exam.to_string())
            }
        });
        sick.push((what, outcome));
    }
    report.check("lab: one that refuses its own sound", refused);
    for (what, outcome) in sick {
        report.check(format!("lab: {what}"), outcome);
    }
}

/// The examination of `summoner-lab-knobs` with one knob turned from the start.
fn with_knob(lab: &Lab, knob: usize, value: f32) -> Result<Exam, String> {
    let path = lab.plug_ins.join("summoner-lab-knobs.vst3");
    let found = find::plug_ins(&lab.host, &path)
        .map_err(|t| t.to_string())?
        .swap_remove(0);
    let setup = Setup {
        program: lab.host.clone(),
        plugin: found.plugin,
        rate: RATE,
        most_frames: BLOCK,
        stand_in: false,
    };
    Ok(examine(
        &found.name,
        &setup,
        true,
        Some(sound_with(&setup, knob, value)?),
    ))
}

/// The plug-in's sound with this knob turned. A turned knob acts at once, so it is turned in the saved bytes: after the
/// lab's mark and three numbers comes one number for each knob.
fn sound_with(setup: &Setup, knob: usize, value: f32) -> Result<Arc<[u8]>, String> {
    let (_, wires) = player(true);
    let mut host = Host::open(setup.clone(), wires)?;
    while !host.is_ready() {
        if let Some(news) = host.turn(PATIENCE)
            && !matches!(news, News::Ready { .. })
        {
            return Err(news.to_string());
        }
    }
    let mut sound = host.sound(PATIENCE)?.to_vec();
    host.close();
    let mark = sound.windows(4).position(|w| w == b"SASL");
    let at = mark.ok_or("no sound of a lab plug-in")? + 16 + 4 * knob;
    let place = sound.get_mut(at..at + 4).ok_or("a short sound")?;
    place.copy_from_slice(&value.to_le_bytes());
    Ok(sound.into())
}
