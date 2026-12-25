//! The examination of one plug-in, and the verdict.
//!
//! 1. Play a phrase through it, with no sound card: does it sound, are the samples numbers, how long does it take?
//! 2. Turn a knob, save the sound, and give it to the plug-in in a new process: does the knob stand where it was?
//! 3. Play the phrase with that sound.
//!
//! Every step runs in a process of its own. A plug-in that crashes or hangs ends its process, and the verdict names the
//! step.

use std::fmt;
use std::path::Path;
use std::sync::Arc;
use std::time::{Duration, Instant};

use cantrips::gain::gain_to_db;
use plugin_host::find::{self, Found};
use plugin_host::host::{Host, Knob, News, Setup};
use plugin_host::phrase;
use plugin_host::player::player;
use plugin_host::render::{BLOCK, Rendered, render};
use plugin_host::trouble::Trouble;

/// The sample rate of an examination.
pub const RATE: u32 = 48_000;
/// A plug-in that needs more than this part of a block's time is slow: one more like it, and there is no time left.
pub const SLOW: f64 = 0.5;
/// Louder than this, 24 dB over full scale, is no music any more but a fault, and bad for ears and speakers.
pub const LOUD: f32 = 16.0;
/// How long a plug-in may take to open, and for each answer.
const PATIENCE: Duration = Duration::from_secs(60);

/// Where in the examination something happened.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Step {
    /// Looking into the file.
    Opening,
    /// Playing the phrase.
    Playing,
    /// Turning a knob, saving the sound and loading it again.
    Sound,
    /// Playing the phrase with the loaded sound.
    PlayingAgain,
}

impl fmt::Display for Step {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Step::Opening => "while it was opened",
            Step::Playing => "while it played",
            Step::Sound => "while its sound was saved and loaded",
            Step::PlayingAgain => "while it played with its loaded sound",
        })
    }
}

/// How a plug-in does. The worst thing found is the verdict.
#[derive(Clone, Debug, PartialEq)]
pub enum Verdict {
    /// Nothing wrong.
    Good,
    /// It takes this part of a block's time, more than [`SLOW`].
    Slow(f64),
    /// It lost what was saved: this knob was turned, and is somewhere else after loading.
    Forgets(String),
    /// Its loudest sample, more than [`LOUD`].
    Loud(f32),
    /// It gave no sound at all.
    Silent,
    /// Some of its samples were no numbers.
    NotNumbers(u64),
    /// Its process ended by itself.
    Crashed(Step),
    /// It did not answer in time.
    Hung(Step),
    /// It could not be examined, for this reason.
    Refused(Step, String),
}

impl Verdict {
    /// The one word for lists and counts.
    pub fn word(&self) -> &'static str {
        match self {
            Verdict::Good => "good",
            Verdict::Slow(_) => "slow",
            Verdict::Forgets(_) => "forgets",
            Verdict::Loud(_) => "loud",
            Verdict::Silent => "silent",
            Verdict::NotNumbers(_) => "broken",
            Verdict::Crashed(_) => "crashed",
            Verdict::Hung(_) => "hung",
            Verdict::Refused(..) => "refused",
        }
    }

    fn of(step: Step, trouble: Trouble) -> Verdict {
        match trouble {
            Trouble::Crashed => Verdict::Crashed(step),
            Trouble::Hung => Verdict::Hung(step),
            Trouble::Other(why) => Verdict::Refused(step, why),
        }
    }
}

impl fmt::Display for Verdict {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Verdict::Good => Ok(()),
            Verdict::Slow(part) => write!(
                f,
                "it needs {:.0} % of the time of a block of {BLOCK} frames",
                100.0 * part
            ),
            Verdict::Forgets(knob) => write!(
                f,
                "after saving and loading, the knob \"{knob}\" is somewhere else"
            ),
            Verdict::Loud(peak) => {
                write!(f, "it played {:.0} dB over full scale", gain_to_db(*peak))
            }
            Verdict::Silent => f.write_str("it opens, but gives no sound"),
            Verdict::NotNumbers(n) => write!(f, "{n} of its samples are no numbers"),
            Verdict::Crashed(step) => write!(f, "it crashed {step}"),
            Verdict::Hung(step) => write!(f, "it did not answer {step}"),
            Verdict::Refused(step, why) => write!(f, "{step}: {why}"),
        }
    }
}

/// The result for one plug-in.
#[derive(Clone, Debug)]
pub struct Exam {
    /// The plug-in's name, or its file's when it could not be opened.
    pub name: String,
    /// The verdict.
    pub verdict: Verdict,
    /// What it played, when it did.
    pub played: Option<Played>,
    /// A knob was saved, loaded and looked at. Not every plug-in has one that can be used for this.
    pub compared: bool,
}

/// What was measured while a plug-in played.
#[derive(Clone, Copy, Debug)]
pub struct Played {
    /// The loudest sample.
    pub peak: f32,
    /// The part of a block's time it needs, on average.
    pub load: f64,
}

impl fmt::Display for Exam {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{:<8} {}", self.verdict.word(), self.name)?;
        if self.verdict != Verdict::Good {
            write!(f, ": {}", self.verdict)?;
        } else if let Some(played) = self.played {
            write!(
                f,
                " (loudest {:.1} dB, {:.1} % of a block's time)",
                gain_to_db(played.peak),
                100.0 * played.load
            )?;
            if !self.compared {
                f.write_str("; no knob to compare after loading")?;
            }
        }
        Ok(())
    }
}

/// Examines every plug-in in the file at `path`. `host` is Summoner's host program. Both paths are absolute.
pub fn file(host: &Path, path: &Path) -> Vec<Exam> {
    match find::plug_ins(host, path) {
        Ok(found) => found.iter().map(|one| found_one(host, one)).collect(),
        Err(trouble) => vec![Exam {
            name: path.file_name().map_or_else(
                || path.display().to_string(),
                |n| n.to_string_lossy().into(),
            ),
            verdict: Verdict::of(Step::Opening, trouble),
            played: None,
            compared: false,
        }],
    }
}

fn found_one(host: &Path, found: &Found) -> Exam {
    let setup = Setup {
        program: host.into(),
        plugin: found.plugin.clone(),
        rate: RATE,
        most_frames: BLOCK,
        stand_in: false,
    };
    examine(&found.name, &setup, !found.instrument, None)
}

/// The examination of one plug-in. With `sound`, it starts with that saved sound.
pub fn examine(name: &str, setup: &Setup, effect: bool, sound: Option<Arc<[u8]>>) -> Exam {
    examination(name, setup, effect, sound, true)
}

/// The same examination, made wrong on purpose for the self-test: the saved sound never reaches the second process.
pub fn examine_and_lose_the_sound(name: &str, setup: &Setup, effect: bool) -> Exam {
    examination(name, setup, effect, None, false)
}

fn examination(
    name: &str,
    setup: &Setup,
    effect: bool,
    sound: Option<Arc<[u8]>>,
    load: bool,
) -> Exam {
    let mut exam = Exam {
        name: name.into(),
        verdict: Verdict::Good,
        played: None,
        compared: false,
    };
    exam.verdict = steps(setup, effect, sound, load, &mut exam).unwrap_or_else(|sick| sick);
    exam
}

/// `Err` ends the examination early: what follows would say nothing.
fn steps(
    setup: &Setup,
    effect: bool,
    sound: Option<Arc<[u8]>>,
    load: bool,
    exam: &mut Exam,
) -> Result<Verdict, Verdict> {
    let first = play(setup, effect, sound).map_err(|t| Verdict::of(Step::Playing, t))?;
    let measured = measure(&first);
    exam.played = Some(measured);
    if first.not_numbers > 0 {
        return Err(Verdict::NotNumbers(first.not_numbers));
    }
    if measured.peak == 0.0 {
        return Err(Verdict::Silent);
    }
    if measured.peak > LOUD {
        return Err(Verdict::Loud(measured.peak));
    }
    let kept = save_and_load(setup, load).map_err(|t| Verdict::of(Step::Sound, t))?;
    exam.compared = kept.compared;
    play(setup, effect, Some(kept.sound)).map_err(|t| Verdict::of(Step::PlayingAgain, t))?;
    Ok(match kept.lost {
        Some(knob) => Verdict::Forgets(knob),
        None if measured.load > SLOW => Verdict::Slow(measured.load),
        None => Verdict::Good,
    })
}

fn play(setup: &Setup, effect: bool, sound: Option<Arc<[u8]>>) -> Result<Rendered, Trouble> {
    let notes = phrase::built_in();
    // Half a second more, for a plug-in that answers late.
    let frames = (phrase::length_ms(&notes) + 500) as usize * RATE as usize / 1000;
    render(setup, effect, &phrase::cues(&notes, RATE), frames, sound)
}

fn measure(sound: &Rendered) -> Played {
    let [left, right] =
        [&sound.left, &sound.right].map(|side| cantrips::meter::peak_and_mean_square(side).0);
    Played {
        peak: left.max(right),
        load: sound.block_time.as_secs_f64() * f64::from(RATE) / f64::from(BLOCK),
    }
}

/// A plug-in's saved sound, whether it had a knob to look for, and the knob it lost.
struct Kept {
    sound: Arc<[u8]>,
    compared: bool,
    lost: Option<String>,
}

/// Turns a knob in one process, and looks for it in the next. Without `load`, the next one is not given the sound.
fn save_and_load(setup: &Setup, load: bool) -> Result<Kept, Trouble> {
    let mut first = Open::start(setup)?;
    let knobs = first.ask(|host| host.knobs(PATIENCE))?;
    // One that turns freely and that a song may move, so not a "bypass" or a "panic" switch.
    let knob = knobs.into_iter().find(|k| k.automatable && k.steps == 0);
    if let Some(knob) = &knob {
        // As far away as half its way, and not to an end.
        let to = if knob.value < 0.5 { 0.75 } else { 0.25 };
        first.ask(|host| host.set_knob(knob.id, to, PATIENCE))?;
    }
    let turned = first.stand(&knob)?;
    let sound = first.ask(|host| host.sound(PATIENCE))?;
    first.host.close();

    let mut second = Open::start(setup)?;
    if load {
        second.ask(|host| host.set_sound(&sound, PATIENCE))?;
    }
    let now = second.stand(&knob)?;
    second.host.close();
    let stays = match (turned, now) {
        (Some(saved), Some(loaded)) => (saved - loaded).abs() <= 0.01,
        (saved, loaded) => saved == loaded,
    };
    Ok(Kept {
        sound,
        compared: knob.is_some(),
        lost: knob.filter(|_| !stays).map(|knob| knob.name),
    })
}

/// A plug-in that is open and not played.
struct Open {
    host: Host,
}

impl Open {
    fn start(setup: &Setup) -> Result<Open, Trouble> {
        // No sound card calls this player; the plug-in only answers questions.
        let (_, wires) = player(false);
        let host = Host::open(setup.clone(), wires).map_err(Trouble::Other)?;
        let mut open = Open { host };
        let end = Instant::now() + PATIENCE;
        while Instant::now() < end {
            match open.host.turn(Duration::from_millis(20)) {
                Some(News::Ready { .. }) => return Ok(open),
                Some(news) => return Err(sick(news)),
                None => {}
            }
        }
        Err(Trouble::Hung)
    }

    /// One question. When there is no answer, the news says why.
    fn ask<T>(&mut self, question: impl Fn(&mut Host) -> Result<T, String>) -> Result<T, Trouble> {
        question(&mut self.host).map_err(|why| match self.host.turn(Duration::ZERO) {
            Some(news) => sick(news),
            None => Trouble::Other(why),
        })
    }

    /// Where the knob stands.
    fn stand(&mut self, knob: &Option<Knob>) -> Result<Option<f32>, Trouble> {
        let Some(knob) = knob else { return Ok(None) };
        let knobs = self.ask(|host| host.knobs(PATIENCE))?;
        Ok(knobs.iter().find(|k| k.id == knob.id).map(|k| k.value))
    }
}

fn sick(news: News) -> Trouble {
    match news {
        News::Crashed | News::GivenUp | News::PassedOver => Trouble::Crashed,
        News::Hung => Trouble::Hung,
        other => Trouble::Other(other.to_string()),
    }
}
