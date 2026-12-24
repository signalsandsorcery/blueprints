//! The arrangement: clips on tracks, and the sound of all of them together.
//!
//! ```text
//!  track 1   ├── drums ──┤├── drums ──┤
//!  track 2        ├── chords ──╳── strings ──┤      ╳ two clips overlap: one fades into the other
//! ```
//!
//! Each clip is a `cantrips` [`Clip`]: some frames of a sound, a level and two fades. Here it gets a place in time and a
//! track. [`Arrangement::read`] adds up what sounds at a moment. It needs no state: the engine plays with it and the file
//! is saved with it, so what is saved is what was heard.

use std::sync::Arc;

use cantrips::clip::{Clip, Fade};

use crate::sound::Sound;

/// The tracks.
pub const TRACKS: usize = 5;
/// The shortest clip, in frames.
pub const SHORTEST: usize = 480;
/// The most clips.
pub const MOST_CLIPS: usize = 1_000;
/// The last frame a clip can reach: an hour at 192 kHz.
pub const LAST_FRAME: usize = 3_600 * 192_000;
/// Numbers for each clip in [`Arrangement::pack`].
const NUMBERS: usize = 11;

/// A clip on a track.
#[derive(Clone, Debug, PartialEq)]
pub struct Placed {
    /// The number it is known by. 0 is none.
    pub id: u32,
    /// Its track, from 0.
    pub track: usize,
    /// The frame it begins on.
    pub start: usize,
    /// What is heard.
    pub clip: Clip<Arc<Sound>>,
}

impl Placed {
    /// The frame after its last one.
    pub fn end(&self) -> usize {
        self.start + self.clip.frames
    }

    /// The same clip cut before frame `at` of the timeline. `None` if `at` is not inside it.
    pub fn split(&self, at: usize) -> Option<(Placed, Placed)> {
        let (first, second) = self.clip.split(at.checked_sub(self.start)?)?;
        let part = |start, clip| Placed {
            start,
            clip,
            ..self.clone()
        };
        Some((part(self.start, first), part(at, second)))
    }
}

/// Everything on the timeline.
#[derive(Clone, Debug, Default)]
pub struct Arrangement {
    clips: Vec<Placed>,
    /// The same clips with the fades that they have where they overlap.
    heard: Vec<Placed>,
}

impl PartialEq for Arrangement {
    fn eq(&self, other: &Arrangement) -> bool {
        self.clips == other.clips
    }
}

impl Arrangement {
    /// These clips. They are put in order: by track, and then by time.
    pub fn new(mut clips: Vec<Placed>) -> Arrangement {
        clips.sort_by_key(|placed| (placed.track, placed.start, placed.id));
        let mut heard = clips.clone();
        for next in 1..heard.len() {
            let (before, after) = heard.split_at_mut(next);
            let (Some(one), Some(two)) = (before.last_mut(), after.first_mut()) else {
                continue;
            };
            if one.track != two.track || one.end() <= two.start {
                continue;
            }
            // They overlap. The one that begins earlier falls exactly as the other rises, and is over with it: also if it
            // is so long that it would come out again behind the other.
            let both = one.end().min(two.end()) - two.start;
            let keep = two.start + both - one.start;
            if let Some(clip) = one.clip.part(0..keep) {
                one.clip = clip;
            }
            // Two parts of one sound that lie as they do in the sound are the same there. Straight lines leave that as it is.
            // Different sounds would be too quiet in the middle of them.
            let origin = |c: &Placed| c.start as isize - c.clip.from as isize;
            let same =
                Arc::ptr_eq(&one.clip.source, &two.clip.source) && origin(one) == origin(two);
            let fade = if same {
                Fade::over(both)
            } else {
                Fade::equal_power(both)
            };
            (one.clip.fade_out, two.clip.fade_in) = (fade, fade);
        }
        Arrangement { clips, heard }
    }

    /// The clips, by track and then by time.
    pub fn clips(&self) -> &[Placed] {
        &self.clips
    }

    /// The same clips as they are heard: with the fades they have where they overlap.
    pub fn heard(&self) -> &[Placed] {
        &self.heard
    }

    /// A clip by its number.
    pub fn clip(&self, id: u32) -> Option<&Placed> {
        self.clips.iter().find(|placed| placed.id == id)
    }

    /// Whether a clip can be cut before frame `at` and sound as before. Not where it fades into another one: each part
    /// would need its own share of that fade.
    pub fn can_cut(&self, id: u32, at: usize) -> bool {
        let Some(heard) = self.heard.iter().find(|placed| placed.id == id) else {
            return false;
        };
        let other = |c: &&Placed| c.track == heard.track && c.id != id;
        let mut others = self.clips.iter().filter(other);
        heard.start < at && at < heard.end() && !others.any(|c| (c.start..c.end()).contains(&at))
    }

    /// The frame after the last clip.
    pub fn frames(&self) -> usize {
        self.clips.iter().map(Placed::end).max().unwrap_or(0)
    }

    /// The sound from frame `at` on, one slice for each side. It allocates nothing, so the audio thread can call it.
    pub fn read(&self, at: usize, left: &mut [f32], right: &mut [f32]) {
        left.fill(0.0);
        right.fill(0.0);
        for placed in &self.heard {
            let from = at as isize - placed.start as isize;
            placed.clip.mix(from, &mut [&mut *left, &mut *right]);
        }
    }

    /// Write clips as numbers. The sounds are named by their number and stay where they are.
    pub fn pack(clips: &[Placed], out: &mut Vec<f64>) {
        out.clear();
        for Placed {
            id,
            track,
            start,
            clip,
        } in clips
        {
            let Clip {
                fade_in, fade_out, ..
            } = clip;
            out.extend([f64::from(*id), *track as f64, *start as f64]);
            out.extend([f64::from(clip.source.id), clip.from as f64]);
            out.extend([clip.frames as f64, f64::from(clip.gain)]);
            out.extend([fade_in.length as f64, fade_in.beyond as f64]);
            out.extend([fade_out.length as f64, fade_out.beyond as f64]);
        }
    }

    /// Read such numbers. `None` if they are not whole clips, or a sound is missing.
    pub fn unpack(numbers: &[f64], sounds: &[Arc<Sound>]) -> Option<Arrangement> {
        let (clips, rest) = numbers.as_chunks::<NUMBERS>();
        if !rest.is_empty() {
            return None;
        }
        let read = |n: &[f64; NUMBERS]| {
            let whole = |at: usize| n[at] as usize;
            let source = sounds.iter().find(|sound| f64::from(sound.id) == n[3])?;
            Some(Placed {
                id: n[0] as u32,
                track: whole(1),
                start: whole(2),
                clip: Clip {
                    source: Arc::clone(source),
                    from: whole(4),
                    frames: whole(5),
                    backwards: false,
                    gain: n[6] as f32,
                    fade_in: Fade {
                        beyond: whole(8),
                        ..Fade::over(whole(7))
                    },
                    fade_out: Fade {
                        beyond: whole(10),
                        ..Fade::over(whole(9))
                    },
                },
            })
        };
        clips
            .iter()
            .map(read)
            .collect::<Option<_>>()
            .map(Arrangement::new)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sound(frames: usize) -> Arc<Sound> {
        let samples = vec![1.0; frames];
        let mut sound = Sound::with_room(48_000, 1, frames);
        sound.push([&samples, &samples]);
        Arc::new(sound)
    }

    fn placed(id: u32, track: usize, start: usize, sound: &Arc<Sound>) -> Placed {
        Placed {
            id,
            track,
            start,
            clip: Clip::whole(Arc::clone(sound)),
        }
    }

    fn read(arrangement: &Arrangement) -> Vec<f32> {
        let mut out = [vec![0.0; 3_000], vec![0.0; 3_000]];
        let [left, right] = &mut out;
        arrangement.read(0, left, right);
        out[0].clone()
    }

    #[test]
    fn where_two_clips_overlap_one_fades_into_the_other() {
        let (long, short) = (sound(1_000), sound(300));
        // Two parts of one sound, where they belong: it stays at full level all the way.
        let mut second = placed(2, 0, 800, &long);
        (second.clip.from, second.clip.frames) = (800, 200);
        let out = read(&Arrangement::new(vec![second, placed(1, 0, 0, &long)]));
        assert!(out[..1_000].iter().all(|x| (x - 1.0).abs() < 1e-6));
        assert!(out[1_000..].iter().all(|x| *x == 0.0));
        // Two different places: in the middle each is 3 dB lower, so together these two equal ones are 3 dB higher.
        let out = read(&Arrangement::new(vec![
            placed(2, 0, 800, &long),
            placed(1, 0, 0, &long),
        ]));
        assert!(out[..800].iter().all(|x| *x == 1.0));
        assert!((out[900] - std::f32::consts::SQRT_2).abs() < 1e-4);
        // One inside of the other: the longer one ends with it.
        let out = read(&Arrangement::new(vec![
            placed(1, 0, 0, &long),
            placed(2, 0, 400, &short),
        ]));
        assert!(out[..700].iter().all(|x| *x > 0.999));
        assert!(out[700..].iter().all(|x| *x == 0.0));
        // On two tracks they are only added.
        let out = read(&Arrangement::new(vec![
            placed(1, 0, 0, &long),
            placed(2, 1, 400, &short),
        ]));
        assert_eq!(
            (out[399], out[400], out[699], out[700]),
            (1.0, 2.0, 2.0, 1.0)
        );
    }

    #[test]
    fn numbers_and_back_is_the_same_arrangement() {
        let sound = sound(1_000);
        let mut one = placed(7, 3, 12_345, &sound);
        (one.clip.gain, one.clip.fade_in) = (
            0.3,
            Fade {
                beyond: 20,
                ..Fade::over(90)
            },
        );
        let arrangement = Arrangement::new(vec![one, placed(9, 0, 5, &sound)]);
        let mut numbers = Vec::new();
        Arrangement::pack(arrangement.clips(), &mut numbers);
        let back = Arrangement::unpack(&numbers, std::slice::from_ref(&sound));
        assert_eq!(back.as_ref(), Some(&arrangement));
        assert!(Arrangement::unpack(&numbers, &[]).is_none());
        assert!(Arrangement::unpack(&numbers[1..], &[sound]).is_none());
    }
}
