//! The headless checks: is the song in the file the tune that the text says?
//!
//! The main check plays the tune twice. Once as the app does it, scene by scene into a file, and then the file by the
//! player. And once in one go, with no scenes, no transitions and no file. The two must be the same, sample by sample.

use std::sync::Arc;

use aethergate::Offline;
use blueprint_testkit::{Outcome, Report, check_noticed, check_null, check_same, first_sound};
use minstrel_engine::MinstrelControls;
use minstrel_engine::song::{Ending, open_song};
use runepact_writer::{CHANNELS, Stay, quiet_ends};

use crate::band::{Band, Cue, RATE, What};
use crate::song::{Made, REST, make, steps};
use crate::text::{BAR, Tune, read};
use crate::{Problem, compose};

/// The tune in the blueprint's folder.
pub const NIGHT_DRIVE: &str = include_str!("../tunes/night-drive.txt");

/// What is done wrong on purpose.
#[derive(Clone, Copy, PartialEq)]
enum Fault {
    None,
    /// Every scene stops dead at its end.
    NoRinging,
    /// One note comes a tick late, of 960 in a beat.
    LateNote,
    /// The second scene begins a frame late.
    LateScene,
    /// The first two scenes change places.
    Exchanged,
}

/// The tune in one go: every note of every scene in the order, played by one band from the first to the last.
fn at_once(tune: &Tune, order: &[usize], stay: &Stay, fault: Fault) -> Result<Vec<i16>, Problem> {
    let band = Band::new(tune)?;
    let mut order = order.to_vec();
    if fault == Fault::Exchanged {
        order.swap(0, 1);
    }
    let (mut cues, mut starts, mut start) = (Vec::new(), Vec::new(), 0);
    let mut sound = [Vec::new(), Vec::new()];
    for (place, &at) in order.iter().enumerate() {
        let scene = &tune.scenes[at];
        if fault == Fault::LateScene && place == 1 {
            start += 1;
        }
        let end = start + band.frame(scene.bars * BAR);
        let here = band.cues(scene)?;
        if fault == Fault::NoRinging {
            let alone = band.play(&here, end - start)?;
            for (side, alone) in sound.iter_mut().zip(&alone) {
                side.extend_from_slice(&alone[..end - start]);
            }
        }
        cues.extend(here.into_iter().map(|cue| Cue {
            frame: cue.frame + start,
            ..cue
        }));
        starts.push(start);
        start = end;
    }
    if fault == Fault::LateNote {
        let last = cues.iter().rposition(|c| matches!(c.what, What::On(..)));
        let late = last.unwrap_or(0);
        cues[late].frame += band.frame(BAR / 4 / 960);
        cues.sort_by_key(|cue| cue.frame);
    }
    if fault != Fault::NoRinging {
        sound = band.play(&cues, start)?;
    }
    let mut samples = steps(&sound);
    let repeats = tune.order[stay.place];
    for (start, _) in starts.iter().zip(&order).filter(|(_, at)| **at == repeats) {
        quiet_ends(
            &mut samples,
            &(start + stay.frames.start..start + stay.frames.end),
        );
    }
    Ok(samples)
}

/// The file as the player plays it, from the first frame to the last, as 16-bit samples.
fn played(file: &[u8]) -> Result<Vec<i16>, String> {
    let song = open_song(file).map_err(|refusal| refusal.to_string())?;
    let process = song.start(Ending::Stop, Arc::new(MinstrelControls::default()));
    let mut sound = vec![0.0; song.frames() as usize * CHANNELS];
    Offline::new(RATE, CHANNELS as u16, 128, Box::new(process)).render(&mut sound);
    Ok(sound
        .iter()
        .map(|s| (s * 32_768.0).round() as i16)
        .collect())
}

/// The same sound, to one step of a 16-bit sample. The longer one goes on with silence.
fn check_steps(actual: &[i16], wanted: &[i16]) -> Outcome {
    let at = |samples: &[i16], n: usize| i32::from(samples.get(n).copied().unwrap_or(0));
    let count = actual.len().max(wanted.len());
    let apart = |n: usize| (at(actual, n) - at(wanted, n)).abs();
    if let Some(first) = (0..count).find(|&n| apart(n) > 1) {
        return Err(format!(
            "frame {}: {} where {} was wanted",
            first / CHANNELS,
            at(actual, first),
            at(wanted, first)
        ));
    }
    if wanted.iter().all(|sample| *sample == 0) {
        return Err("there is no sound to compare".into());
    }
    let same = (0..count).filter(|&n| apart(n) == 0).count();
    Ok(format!(
        "{} frames, {:.2} % of the samples equal and the rest one step apart",
        count / CHANNELS,
        100.0 * same as f64 / count as f64
    ))
}

fn text(result: Problem) -> String {
    result.to_string()
}

/// A tune, the song the app makes of it, and that song as the player plays it.
struct Case {
    tune: Tune,
    made: Made,
    file: Vec<u8>,
    played: Vec<i16>,
}

impl Case {
    fn new(words: &str, id: &str) -> Result<Case, String> {
        let tune = read(words).map_err(|mistake| mistake.to_string())?;
        let made = make(&tune).map_err(text)?;
        let file = made.write(id).map_err(text)?;
        let played = played(&file)?;
        Ok(Case {
            tune,
            made,
            file,
            played,
        })
    }

    /// The file as it is played, against the tune in one go.
    fn whole(&self, fault: Fault) -> Outcome {
        let (tune, stay) = (&self.tune, &self.made.stay);
        let wanted = at_once(tune, &tune.order, stay, fault).map_err(text)?;
        // The length too: every scene, all that rings of the last one, and a rest.
        let band = Band::new(tune).map_err(text)?;
        let scenes = tune.order.iter().map(|&at| tune.scenes[at].bars);
        let scenes: usize = scenes.map(|bars| band.frame(bars * BAR)).sum();
        let last = wanted.iter().rposition(|s| *s != 0).unwrap_or(0) / CHANNELS;
        let length = self.played.len() / CHANNELS;
        // The ringing is counted in ticks, and it is never less than 10 ms.
        let soonest = (last + 1).max(scenes + 480) + REST;
        let same = check_steps(&self.played, &wanted)?;
        if !(soonest..soonest + 100).contains(&length) {
            return Err(format!(
                "{length} frames long, and the sound ends at {last}"
            ));
        }
        Ok(same)
    }
}

/// Every two scenes after each other, as when a listener chooses the next one, against the two in one go.
fn every_pair(case: &Case) -> Outcome {
    let (tune, stay) = (&case.tune, &case.made.stay);
    let song = runepact_reader::open(&case.file).map_err(|refusal| refusal.to_string())?;
    let count = song.scenes.len();
    let mut pairs = 0;
    for from in 0..count {
        for to in (0..count).filter(|to| *to != from) {
            let names = || format!("{} to {}", song.scenes[from].name, song.scenes[to].name);
            let none = || format!("{}: no way", names());
            let mut heard: Vec<i16> = Vec::new();
            let steps = [(None, from, Some(to)), (Some(from), to, None)];
            for (before, scene, after) in steps {
                let step = song.step(before, scene, after).ok_or_else(none)?;
                for span in [step.join, step.scene] {
                    let samples = span.clip.samples();
                    let frames = span.frames.start * CHANNELS..span.frames.end * CHANNELS;
                    heard.extend(&samples[frames]);
                }
            }
            let exit = song.join(Some(to), None).ok_or_else(none)?;
            heard.extend(exit.clip.samples());
            let wanted = at_once(tune, &[from, to], stay, Fault::None).map_err(text)?;
            check_steps(&heard, &wanted).map_err(|why| format!("{}: {why}", names()))?;
            pairs += 1;
        }
    }
    Ok(format!("{pairs} pairs, each as the two in one go"))
}

/// A tune of so many scenes of one bar, each with other notes.
fn many(scenes: usize) -> String {
    let mut words = "tempo 180\ntrack bass saw\ntrack drums kit\n".to_owned();
    let mut order = "order".to_owned();
    for n in 1..=scenes {
        let note = ["c", "d", "e", "f", "g", "a", "b"][n % 7];
        words += &format!("scene S{n} 1 bar\nbass {note}2 . . {note}3\ndrums k h s o\n");
        order += &format!(" S{n}");
    }
    words + &order
}

/// The file holds what the text says: names, order, tempo, and a passage to stay in.
fn contents(case: &Case) -> Outcome {
    let song = runepact_reader::open(&case.file).map_err(|refusal| refusal.to_string())?;
    let names: Vec<&str> = (song.order.iter())
        .map(|&at| song.scenes[at].name.as_str())
        .collect();
    let wanted = ["Verse", "Chorus", "Verse", "Chorus", "End"];
    check_same("scenes", &names, &wanted)?;
    check_same("ids", &[song.id.as_str()], &["night-drive"])?;
    if song.scenes.iter().any(|scene| scene.bpm != Some(104.0)) {
        return Err("a scene has another tempo".into());
    }
    let stay = song.stay.ok_or("no passage to stay in")?;
    let bars = stay.frames.len() as f64 / (4.0 * 60.0 / 104.0 * f64::from(RATE));
    if (bars - 2.0).abs() > 1e-4 {
        return Err(format!("the passage to stay in lasts {bars} bars"));
    }
    Ok(format!(
        "{}, and 2 bars of {} to stay in",
        names.join(", "),
        names[stay.place]
    ))
}

/// A note is heard on the frame that plain arithmetic gives.
fn on_its_frame() -> Outcome {
    let words = "tempo 97\ntrack drums kit\nscene A 2 bars\ndrums . . . . | . . k .\norder A";
    let tune = read(words).map_err(|mistake| mistake.to_string())?;
    let band = Band::new(&tune).map_err(text)?;
    let cues = band.cues(&tune.scenes[0]).map_err(text)?;
    let sound = band.play(&cues, 0).map_err(text)?;
    let wanted = (6.0 * 60.0 / 97.0 * f64::from(RATE)).ceil() as usize;
    check_same("frames", &[first_sound(&sound[0])], &[Some(wanted)])
}

/// All drums at once are each of them and nothing else: no limiter works in silence.
fn no_limiter() -> Outcome {
    let drums = ["k", "s", "c", "h", "o"];
    let sound = |words: &str| {
        let words = format!("tempo 90\ntrack a kit\nscene A 1 bar\na {words} {words}\norder A");
        let tune = read(&words).map_err(|mistake| mistake.to_string())?;
        let band = Band::new(&tune).map_err(text)?;
        let cues = band.cues(&tune.scenes[0]).map_err(text)?;
        let [left, _] = band.play(&cues, 0).map_err(text)?;
        Ok::<_, String>(left)
    };
    let all = sound(&drums.join("+"))?;
    let mut sum = vec![0.0; all.len()];
    for drum in drums {
        let one = sound(drum)?;
        check_same("frames", &[one.len()], &[sum.len()])?;
        for (sum, sample) in sum.iter_mut().zip(one) {
            *sum += sample;
        }
    }
    let peak = sum
        .iter()
        .fold(0.0, |peak: f32, sample| peak.max(sample.abs()));
    if peak <= 1.0 {
        return Err(format!("the drums are too quiet for this check: {peak}"));
    }
    check_null(&all, &sum, -100.0)
}

/// What is refused, and in which words.
fn refusals() -> Outcome {
    let head = "tempo 120\ntrack bass saw\ntrack drums kit\n";
    let scene = "scene A 1 bar\n";
    let long = "bell\nscene A 2 bars\na . | . c4\nscene B 1 bar\na c4 .\norder A B";
    let cases = [
        (String::new(), "line 1, column 1: the tune has no tempo"),
        ("tempo fast".into(), "line 1, column 7: expected a tempo, a whole number from 40 to 240"),
        ("tempo 120 130".into(), "line 1, column 11: expected the end of the line, not \"130\""),
        ("track bass".into(), "line 1, column 11: expected a sound: saw, square, soft, bell, kit"),
        ("track bass saw 20".into(), "line 1, column 16: expected a level in decibels, from -40 to 12"),
        ("track order saw".into(), "line 1, column 7: a track cannot be called order"),
        ("scene A four bars".into(), "line 1, column 9: expected how many bars, from 1 to 64"),
        (format!("{head}bass c2"), "line 4, column 1: the notes of a track stand below a scene"),
        (format!("{head}{scene}bas c2"), "line 5, column 1: expected a line that begins with tempo, track, scene, order, bass, drums, not \"bas\""),
        (format!("{head}{scene}bass c2 h2"), "line 5, column 9: expected a note such as c2, eb3 or f#4, `.` for a rest or `-` to hold, not \"h2\""),
        (format!("{head}{scene}bass c2+e2+x"), "line 5, column 12: expected a note such as"),
        (format!("{head}{scene}drums k q"), "line 5, column 9: expected a drum: k (kick), s (snare), c (clap), h (closed hat), o (open hat)"),
        (format!("{head}{scene}bass c2 . -"), "line 5, column 11: `-` holds a note, and none sounds here"),
        (format!("{head}{scene}bass c2 |"), "line 5, column 10: expected a note, `.` or `-` in this bar"),
        (format!("{head}{scene}bass c2 | c2"), "line 5, column 11: the scene has no bar 2"),
        (format!("{head}{scene}bass c2\nbass c2"), "line 6, column 1: bass has a line in A already"),
        (format!("{head}{scene}bass .\norder A"), "line 4, column 1: A has no notes"),
        (format!("{head}{scene}bass c2"), "line 5, column 1: the tune has no order"),
        (format!("{head}{scene}bass c2\norder A A"), "line 6, column 9: A cannot follow itself: give A more bars"),
        (format!("{head}{scene}bass c2\norder A Ü"), "line 6, column 9: expected a scene: A, not \"Ü\""),
        (format!("{}\nscene S16 1 bar", many(15)), "line 50, column 1: a song has at most 15 scenes"),
        (format!("tempo 240\ntrack a {long}"), "there is no transition from A to B: A rings for 1."),
        ("tempo 100\ntrack a saw 12\ntrack b kit 12\nscene Verse 2 bars\na . . . . | . c2+c3+g3 . .\nb . . . . | . k+s . .\norder Verse".into(), "in Verse, bar 2, beat 2. Turn its tracks down"),
    ];
    let count = cases.len();
    for (words, wanted) in cases {
        match compose(&words, "a") {
            Ok(_) => return Err(format!("nothing is said about {words:?}")),
            Err(problem) if !problem.to_string().contains(wanted) => {
                return Err(format!("{words:?}: {problem}"));
            }
            Err(_) => {}
        }
    }
    Ok(format!("{count} texts, each named in its own words"))
}

/// Every check on the tune in the blueprint's folder.
fn night_drive(report: &mut Report) -> Result<(), String> {
    let case = Case::new(NIGHT_DRIVE, "night-drive")?;
    report.check("the song holds what the text says", contents(&case));
    report.check(
        "played from the file = the tune in one go",
        case.whole(Fault::None),
    );
    let again = compose(NIGHT_DRIVE, "night-drive").map_err(text)?;
    let same = match again == case.file {
        true => Ok(format!("{} bytes, twice", again.len())),
        false => Err("the same text gave two songs".into()),
    };
    report.check("the same text, the same file", same);
    Ok(())
}

/// What is played many times over, on a tune that is short.
fn small(report: &mut Report, case: &Case) {
    report.check("a song of 4 scenes", case.whole(Fault::None));
    for (name, fault) in [
        ("  noticed: nothing rings on", Fault::NoRinging),
        ("  noticed: one note a tick late", Fault::LateNote),
        ("  noticed: one scene a frame late", Fault::LateScene),
        ("  noticed: two scenes exchanged", Fault::Exchanged),
    ] {
        report.check(name, check_noticed(case.whole(fault)));
    }
    report.check("every pair of scenes", every_pair(case));
}

/// Runs every check.
pub fn run() -> Report {
    let mut report = Report::new();
    if let Err(why) = night_drive(&mut report) {
        report.check("the tune in the folder", Err(why));
    }
    match Case::new(&many(4), "a-song") {
        Ok(case) => small(&mut report, &case),
        Err(why) => report.check("a song of 4 scenes", Err(why)),
    }
    for (name, scenes) in [("a song of 1 scene", 1), ("a song of 15 scenes", 15)] {
        let case = Case::new(&many(scenes), "a-song");
        report.check(name, case.and_then(|case| case.whole(Fault::None)));
    }
    report.check("a note is heard on its frame", on_its_frame());
    report.check("too loud is refused, never turned down", no_limiter());
    report.check("wrong texts", refusals());
    report
}
