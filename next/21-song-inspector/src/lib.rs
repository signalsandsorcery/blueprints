//! Blueprint 21, the song inspector: what a `.sasplay` song holds, or why it will not play.
//!
//! `runepact-reader` does the work. Its [`open`] checks the whole file and decodes every sound, or refuses the song
//! with one code. This crate only looks at what the reader gives back:
//!
//! - [`transitions`]: every transition the song has, also those its order never uses.
//! - [`missing`]: every way between two scenes that has none.
//! - [`level`]: how loud a sound is.
//! - [`outline`]: a sound's wave as lows and highs, for drawing.
//! - [`plays_for`]: how long the song is when it plays by itself.
//! - [`json::answer`] and [`report::text`]: all of it for a program, and for a person.
//!
//! No sound is played, so there is no audio callback here.

#![forbid(unsafe_code)]

pub mod json;
pub mod report;
#[cfg(not(target_family = "wasm"))]
pub mod selftest;

pub use runepact_reader::{Clip, Code, Edge, Join, Limits, RATE, Refusal, Song, open, open_with};

/// Full level: the largest number a sample of a song can be, as a distance from the middle.
const FULL: f64 = 32_768.0;

/// How loud a sound is. 1 is full level.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Level {
    /// The loudest sample of both channels.
    pub peak: f64,
    /// The average over both channels: the root of the mean of the squares.
    pub rms: f64,
}

/// The level of interleaved samples, as [`Clip::samples`] gives them. A sound of no length is silent.
pub fn level(samples: &[i16]) -> Level {
    let size = |sample: &i16| u64::from(sample.unsigned_abs());
    let peak = samples.iter().map(size).max().unwrap_or(0);
    // An hour of full level adds up to 4 × 10¹⁷, which a u64 holds.
    let squares: u64 = samples
        .iter()
        .map(|sample| size(sample) * size(sample))
        .sum();
    let mean = squares as f64 / samples.len().max(1) as f64;
    Level {
        peak: peak as f64 / FULL,
        rms: mean.sqrt() / FULL,
    }
}

/// One transition of a song: the sound between two scenes, or between a scene and silence.
#[derive(Clone, Copy, Debug)]
pub struct Transition<'a> {
    /// Where it comes from: a scene by its place in [`Song::scenes`], or silence.
    pub from: Edge,
    /// Where it leads.
    pub to: Edge,
    /// Its sound, and where the two scenes stop and start.
    pub join: &'a Join,
    /// Whether it is heard when the song plays by itself, in its order from silence to silence.
    pub heard: bool,
}

/// Every transition the song has: out of silence first, then from each scene; to each scene, then into silence.
///
/// A song says which transition lies between two ends, and has no list of them. So this asks for every pair.
pub fn transitions(song: &Song) -> Vec<Transition<'_>> {
    let scenes = (0..song.scenes.len()).map(Some);
    let from: Vec<Edge> = std::iter::once(None).chain(scenes.clone()).collect();
    let to: Vec<Edge> = scenes.chain(std::iter::once(None)).collect();
    // The song by itself: into its first scene, from each scene to the next, and out of the last.
    let stops = || std::iter::once(None).chain(song.order.iter().copied().map(Some));
    let route: Vec<(Edge, Edge)> = stops().zip(stops().skip(1).chain([None])).collect();

    let pairs = from
        .iter()
        .flat_map(|from| to.iter().map(move |to| (*from, *to)));
    pairs
        .filter_map(|(from, to)| {
            let join = song.join(from, to)?;
            let heard = route.contains(&(from, to));
            Some(Transition {
                from,
                to,
                join,
                heard,
            })
        })
        .collect()
}

/// The ways a listener could choose that the song has no transition for: from one end to another, never to itself. A song
/// can play whole by itself and still lack one.
pub fn missing(song: &Song) -> Vec<(Edge, Edge)> {
    without(song.scenes.len(), |from, to| song.join(from, to).is_some())
}

fn without(scenes: usize, has: impl Fn(Edge, Edge) -> bool) -> Vec<(Edge, Edge)> {
    let ends = || (0..scenes).map(Some).chain([None]);
    ends()
        .flat_map(|from| ends().map(move |to| (from, to)))
        .filter(|(from, to)| from != to && !has(*from, *to))
        .collect()
}

/// A sound of the song by its number: the scenes first, in their order in [`Song::scenes`], then the
/// [`transitions`] in theirs.
pub fn clip(song: &Song, number: usize) -> Option<Clip> {
    match song.scenes.get(number) {
        Some(scene) => Some(scene.clip.clone()),
        None => {
            let transitions = transitions(song);
            let transition = transitions.get(number - song.scenes.len())?;
            Some(transition.join.clip.clone())
        }
    }
}

/// A wave for drawing: the sound in `points` equal parts, and for each the lowest and the highest sample of both
/// channels, so 2 × `points` numbers. 1 is full level. A part that holds no frame is 0 and 0.
pub fn outline(samples: &[i16], points: usize) -> Vec<f32> {
    let frames = samples.len() / 2;
    let start = |point: usize| part_start(point as u64, frames as u64, points as u64);
    let mut outline = Vec::with_capacity(2 * points);
    for point in 0..points {
        let part = &samples[2 * start(point)..2 * start(point + 1)];
        let low = part.iter().copied().min().unwrap_or(0);
        let high = part.iter().copied().max().unwrap_or(0);
        outline.extend([low, high].map(|sample| (f64::from(sample) / FULL) as f32));
    }
    outline
}

/// Where a part of [`outline`] begins. In 64 bits: frames × points does not fit into 32, which is all that a browser's
/// `usize` has.
fn part_start(point: u64, frames: u64, points: u64) -> usize {
    (point * frames / points) as usize
}

/// How many frames sound when the song plays by itself: each transition and then its scene, without the parts of the
/// scene that the transitions replace, then the way into silence and the silence at the end.
pub fn plays_for(song: &Song) -> usize {
    let mut frames = song.final_silence_frames;
    let mut before = None;
    for (place, &scene) in song.order.iter().enumerate() {
        let after = song.order.get(place + 1).copied();
        if let Some(step) = song.step(before, scene, after) {
            frames += step.join.frames.len() + step.scene.frames.len();
        }
        before = Some(scene);
    }
    frames + song.join(before, None).map_or(0, |out| out.clip.frames())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_way_without_a_transition_is_named() {
        let (a, b) = (Some(0), Some(1));
        let all = [(None, a), (None, b), (a, b), (a, None), (b, a), (b, None)];
        assert_eq!(without(2, |from, to| all.contains(&(from, to))), []);
        let but_one = |from, to| all.contains(&(from, to)) && (from, to) != (b, a);
        assert_eq!(without(2, but_one), [(b, a)]);
        assert_eq!(without(2, |_, _| false).len(), all.len());
        assert_eq!(missing(&open(selftest::EXAMPLE).unwrap()), []);
    }
}
