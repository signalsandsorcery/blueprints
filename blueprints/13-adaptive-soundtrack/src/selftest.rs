//! The self-test: the whole engine, run with no audio device, and proof of what it rendered.
//!
//! Where a frame matters, the song is not the app's own but one made of clicks: each file is silent but for one loud
//! frame, its first. So the output itself says on which frame a place or a bridge began.

use std::sync::Arc;

use aethergate::Offline;
use blueprint_testkit::{
    AllocWatch, Outcome, Report, check_ceiling, check_fingerprint, check_identical, check_null,
    check_same, check_silent, check_zero, db, fingerprint, from_db, largest_step, rms,
};
use orrery_time::PPQ;
use wayfinder::{DirectorAction, SegmentRef};

use crate::engine::{self, Control, Mixer, Report as Heard};
use crate::music;
use crate::score::Score;
use crate::song::{Song, Sound};

const RATE: u32 = 48_000;
const BLOCK: usize = 256;

type Scenario = fn(&mut Report) -> Result<(), String>;

/// Run every scenario and return the report.
pub fn run() -> Report {
    let scenarios: [(&str, Scenario); 8] = [
        ("on the frame", on_the_frame),
        ("a thousand changes of mind", many_minds),
        ("no click", no_click),
        ("danger", danger),
        ("pause", pause),
        ("the music", the_music),
        ("two mixers", two_mixers),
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

/// Numbers that are the same every time.
struct Dice(u32);

impl Dice {
    fn below(&mut self, most: u32) -> u32 {
        self.0 = self.0.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        ((u64::from(self.0) * u64::from(most)) >> 32) as u32
    }
}

fn song() -> Result<Song, String> {
    Song::parse(music::MANIFEST)
}

/// The app's own sounds.
fn own_sounds(song: &Song) -> Result<Vec<Arc<Sound>>, String> {
    let read = |name: &String| {
        let made = name.strip_suffix(".wav").and_then(music::file);
        let bytes = made.ok_or_else(|| format!("{name} was not made"))?;
        Sound::read(&bytes).map(Arc::new)
    };
    song.files.iter().map(read).collect()
}

/// Another sound for every file: `make` gets the file's name and gives its samples.
fn sounds(song: &Song, make: impl Fn(&str) -> Vec<f32>) -> Vec<Arc<Sound>> {
    let one = |name: &String| {
        let samples = make(name);
        let mut sound = Sound::with_room(RATE, 1, samples.len());
        sound.push([&samples, &samples]);
        Arc::new(sound)
    };
    song.files.iter().map(one).collect()
}

/// A low tone that begins softly and does not end.
fn hum(level: f64) -> Vec<f32> {
    let wave = std::f64::consts::TAU * 110.0 / f64::from(RATE);
    (0..30 * RATE)
        .map(|n| {
            let n = f64::from(n);
            (level * (n / 2_400.0).min(1.0) * (n * wave).sin()) as f32
        })
        .collect()
}

/// The engine with no device, and everything it has rendered so far.
struct Rig {
    renderer: Offline,
    control: Control,
    left: Vec<f32>,
    right: Vec<f32>,
    heard: Vec<Heard>,
    scratch: Vec<f32>,
}

impl Rig {
    fn new(mixer: Mixer, song: Song, sounds: &[Arc<Sound>]) -> Result<Rig, String> {
        let (renderer, mut control) = engine::offline(mixer, RATE, BLOCK as u32)?;
        control.load(song, sounds)?;
        control.play();
        Ok(Rig {
            renderer,
            control,
            left: Vec::new(),
            right: Vec::new(),
            heard: Vec::new(),
            scratch: vec![0.0; 2 * BLOCK],
        })
    }

    /// Render up to output frame `until`, in blocks of these sizes.
    fn render_to(&mut self, until: usize, sizes: &[usize]) {
        for size in sizes.iter().cycle() {
            let left = until.saturating_sub(self.left.len());
            if left == 0 {
                break;
            }
            self.control.tick();
            let block = &mut self.scratch[..2 * left.min(*size)];
            self.renderer.render(block);
            for frame in block.as_chunks::<2>().0 {
                self.left.push(frame[0]);
                self.right.push(frame[1]);
            }
            while let Some(heard) = self.control.report() {
                self.heard.push(heard);
            }
        }
    }

    fn seconds(&mut self, seconds: f64) {
        let until = self.left.len() + (seconds * f64::from(RATE)) as usize;
        self.render_to(until, &[BLOCK]);
    }

    fn trouble(&self) -> Outcome {
        check_zero("cues refused or late", self.control.trouble())
    }
}

/// The frames of so many bars of a place, in whole numbers and without the tempo map: a bar has `length ÷ 8` ticks.
fn bars(song: &Song, place: usize, count: u64) -> u64 {
    let place = &song.places[place];
    let quarters_by_ticks = count * place.length as u64 / 8;
    let per_minute = place.bpm as u64 * PPQ as u64;
    (quarters_by_ticks * 60 * u64::from(RATE)).div_ceil(per_minute)
}

/// Whether so many frames are a whole number of bars of a place, and how many.
fn whole_bars(song: &Song, place: usize, frames: u64) -> Option<u64> {
    (0..=8).find(|count| bars(song, place, *count) == frames)
}

/// Whether everything that began did so where a musician would expect it.
fn musical(song: &Song, begun: &[Begun]) -> Outcome {
    let (mut early, mut rounds, mut bridges) = (0, 0, 0);
    for pair in begun.windows(2) {
        let [(place, bridge, from), (next, to_bridge, to)] = pair else {
            continue;
        };
        let long = to - from;
        let expected = match (bridge, to_bridge) {
            // A bridge is one bar, and then its place begins.
            (true, false) => next == place && long == bars(song, *place, 1),
            // A round is eight bars, and then the same place begins again.
            (false, false) => next == place && long == bars(song, *place, 8),
            // A place is left on a bar.
            (false, true) => whole_bars(song, *place, long).is_some_and(|count| count > 0),
            (true, true) => false,
        };
        if !expected {
            return Err(format!("after {pair:?}: {long} frames"));
        }
        rounds += u32::from(!bridge && !to_bridge);
        bridges += u32::from(*bridge);
        early += u32::from(!bridge && *to_bridge && long < bars(song, *place, 8));
    }
    if bridges == 0 {
        return Err("nothing changed".into());
    }
    Ok(format!(
        "{bridges} changes, {early} of them before the end of a round, and {rounds} whole rounds"
    ))
}

/// A place or a bridge that began: its place, whether it is the bridge to it, and the frame.
type Begun = (usize, bool, u64);

/// Five minutes with thirty wishes, and everything that began in them.
fn walk(song: &Song, sounds: &[Arc<Sound>]) -> Result<(Rig, Vec<Begun>), String> {
    let mut rig = Rig::new(Mixer::Graph, song.clone(), sounds)?;
    // The filter wide open: then a click comes out as one large frame and hardly anything after it.
    rig.control.danger(1.0);
    rig.seconds(1.0);
    let mut dice = Dice(5);
    for _ in 0..30 {
        rig.control.go(dice.below(4) as usize);
        rig.seconds(1.0 + f64::from(dice.below(9_000)) / 1_000.0);
    }
    let mut begun: Vec<Begun> = Vec::new();
    for heard in &rig.heard {
        let one = (heard.place, heard.bridge, heard.since);
        if begun.last() != Some(&one) {
            begun.push(one);
        }
    }
    Ok((rig, begun))
}

/// Whether the clicks in the output are on the frames that were reported.
fn heard_where_told(rig: &Rig, begun: &[Begun]) -> Outcome {
    // Loud after a hundredth of a second with nothing as loud.
    let mut quiet = usize::MAX / 2;
    let mut onsets = Vec::new();
    for (n, x) in rig.left.iter().enumerate() {
        quiet += 1;
        if x.abs() > 0.3 {
            if quiet > 480 {
                onsets.push(n as u64);
            }
            quiet = 0;
        }
    }
    let told: Vec<u64> = begun.iter().map(|(_, _, at)| *at).collect();
    // The first round begins before the filter is open, so its click is small.
    check_same("frames", &onsets, told.get(1..).unwrap_or_default())
}

/// A file that clicks on this frame.
fn click(on: usize) -> Vec<f32> {
    let mut samples = vec![0.0; 8];
    samples[on] = 0.9;
    samples
}

/// A song of clicks: what the ear gets begins on the frames the reports name, and those are bars.
fn on_the_frame(report: &mut Report) -> Result<(), String> {
    let song = song()?;
    // Only one layer of each place clicks, so that no two clicks fall together.
    let clicks = |name: &str| name.ends_with("-tune.wav") || name.starts_with("to-");
    let good = sounds(
        &song,
        |name| {
            if clicks(name) { click(0) } else { vec![0.0; 8] }
        },
    );
    let (rig, begun) = walk(&song, &good)?;
    report.check(
        "every place and bridge is heard on the frame that is reported",
        heard_where_told(&rig, &begun),
    );
    report.check("and all of them are bars", musical(&song, &begun));
    let mut late = Vec::new();
    let mut announced = 0;
    for pair in rig.heard.windows(2) {
        if let Some((to, at)) = pair[0].leaving
            && pair[1].bridge
            && !pair[0].bridge
        {
            announced += 1;
            if (pair[1].place, pair[1].since) != (to, at) {
                late.push(pair[1]);
            }
        }
    }
    let text = format!("{announced} announced, {} otherwise", late.len());
    report.check(
        "every change comes on the frame it was announced for",
        if late.is_empty() && announced > 10 {
            Ok(text)
        } else {
            Err(text)
        },
    );
    report.check("nothing refused", rig.trouble());

    // The deliberate break. One bridge of four sounds a single frame late: about 20 millionths of a second.
    let broken = sounds(&song, |name| match clicks(name) {
        true => click(usize::from(name == "to-keep.wav")),
        false => vec![0.0; 8],
    });
    let (rig, begun) = walk(&song, &broken)?;
    report.check(
        "a bridge that is one frame late is noticed",
        match heard_where_told(&rig, &begun) {
            Ok(text) => Err(format!("it was not: {text}")),
            Err(text) => Ok(text),
        },
    );
    Ok(())
}

/// The score alone, for a day of play: wishes at any time, also on bridges and just before a bar.
fn many_minds(report: &mut Report) -> Result<(), String> {
    let song = song()?;
    let mut score = Score::new(RATE, song.directions(RATE, |_, _| 0, |_| 0)?);
    let mut dice = Dice(11);
    let mut begun = Vec::new();
    let mut now = 0;
    let mut wrong = 0;
    for _ in 0..1_000 {
        score.wish(dice.below(4) as usize);
        let until = now + u64::from(dice.below(12 * RATE));
        while now < until {
            now += u64::from(1 + dice.below(8_192));
            let planned = score.leaving();
            score.advance(now, |action| {
                let DirectorAction::StartSegment {
                    segment, at_frame, ..
                } = *action
                else {
                    return;
                };
                begun.push(match segment {
                    SegmentRef::Theme(id) => (id.0 as usize, false, at_frame),
                    SegmentRef::Bridge(id) => {
                        // The app counted this frame before the director was asked.
                        wrong += u64::from(planned.map(|plan| plan.at) != Some(at_frame));
                        (song.bridges[id.0 as usize].to, true, at_frame)
                    }
                });
            });
        }
    }
    report.check(
        "a thousand wishes at any time never cut a bar",
        musical(&song, &begun),
    );
    report.check(
        "the director leaves on the frame the app counted",
        check_zero("other frames", wrong),
    );
    Ok(())
}

/// With a steady tone in every file, a cut would be a step far larger than any in the tone.
fn no_click(report: &mut Report) -> Result<(), String> {
    let song = song()?;
    let tones = sounds(&song, |_| hum(0.1));
    let mut rig = Rig::new(Mixer::Graph, song, &tones)?;
    for place in [1, 3, 2, 0, 1] {
        rig.seconds(4.3);
        rig.control.go(place);
        rig.control.danger(if place % 2 == 0 { 1.0 } else { 0.0 });
    }
    rig.seconds(4.0);
    let (step, at) = largest_step(&rig.left);
    // Four layers that come in, four that go, and the echo, each with the steepest step of the tone.
    let most = 9.0 * 0.1 * std::f32::consts::TAU * 110.0 / RATE as f32;
    let text = format!(
        "the largest step is {step:.4} at frame {at}; the tones alone could give {most:.4}"
    );
    report.check(
        "five changes and the danger dial make no click",
        if step > 0.0 && step <= most {
            Ok(text)
        } else {
            Err(text)
        },
    );
    Ok(())
}

/// The layer of danger is silent without danger, and as loud as the dial says with it.
fn danger(report: &mut Report) -> Result<(), String> {
    let song = song()?;
    let tones = sounds(&song, |name| {
        if name.ends_with("-danger.wav") {
            hum(0.4)
        } else {
            vec![0.0; 8]
        }
    });
    let mut rig = Rig::new(Mixer::Graph, song, &tones)?;
    let second = |rig: &mut Rig, value: f32| -> f64 {
        rig.control.danger(value);
        // The dial takes a moment, and then the echo still has the level from before.
        rig.seconds(5.0);
        let from = rig.left.len() - RATE as usize / 2;
        rms(&rig.left[from..])
    };
    rig.seconds(1.0);
    report.check(
        "no danger: silence",
        check_silent(&rig.left, 0..rig.left.len()),
    );
    let (full, half) = (second(&mut rig, 1.0), second(&mut rig, 0.5));
    let text = format!("{:.2} dB below the full level", db(full / half));
    report.check(
        "half the danger is half the level",
        if full > 0.05 && (full / half - 2.0).abs() < 0.04 {
            Ok(text)
        } else {
            Err(text)
        },
    );
    let none = second(&mut rig, 0.0);
    let text = format!("{:.0} dB below the full level", db(full / none.max(1e-12)));
    report.check(
        "and it goes again",
        if none < full * from_db(-50.0) {
            Ok(text)
        } else {
            Err(text)
        },
    );
    Ok(())
}

/// A pause is silence, and after it the music goes on where it stood.
fn pause(report: &mut Report) -> Result<(), String> {
    let song = song()?;
    let sounds = own_sounds(&song)?;
    let mut whole = Rig::new(Mixer::Graph, song.clone(), &sounds)?;
    let mut rig = Rig::new(Mixer::Graph, song, &sounds)?;
    for rig in [&mut whole, &mut rig] {
        rig.control.go(1);
        rig.render_to(100 * BLOCK, &[BLOCK]);
    }
    whole.seconds(9.0);
    rig.control.pause();
    rig.seconds(2.0);
    // Two blocks at most until it stands: then nothing at all.
    let stood = 100 * BLOCK + 480;
    report.check(
        "a pause is silent",
        check_silent(&rig.left, stood..rig.left.len()),
    );
    let resumed = rig.left.len();
    rig.control.play();
    rig.seconds(9.0);
    let count = 8 * RATE as usize;
    report.check(
        "after it the music goes on, bit for bit, also over the next change",
        check_identical(
            &rig.left[resumed + 480..resumed + 480 + count],
            &whole.left[stood + 480..stood + 480 + count],
        ),
    );
    let first = |rig: &Rig| rig.heard.iter().find(|h| h.bridge).map(|h| h.since);
    let shift = first(&rig).zip(first(&whole)).map(|(a, b)| a - b);
    report.check(
        "and the reports know of it",
        check_same("shift", &[shift], &[Some((resumed - stood) as u64)]),
    );
    Ok(())
}

/// The app's own music: the same files everywhere, no place too loud, and no two the same.
fn the_music(report: &mut Report) -> Result<(), String> {
    let song = song()?;
    let mut all = Vec::new();
    for name in &song.files {
        let made = name.strip_suffix(".wav").and_then(music::part);
        for channel in made.ok_or("a file was not made")? {
            all.extend(channel);
        }
    }
    report.note("frames made", all.len().to_string());
    report.check(
        "the files are the same on every platform",
        check_fingerprint(&all, FINGERPRINT)
            .map_err(|e| format!("{e} (now {:#x})", fingerprint(&all))),
    );
    let sounds = own_sounds(&song)?;
    for place in 0..song.places.len() {
        let mut one = song.clone();
        one.first = place;
        let name = one.places[place].name.clone();
        let mut rig = Rig::new(Mixer::Graph, one, &sounds)?;
        rig.seconds(6.0);
        let calm = rms(&rig.left[RATE as usize..]);
        rig.control.danger(1.0);
        rig.seconds(6.0);
        let wild = rms(&rig.left[7 * RATE as usize..]);
        report.check(
            format!("{name}: under the ceiling"),
            check_ceiling(&rig.left, from_db(-1.0) as f32)
                .and(check_ceiling(&rig.right, from_db(-1.0) as f32)),
        );
        let text = format!("{:.1} dB calm, {:.1} dB with danger", db(calm), db(wild));
        report.check(
            format!("{name}: as loud as music, and danger adds to it"),
            if (-32.0..-9.0).contains(&db(calm)) && wild > calm {
                Ok(text)
            } else {
                Err(text)
            },
        );
    }
    Ok(())
}

/// All files together. Measured once and written down here.
const FINGERPRINT: u64 = 0x456f_e907_eaa1_3929;

/// The graph and the mixer by hand give the same sound, whatever the size of the blocks.
fn two_mixers(report: &mut Report) -> Result<(), String> {
    let song = song()?;
    let sounds = own_sounds(&song)?;
    let play = |mixer, sizes: &[usize]| -> Result<Rig, String> {
        let mut rig = Rig::new(mixer, song.clone(), &sounds)?;
        for place in [3, 2, 1, 0] {
            rig.control.go(place);
            // 7 s is long enough for a bar and a bridge anywhere.
            let until = rig.left.len() + 7 * RATE as usize;
            rig.render_to(until, sizes);
        }
        Ok(rig)
    };
    let graph = play(Mixer::Graph, &[BLOCK])?;
    let plain = play(Mixer::Plain, &[BLOCK])?;
    report.check(
        "28 seconds with four changes: the graph is the mixer by hand",
        check_null(&graph.left, &plain.left, -110.0).and(check_null(
            &graph.right,
            &plain.right,
            -110.0,
        )),
    );
    report.check(
        "and both report the same",
        check_same("reports", &graph.heard, &plain.heard),
    );
    let ragged = play(Mixer::Graph, &[1, 100, 37, 128, 255])?;
    report.check(
        "ragged blocks change nothing",
        check_identical(&graph.left, &ragged.left),
    );
    report.check("nothing refused", graph.trouble().and(ragged.trouble()));
    Ok(())
}

/// Two minutes of walking about ask for no memory, on either side of the engine.
fn allocations(report: &mut Report) -> Result<(), String> {
    let song = song()?;
    let sounds = own_sounds(&song)?;
    let (mut renderer, mut control) = engine::offline(Mixer::Graph, RATE, BLOCK as u32)?;
    control.load(song, &sounds)?;
    control.play();
    let mut block = vec![0.0; 2 * BLOCK];
    let mut round = |control: &mut Control| {
        control.tick();
        renderer.render(&mut block);
        std::iter::from_fn(|| control.report()).count()
    };
    // The first turn of the dial makes the director's list of actions.
    control.danger(0.1);
    for _ in 0..50 {
        round(&mut control);
    }
    let watch = AllocWatch::start();
    let mut dice = Dice(3);
    let mut heard = 0;
    for n in 0..120 * RATE as usize / BLOCK {
        if n % 150 == 0 {
            control.go(dice.below(4) as usize);
        }
        if n % 10 == 0 {
            control.danger(dice.below(1_000) as f32 / 1_000.0);
        }
        heard += round(&mut control);
    }
    report.check(
        "two minutes of walking about ask for no memory",
        watch.check_none(),
    );
    let text = format!("{heard} reports");
    report.check(
        "and much happened",
        if heard > 60 { Ok(text) } else { Err(text) },
    );
    report.check(
        "nothing refused",
        check_zero("cues refused or late", control.trouble()),
    );
    Ok(())
}
