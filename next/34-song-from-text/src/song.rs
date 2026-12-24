//! From a tune to a song file: every scene as sound, every transition between two of them, and the passage a listener may
//! repeat.
//!
//! What still rings when a scene ends goes on into the next one. So a transition is the start of the next scene with the
//! ringing of the last one over it:
//!
//! ```text
//!  Verse   ████████████████▓▒░
//!  Chorus                  ████████████████▓▒░
//!  the transition          └──┘ both together, as long as Verse rings
//! ```

use std::fmt;
use std::ops::Range;

use orrery_time::PPQ;
use runepact_writer::{CHANNELS, FADE_FRAMES, Join, QUIET_FRAMES, Song, Stay, quiet_ends};

use crate::band::{Band, Cue, RATE, Sides};
use crate::text::{BAR, Mistake, Tune};

/// Silence after the last note, in frames: a quarter of a second.
pub const REST: usize = RATE as usize / 4;
/// The size of one step of a 16-bit sample, and the loudest one.
const STEP: f32 = 1.0 / 32_768.0;
const LOUDEST: f32 = 32_767.0 * STEP;

/// Why there is no song.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Problem {
    /// A mistake in the text.
    Text(Mistake),
    /// The text is right, and the song it makes is not one to write down.
    Song(String),
}

impl fmt::Display for Problem {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Problem::Text(mistake) => mistake.fmt(f),
            Problem::Song(what) => f.write_str(what),
        }
    }
}

impl From<Mistake> for Problem {
    fn from(mistake: Mistake) -> Problem {
        Problem::Text(mistake)
    }
}

/// A scene as sound.
struct Piece {
    /// Its sound, and after it what rings.
    sound: Sides,
    /// Where the scene ends and the next one begins.
    end: usize,
}

impl Piece {
    /// How many frames it rings.
    fn ring(&self) -> usize {
        self.sound[0].len() - self.end
    }
}

/// A transition, as 16-bit samples.
struct Crossing {
    from: Option<usize>,
    to: Option<usize>,
    samples: Vec<i16>,
}

/// A song that is ready to be written.
pub struct Made {
    tune: Tune,
    scenes: Vec<Vec<i16>>,
    crossings: Vec<Crossing>,
    /// The passage a listener may repeat, and the place in the order where.
    pub stay: Stay,
}

/// Plays every scene by itself and makes every transition. A listener can go from any scene to any other, so there is
/// one for each pair, also for those that the order does not have.
pub fn make(tune: &Tune) -> Result<Made, Problem> {
    let band = Band::new(tune)?;
    let mut pieces = Vec::new();
    for scene in &tune.scenes {
        pieces.push(piece(&band, scene.bars, &band.cues(scene)?)?);
    }
    let name = |scene: usize| &tune.scenes[scene].name;

    // Before anything else: a pair that cannot be joined.
    let pairs = (0..pieces.len()).flat_map(|from| (0..pieces.len()).map(move |to| (from, to)));
    let pairs: Vec<(usize, usize)> = pairs.filter(|(from, to)| from != to).collect();
    for &(from, to) in &pairs {
        let (ring, whole) = (pieces[from].ring(), pieces[to].end);
        if ring > whole {
            return Err(Problem::Song(format!(
                "there is no transition from {0} to {1}: {0} rings for {2:.1} s after its end, and {1} lasts {3:.1} s. \
                 Give {1} more bars, or end the last notes of {0} sooner.",
                name(from),
                name(to),
                seconds(ring),
                seconds(whole),
            )));
        }
    }

    let mut crossings = Vec::new();
    let mut loud = Loudest::default();
    for (at, piece) in pieces.iter().enumerate() {
        loud.look(&piece.sound, || (at, None));
    }
    for (from, to) in pairs {
        let both = together(&pieces[from], &pieces[to]);
        loud.look(&both, || (from, Some(to)));
        crossings.push(Crossing {
            from: Some(from),
            to: Some(to),
            samples: steps(&both),
        });
    }
    if let Some(what) = loud.too_loud(&band) {
        return Err(Problem::Song(what));
    }

    let mut scenes: Vec<Vec<i16>> = pieces.iter().map(|piece| steps(&piece.sound)).collect();
    for (at, (piece, samples)) in pieces.iter().zip(&scenes).enumerate() {
        // The first scene begins as it is, and the last one rings until it is still.
        let (head, tail) = (FADE_FRAMES * CHANNELS, piece.end * CHANNELS);
        crossings.push(Crossing {
            from: None,
            to: Some(at),
            samples: samples[..head].to_vec(),
        });
        crossings.push(Crossing {
            from: Some(at),
            to: None,
            samples: samples[tail..].to_vec(),
        });
    }
    let stay = stay(&band, &pieces)?;
    quiet_ends(&mut scenes[tune.order[stay.place]], &stay.frames);
    Ok(Made {
        tune: tune.clone(),
        scenes,
        crossings,
        stay,
    })
}

impl Made {
    /// How many frames the song lasts, in its own order and with the silence at its end.
    pub fn frames(&self) -> u64 {
        // How long a scene rings after its end: that is its way out.
        let ring = |scene: usize| {
            let out = |c: &&Crossing| c.from == Some(scene) && c.to.is_none();
            let out = self.crossings.iter().find(out);
            out.map_or(0, |c| c.samples.len())
        };
        let samples = self
            .tune
            .order
            .iter()
            .map(|&scene| self.scenes[scene].len() - ring(scene));
        let last = self.tune.order.last().map_or(0, |&scene| ring(scene));
        ((samples.sum::<usize>() + last) / CHANNELS + REST) as u64
    }

    /// The file. `id` is the song's name for programs: see [`id`].
    pub fn write(&self, id: &str) -> Result<Vec<u8>, Problem> {
        let ids: Vec<String> = (1..=self.scenes.len())
            .map(|n| format!("scene-{n}"))
            .collect();
        let parts = self.tune.scenes.iter().zip(&self.scenes).zip(&ids);
        let song = Song {
            id,
            scenes: parts
                .map(|((scene, samples), id)| runepact_writer::Scene {
                    id,
                    name: &scene.name,
                    bpm: self.tune.tempo,
                    samples,
                })
                .collect(),
            order: self.tune.order.clone(),
            joins: (self.crossings.iter())
                .map(|crossing| Join {
                    from: crossing.from,
                    to: crossing.to,
                    samples: &crossing.samples,
                    trim: crossing.samples.len() / CHANNELS,
                })
                .collect(),
            stay: self.stay.clone(),
            final_silence_frames: REST,
        };
        runepact_writer::write(&song).map_err(|error| Problem::Song(error.to_string()))
    }
}

/// A song's name for programs, from the name of its file: lowercase letters, digits and hyphens.
pub fn id(name: &str) -> String {
    let letters = name.chars().map(|c| match c.to_ascii_lowercase() {
        c if c.is_ascii_alphanumeric() => c,
        _ => '-',
    });
    let id: String = letters.take(24).collect();
    match id.trim_matches('-') {
        "" | "silence" => "song".into(),
        id => id.into(),
    }
}

fn seconds(frames: usize) -> f64 {
    frames as f64 / f64::from(RATE)
}

/// Plays one scene and lets it ring until nothing of it is left in a 16-bit sample.
fn piece(band: &Band<'_>, bars: i64, cues: &[Cue]) -> Result<Piece, Problem> {
    let end = band.frame(bars * BAR);
    let mut sound = band.play(cues, end)?;
    let heard = |side: &Vec<f32>| side.iter().rposition(|s| s.abs() >= STEP / 2.0);
    let last = sound.iter().filter_map(heard).max().map_or(0, |at| at + 1);
    // A song counts the length of a sound in ticks of its own, 960 to a beat. So the ringing lasts until the next one.
    let ticks = band.tick(last.max(end + FADE_FRAMES)) as u64;
    let until = band.frame(ticks.next_multiple_of(PPQ as u64 / 960) as i64);
    for side in &mut sound {
        side.resize(until, 0.0);
    }
    Ok(Piece { sound, end })
}

/// The start of a scene with the ringing of the one before it.
fn together(from: &Piece, to: &Piece) -> Sides {
    let side = |side: usize| {
        let ringing = &from.sound[side][from.end..];
        (ringing.iter().zip(&to.sound[side]))
            .map(|(ring, start)| ring + start)
            .collect()
    };
    [side(0), side(1)]
}

/// Left and right in turn, as 16-bit samples.
pub fn steps(sound: &Sides) -> Vec<i16> {
    (sound[0].iter().zip(&sound[1]))
        .flat_map(|(left, right)| [left, right].map(|s| (s / STEP).round() as i16))
        .collect()
}

/// The loudest sample so far, and where: the scene it is in, or the two that a transition joins.
#[derive(Default)]
struct Loudest {
    level: f32,
    frame: usize,
    scenes: (usize, Option<usize>),
}

impl Loudest {
    fn look(&mut self, sound: &Sides, scenes: impl Fn() -> (usize, Option<usize>)) {
        for side in sound {
            for (frame, sample) in side.iter().enumerate() {
                if sample.abs() > self.level {
                    (self.level, self.frame, self.scenes) = (sample.abs(), frame, scenes());
                }
            }
        }
    }

    /// What to say if it does not fit into a file.
    fn too_loud(&self, band: &Band<'_>) -> Option<String> {
        if self.level <= LOUDEST {
            return None;
        }
        let scene = |at: usize| &band.tune().scenes[at];
        // The frame's own beat: the last one that is not after it.
        let beat = (band.tick(self.frame + 1) - 1) / (BAR / 4);
        let place = match self.scenes {
            (from, Some(to)) => format!(
                "where {} goes over into {}",
                scene(from).name,
                scene(to).name
            ),
            (at, None) if beat >= scene(at).bars * 4 => format!("after {}", scene(at).name),
            (at, None) => format!(
                "in {}, bar {}, beat {}",
                scene(at).name,
                beat / 4 + 1,
                beat % 4 + 1
            ),
        };
        let over = 20.0 * (self.level / LOUDEST).log10();
        Some(format!(
            "the song is too loud by {:.1} dB, most of all {place}. Turn its tracks down, as in: track bass saw -6",
            (over * 10.0).ceil() / 10.0
        ))
    }
}

/// Finds the passage a listener may repeat: 32, 16, 8, 4, 2 bars or 1, else two beats or one, whatever fits between a
/// scene's transitions. It begins and ends where the sound is quietest, because its two ends are made silent.
fn stay(band: &Band<'_>, pieces: &[Piece]) -> Result<Stay, Problem> {
    let beat = BAR / 4;
    let beats = [128, 64, 32, 16, 8, 4, 2, 1];
    for frames in beats.map(|count| band.frame(count * beat)) {
        for (place, &scene) in band.tune().order.iter().enumerate() {
            let others = pieces.iter().enumerate().filter(|(at, _)| *at != scene);
            let reach = others.map(|(_, other)| other.ring()).max();
            let first = reach.unwrap_or(0).max(FADE_FRAMES) + QUIET_FRAMES;
            let last = pieces[scene].end.saturating_sub(QUIET_FRAMES);
            if first + frames <= last {
                let start = quietest(&pieces[scene].sound, first..last - frames + 1, frames);
                return Ok(Stay {
                    place,
                    frames: start..start + frames,
                });
            }
        }
    }
    Err(Problem::Song(
        "no scene has a beat of its own between its transitions. Give a scene more bars.".into(),
    ))
}

/// Of these starts, a millisecond apart, the one where a passage of so many frames has the quietest ends.
fn quietest(sound: &Sides, starts: Range<usize>, frames: usize) -> usize {
    const HOP: usize = RATE as usize / 1_000;
    let level = |middle: usize| {
        let around = middle.saturating_sub(QUIET_FRAMES)..middle + QUIET_FRAMES;
        let sides = sound.iter().flat_map(|side| &side[around.clone()]);
        sides.fold(0.0f32, |level, sample| level.max(sample.abs()))
    };
    let ends = |start: usize| level(start).max(level(start + frames - 1));
    let best = starts.step_by(HOP).map(|start| (ends(start), start));
    best.min_by(|a, b| a.0.total_cmp(&b.0))
        .map_or(0, |(_, start)| start)
}
