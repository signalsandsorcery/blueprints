//! The checks, without a sound card. A thread stands in for the card: it calls the audio callback every ten
//! milliseconds.
//!
//! They run against Summoner's stand-in host, whose built-in "plug-ins" are so simple that every sample is known. With
//! a folder of Summoner's lab plug-ins and its real host program, they run a second time against real VST3 plug-ins.

use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use aethergate::Offline;
use blueprint_testkit::{Outcome, Report, check_identical, check_null, peak};
use summoner_proto::plugin::PluginRef;

use crate::find::{Found, plug_ins};
use crate::host::{Host, News, Setup};
use crate::phrase::{self, Cue};
use crate::player::{Plucks, player};
use crate::render::render;
use crate::trouble::Trouble;

const RATE: u32 = 48_000;
/// One call of the pretended sound card: 10 ms.
const CALL: usize = 480;
/// How long a check waits for the plug-in's program.
const PATIENCE: Duration = Duration::from_secs(20);

/// Summoner's real host program and the folder of its lab plug-ins.
#[derive(Clone, Debug)]
pub struct Lab {
    /// The host program.
    pub host: PathBuf,
    /// The folder with `summoner-lab-synth.vst3` and the others.
    pub plug_ins: PathBuf,
}

/// How a stage makes its plug-in die.
#[derive(Clone, Copy)]
enum Death {
    /// The process is ended from outside.
    Ended,
    /// This knob makes the plug-in crash inside its audio code.
    Knob(u32),
}

/// The plug-ins one round of checks uses.
struct Stage {
    name: &'static str,
    instrument: Setup,
    effect: Setup,
    fragile: Setup,
    death: Death,
    /// The knob that makes the plug-in hang inside its audio code.
    hang: Option<u32>,
    /// None where Summoner has no plug-in with a window.
    windowed: Option<Setup>,
    /// The knob for the loudness, in the instrument and in the effect.
    loudness: u32,
}

/// All checks. `stand_in` is this app's own program, which can be the stand-in too.
pub fn run(stand_in: &Path, lab: Option<&Lab>) -> Report {
    let mut report = Report::new();
    let stage = pretended(stand_in);
    report.check(
        "the notes are held exactly as long as written",
        exact_notes(&stage),
    );
    report.check(
        "the effect works on exactly the plucked sound",
        exact_effect(&stage),
    );
    checks(&mut report, &stage);
    match lab {
        None => report.note(
            "real plug-ins",
            "not checked: give --plug-ins <folder of Summoner's lab plug-ins> and --host <summoner-host>",
        ),
        Some(lab) => match real(lab) {
            Ok(stage) => {
                checks(&mut report, &stage);
                report.check("lab: a file that is no plug-in is refused in words", not_a_plug_in(lab));
                report.check("lab: a plug-in that hangs while opening is refused", hanging(lab));
            }
            Err(why) => report.check("lab: the plug-ins are found", Err(why)),
        },
    }
    report
}

fn checks(report: &mut Report, stage: &Stage) {
    let name = stage.name;
    let mut check = |what: &str, outcome: Outcome| report.check(format!("{name}: {what}"), outcome);
    check(
        "notes in, sound out, and silence after the last note",
        heard(stage),
    );
    check(
        "a saved sound comes back, sample by sample",
        saved_sound(stage),
    );
    check(
        "a file that is no sound is refused, and nothing changes",
        wrong_file(stage),
    );
    check(
        "a crash is said, survived, and the sound returns",
        death(stage, stage.death, News::Crashed),
    );
    if let Some(knob) = stage.hang {
        check(
            "a plug-in that hangs is ended, and the sound returns",
            death(stage, Death::Knob(knob), News::Hung),
        );
    }
    match &stage.windowed {
        Some(setup) => check("the window opens and closes", window(setup)),
        None => report.note(
            format!("{name}: the window opens and closes"),
            "not checked: Summoner has no such lab plug-in on Linux",
        ),
    }
}

fn setup(program: &Path, plugin: PluginRef) -> Setup {
    Setup {
        program: program.into(),
        plugin,
        rate: RATE,
        most_frames: CALL as u32,
        stand_in: false,
    }
}

/// The stage of the stand-in: an instrument that gives 0.25 while a note is held, and an effect that halves.
fn pretended(program: &Path) -> Stage {
    let plug_in = |knobs: &str| {
        let text = format!(r#"{{"format":"fake","fake":{{"name":"test",{knobs}}}}}"#);
        let plugin = serde_json::from_str(&text).expect("a plug-in of the stand-in");
        Setup {
            stand_in: true,
            ..setup(program, plugin)
        }
    };
    let instrument = plug_in(r#""synth":"1","gain":"1.0""#);
    Stage {
        name: "stand-in",
        effect: plug_in(r#""gain":"0.5""#),
        fragile: instrument.clone(),
        windowed: Some(instrument.clone()),
        instrument,
        death: Death::Ended,
        hang: None,
        loudness: 10,
    }
}

/// The stage of Summoner's lab plug-ins, each found by a scan as any other plug-in is.
fn real(lab: &Lab) -> Result<Stage, String> {
    let open = |file: &str, instrument: bool| -> Result<Setup, String> {
        let Found {
            plugin,
            instrument: is,
            ..
        } = plug_ins(&lab.host, &lab.plug_ins.join(file))
            .map_err(words)?
            .swap_remove(0);
        if is != instrument {
            return Err(format!("{file}: instrument {is}, expected {instrument}"));
        }
        Ok(setup(&lab.host, plugin))
    };
    // Summoner builds the plug-in with a window on macOS and Windows only, until it has one for X11.
    let editor = "summoner-lab-editor.vst3";
    let windowless = cfg!(target_os = "linux") && !lab.plug_ins.join(editor).exists();
    Ok(Stage {
        name: "lab",
        instrument: open("summoner-lab-synth.vst3", true)?,
        effect: open("summoner-lab-gain.vst3", false)?,
        fragile: open("summoner-lab-knobs.vst3", false)?,
        death: Death::Knob(1),
        hang: Some(4),
        windowed: match windowless {
            true => None,
            false => Some(open(editor, false)?),
        },
        loudness: 0,
    })
}

/// A failure in a check is told in words.
fn words(trouble: Trouble) -> String {
    trouble.to_string()
}

fn built_in() -> (Vec<Cue>, usize) {
    let notes = phrase::built_in();
    let frames = (phrase::length_ms(&notes) as usize + 200) * RATE as usize / 1000;
    (phrase::cues(&notes, RATE), frames)
}

/// The phrase through the instrument against the simplest reference: 0.25 wherever a note of the list is held.
fn exact_notes(stage: &Stage) -> Outcome {
    let (cues, frames) = built_in();
    let sound = render(&stage.instrument, false, &cues, frames, None).map_err(words)?;
    let mut expected = vec![0.0f32; frames];
    for note in phrase::built_in() {
        let at = |ms: u32| ms as usize * RATE as usize / 1000;
        expected[at(note.start_ms)..at(note.start_ms + note.held_ms)].fill(0.25);
    }
    check_identical(&sound.left, &expected)?;
    check_identical(&sound.right, &expected)
}

/// The plucked sound through the effect against the plucked sound itself, halved.
fn exact_effect(stage: &Stage) -> Outcome {
    let (cues, frames) = built_in();
    let sound = render(&stage.effect, true, &cues, frames, None).map_err(words)?;
    let mut expected = vec![0.0f32; frames];
    let events = cues.iter().map(|c| (c.wait as usize, c.bytes));
    Plucks::default().play(&mut expected, RATE, events);
    if peak(&expected) < 0.05 {
        return Err("the plucked sound is silent".into());
    }
    expected.iter_mut().for_each(|x| *x *= 0.5);
    check_null(&sound.left, &expected, -120.0)?;
    check_null(&sound.right, &expected, -120.0)
}

/// The pretended sound card, and the plug-in it plays.
struct Desk {
    host: Host,
    stop: Arc<AtomicBool>,
    card: Option<JoinHandle<()>>,
}

impl Desk {
    /// Opens the plug-in and waits until it can play.
    fn open(setup: &Setup, effect: bool) -> Result<Desk, String> {
        let (player, wires) = player(effect);
        let stop = Arc::new(AtomicBool::new(false));
        let mut card = Offline::new(RATE, 2, CALL as u32, Box::new(player));
        let ended = stop.clone();
        let card = std::thread::spawn(move || {
            let mut out = vec![0.0; 2 * CALL];
            let mut next = Instant::now();
            while !ended.load(Ordering::Relaxed) {
                card.render(&mut out);
                next += Duration::from_millis(10);
                std::thread::sleep(next.saturating_duration_since(Instant::now()));
            }
        });
        let mut desk = Desk {
            host: Host::open(setup.clone(), wires)?,
            stop,
            card: Some(card),
        };
        desk.wait_for(|news| matches!(news, News::Ready { .. }))?;
        Ok(desk)
    }

    fn wait_for(&mut self, wanted: impl Fn(&News) -> bool) -> Result<(), String> {
        let end = Instant::now() + PATIENCE;
        let mut others = Vec::new();
        while Instant::now() < end {
            match self.host.turn(Duration::from_millis(20)) {
                Some(news) if wanted(&news) => return Ok(()),
                Some(news) => others.push(news),
                None => {}
            }
        }
        Err(format!("the news did not come; instead: {others:?}"))
    }

    /// The loudest sample within this time.
    fn loudest(&mut self, ms: u64) -> f32 {
        self.host.meter().take_peak();
        let end = Instant::now() + Duration::from_millis(ms);
        while Instant::now() < end {
            self.host.turn(Duration::from_millis(5));
        }
        self.host.meter().take_peak()
    }

    fn play(&mut self) -> Result<(), String> {
        let (cues, _) = built_in();
        self.host
            .play(&cues)
            .then_some(())
            .ok_or("no room for the notes".into())
    }

    fn close(self) {
        self.stop.store(true, Ordering::Relaxed);
        if let Some(card) = self.card {
            let _ = card.join();
        }
        self.host.close();
    }
}

fn heard(stage: &Stage) -> Outcome {
    let mut said = Vec::new();
    for (what, setup, effect) in [
        ("instrument", &stage.instrument, false),
        ("effect", &stage.effect, true),
    ] {
        let mut desk = Desk::open(setup, effect)?;
        let before = desk.loudest(200);
        desk.play()?;
        let during = desk.loudest(2_000);
        desk.loudest(1_300);
        let after = desk.loudest(300);
        let lost = desk.host.meter().notes_lost.load(Ordering::Relaxed);
        desk.close();
        // The plucked strings die away by 60 dB in 0.8 s, so a little of them is left.
        if before != 0.0 || during < 0.01 || after > 0.01 * during || lost > 0 {
            return Err(format!(
                "{what}: before {before}, during {during}, after {after}, notes lost {lost}"
            ));
        }
        said.push(format!("{what} {during:.3}"));
    }
    Ok(said.join(", "))
}

fn saved_sound(stage: &Stage) -> Outcome {
    let (cues, frames) = built_in();
    for (what, setup, effect) in [
        ("instrument", &stage.instrument, false),
        ("effect", &stage.effect, true),
    ] {
        let mut desk = Desk::open(setup, effect)?;
        let host = &mut desk.host;
        host.set_knob(stage.loudness, 0.75, PATIENCE)?;
        let first = host.sound(PATIENCE)?;
        host.set_knob(stage.loudness, 0.25, PATIENCE)?;
        let second = host.sound(PATIENCE)?;
        host.set_sound(&first, PATIENCE)?;
        let back = host.sound(PATIENCE)?;
        desk.close();
        let play = |sound: &Arc<[u8]>| {
            render(setup, effect, &cues, frames, Some(sound.clone()))
                .map(|played| played.left)
                .map_err(words)
        };
        let loud = play(&first)?;
        let soft = play(&second)?;
        let again = play(&back)?;
        if peak(&loud) < 2.0 * peak(&soft) || peak(&soft) == 0.0 {
            return Err(format!(
                "{what}: the two sounds should differ: {} and {}",
                peak(&loud),
                peak(&soft)
            ));
        }
        check_identical(&again, &loud).map_err(|e| format!("{what}: {e}"))?;
    }
    Ok("two sounds, three times the loudness apart; the first one is back".into())
}

fn wrong_file(stage: &Stage) -> Outcome {
    let mut desk = Desk::open(&stage.instrument, false)?;
    let host = &mut desk.host;
    let before = host.sound(PATIENCE)?;
    let answer = host.set_sound(b"this is a letter, not a sound", PATIENCE);
    let after = host.sound(PATIENCE)?;
    desk.close();
    match answer {
        Ok(()) => Err("it was taken".into()),
        Err(_) if before != after => Err("the plug-in's sound changed".into()),
        Err(words) => Ok(words),
    }
}

fn death(stage: &Stage, death: Death, said: News) -> Outcome {
    let effect = matches!(death, Death::Knob(_));
    let mut desk = Desk::open(&stage.fragile, effect)?;
    // A sound of its own, so that the return can be told from a fresh start.
    desk.host.set_knob(stage.loudness, 0.5, PATIENCE)?;
    let sound = desk.host.sound(PATIENCE)?;
    desk.play()?;
    let before = desk.loudest(1_000);
    let calls = desk.host.meter().calls.load(Ordering::Relaxed);
    match death {
        Death::Knob(knob) => {
            // The plug-in may die before it answers.
            let _ = desk.host.set_knob(knob, 1.0, Duration::from_secs(5));
        }
        Death::Ended => end_process(desk.host.process().ok_or("no process number")?)?,
    }
    desk.wait_for(|news| *news == said)?;
    let down = Instant::now();
    desk.wait_for(|news| *news == News::Back)?;
    let away = down.elapsed();
    let went_on = desk.host.meter().calls.load(Ordering::Relaxed) > calls;
    let same = desk.host.sound(PATIENCE)? == sound;
    // The first phrase plays on until its end; only then are the two alike.
    desk.loudest(3_000);
    desk.play()?;
    let after = desk.loudest(1_000);
    desk.close();
    if !went_on || !same || before < 0.01 || (after / before - 1.0).abs() > 0.05 {
        return Err(format!(
            "the audio went on: {went_on}; the same sound: {same}; loudest before {before}, after {after}"
        ));
    }
    Ok(format!("back after {:.2} s", away.as_secs_f64()))
}

/// Ends a process of this test, as the system ends one that crashed.
fn end_process(process: u32) -> Result<(), String> {
    let id = process.to_string();
    let mut command = if cfg!(windows) {
        let mut c = Command::new("taskkill");
        c.args(["/F", "/PID", &id]);
        c
    } else {
        let mut c = Command::new("kill");
        c.args(["-9", &id]);
        c
    };
    let done = command
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .map_err(|e| e.to_string())?;
    done.success()
        .then_some(())
        .ok_or("the process could not be ended".into())
}

fn window(setup: &Setup) -> Outcome {
    let mut desk = Desk::open(setup, false)?;
    if !desk.host.window()? {
        return Err("it did not open".into());
    }
    // Long enough for the plug-in to say that it has none after all.
    desk.loudest(500);
    if desk.host.window()? {
        return Err("it was not open any more".into());
    }
    desk.wait_for(|news| *news == News::WindowClosed)?;
    desk.play()?;
    desk.close();
    Ok("opened, closed, and the plug-in said so".into())
}

fn not_a_plug_in(lab: &Lab) -> Outcome {
    match plug_ins(&lab.host, &lab.host) {
        Ok(_) => Err("it was taken".into()),
        Err(why) => Ok(why.to_string()),
    }
}

fn hanging(lab: &Lab) -> Outcome {
    let from = Instant::now();
    match plug_ins(&lab.host, &lab.plug_ins.join("summoner-lab-hang.vst3")) {
        Ok(_) => Err("it was opened".into()),
        Err(Trouble::Hung) => Ok(format!("after {:.0} s", from.elapsed().as_secs_f64())),
        Err(other) => Err(other.to_string()),
    }
}
