//! The document: an arrangement, every change to it, and the way back.
//!
//! A change is a step with a name, and Undo brings the arrangement back as it was before. No sound is ever changed or
//! copied, so a step is only a list of clips. A drag is many small changes and one step: [`Document::grab`] remembers the
//! clip, each move is made from there, and [`Document::release`] keeps the result.

use std::sync::Arc;

use cantrips::clip::{Clip, Fade};
use cantrips::gain::db_to_gain;

use crate::arrangement::{Arrangement, LAST_FRAME, MOST_CLIPS, Placed, SHORTEST, TRACKS};
use crate::sound::Sound;

/// Steps that can be taken back.
const STEPS: usize = 200;

/// What a drag takes hold of.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Hold {
    /// The clip: it moves in time and to other tracks.
    Clip,
    /// Its beginning: more or less of the sound.
    Beginning,
    /// Its end.
    End,
    /// Where its fade in ends.
    FadeIn,
    /// Where its fade out begins.
    FadeOut,
}

impl Hold {
    fn name(self) -> &'static str {
        match self {
            Hold::Clip => "Move",
            Hold::Beginning | Hold::End => "Trim",
            Hold::FadeIn | Hold::FadeOut => "Fade",
        }
    }
}

#[derive(Debug)]
struct Drag {
    before: Arc<Arrangement>,
    clip: Placed,
    hold: Hold,
}

type Step = (&'static str, Arc<Arrangement>);

/// An arrangement that can be changed.
#[derive(Debug, Default)]
pub struct Document {
    now: Arc<Arrangement>,
    /// The steps that can be taken back, and those that were: a name, and the arrangement on the other side.
    done: Vec<Step>,
    undone: Vec<Step>,
    drag: Option<Drag>,
    last_id: u32,
}

impl Document {
    /// A document with this arrangement.
    pub fn new(arrangement: Arrangement) -> Document {
        let ids = arrangement.clips().iter().map(|placed| placed.id);
        Document {
            last_id: ids.max().unwrap_or(0),
            now: Arc::new(arrangement),
            ..Document::default()
        }
    }

    /// The arrangement as it is now, also in the middle of a drag.
    pub fn arrangement(&self) -> &Arc<Arrangement> {
        &self.now
    }

    /// Make a change as one step. False if nothing is different after it.
    fn step(&mut self, name: &'static str, change: impl FnOnce(&mut Vec<Placed>)) -> bool {
        self.release();
        let mut clips = self.now.clips().to_vec();
        change(&mut clips);
        let before = std::mem::replace(&mut self.now, Arc::new(Arrangement::new(clips)));
        self.keep(name, before)
    }

    fn keep(&mut self, name: &'static str, before: Arc<Arrangement>) -> bool {
        if self.now == before {
            return false;
        }
        if self.done.len() == STEPS {
            self.done.remove(0);
        }
        self.done.push((name, before));
        self.undone.clear();
        true
    }

    /// Place a whole sound. Returns the clip's number, or `None` if it does not fit.
    pub fn place(&mut self, sound: Arc<Sound>, track: usize, start: usize) -> Option<u32> {
        let clip = Clip::whole(sound);
        let fits = track < TRACKS
            && self.now.clips().len() < MOST_CLIPS
            && start.checked_add(clip.frames)? <= LAST_FRAME;
        if !fits {
            return None;
        }
        self.last_id += 1;
        let id = self.last_id;
        let placed = Placed {
            id,
            track,
            start,
            clip,
        };
        self.step("Place", |clips| clips.push(placed)).then_some(id)
    }

    /// Cut a clip before frame `at`, or with `None` every clip that is there. Where two clips fade into each other they
    /// stay whole. Returns the number of the second part of the last one, or `None` if nothing was cut.
    pub fn cut(&mut self, id: Option<u32>, at: usize) -> Option<u32> {
        self.release();
        let mut last = self.last_id;
        let now = Arc::clone(&self.now);
        let room = MOST_CLIPS - self.now.clips().len().min(MOST_CLIPS);
        let cut = self.step("Cut", |clips| {
            let mut parts = Vec::new();
            let chosen = |c: &&mut Placed| id.is_none_or(|id| c.id == id) && now.can_cut(c.id, at);
            for placed in clips.iter_mut().filter(chosen) {
                if let Some((first, mut second)) = placed.split(at)
                    && parts.len() < room
                {
                    last += 1;
                    second.id = last;
                    *placed = first;
                    parts.push(second);
                }
            }
            clips.extend(parts);
        });
        self.last_id = last;
        cut.then_some(last)
    }

    /// Take a clip away.
    pub fn delete(&mut self, id: u32) -> bool {
        self.step("Delete", |clips| clips.retain(|placed| placed.id != id))
    }

    /// Take every clip away.
    pub fn clear(&mut self) -> bool {
        self.step("Clear", Vec::clear)
    }

    /// Place the same clip again, right behind it. Returns its number.
    pub fn repeat(&mut self, id: u32) -> Option<u32> {
        let mut again = self.now.clip(id)?.clone();
        again.start = again.end();
        if again.end() > LAST_FRAME || self.now.clips().len() >= MOST_CLIPS {
            return None;
        }
        self.last_id += 1;
        again.id = self.last_id;
        self.step("Repeat", |clips| clips.push(again))
            .then_some(self.last_id)
    }

    /// A clip at another level, in decibels: 0 is the sound's own.
    pub fn set_level(&mut self, id: u32, level_db: f32) -> bool {
        let gain = db_to_gain(level_db.clamp(-60.0, 12.0));
        self.step("Level", |clips| {
            if let Some(placed) = clips.iter_mut().find(|placed| placed.id == id) {
                placed.clip.gain = gain;
            }
        })
    }

    /// Take hold of a clip. False if there is none with this number.
    pub fn grab(&mut self, id: u32, hold: Hold) -> bool {
        self.release();
        self.drag = self.now.clip(id).map(|clip| Drag {
            before: Arc::clone(&self.now),
            clip: clip.clone(),
            hold,
        });
        self.drag.is_some()
    }

    /// Drag what was taken hold of this many frames, and a clip this many tracks down, counted from where it was. It
    /// stops where it cannot go on.
    pub fn drag(&mut self, frames: isize, tracks: isize) {
        let Some(Drag { before, clip, hold }) = &self.drag else {
            return;
        };
        let mut new = clip.clone();
        let Clip {
            from,
            frames: length,
            fade_in,
            fade_out,
            ..
        } = &mut new.clip;
        let whole = cantrips::sampler::Source::frames(&clip.clip.source);
        // Within these two, whatever the order of the bounds.
        let within = |x: isize, least: usize, most: usize| {
            x.max(least as isize)
                .min(most.max(least) as isize)
                .unsigned_abs()
        };
        let moved = |x: usize| (x as isize).saturating_add(frames);
        match hold {
            Hold::Clip => {
                new.start = within(moved(clip.start), 0, LAST_FRAME - *length);
                new.track = within((clip.track as isize).saturating_add(tracks), 0, TRACKS - 1);
            }
            Hold::Beginning => {
                // Back to the beginning of the sound or of the timeline, and on until only the shortest clip is left.
                let least = clip.start - clip.start.min(*from);
                let most = clip.end().saturating_sub(SHORTEST);
                new.start = within(moved(clip.start), least.min(most), most);
                *from = *from + new.start - clip.start;
                *length = clip.end() - new.start;
                *fade_in = Fade::over(fade_in.inside().min(*length));
            }
            Hold::End => {
                let most = (whole - *from).min(LAST_FRAME - clip.start);
                *length = within(moved(*length), SHORTEST.min(most), most);
                *fade_out = Fade::over(fade_out.inside().min(*length));
            }
            // The two fades never cross.
            Hold::FadeIn => {
                let most = length.saturating_sub(fade_out.inside());
                *fade_in = Fade::over(within(moved(fade_in.inside()), 0, most));
            }
            Hold::FadeOut => {
                let most = length.saturating_sub(fade_in.inside());
                let back = (fade_out.inside() as isize).saturating_sub(frames);
                *fade_out = Fade::over(within(back, 0, most));
            }
        }
        let mut clips = before.clips().to_vec();
        if let Some(placed) = clips.iter_mut().find(|placed| placed.id == new.id) {
            *placed = new;
        }
        self.now = Arc::new(Arrangement::new(clips));
    }

    /// Let go of it. False if nothing is different.
    pub fn release(&mut self) -> bool {
        let Some(Drag { before, hold, .. }) = self.drag.take() else {
            return false;
        };
        self.keep(hold.name(), before)
    }

    /// Let go of it and put it back.
    pub fn cancel(&mut self) {
        if let Some(drag) = self.drag.take() {
            self.now = drag.before;
        }
    }

    /// Take the last step back. False if there is none.
    pub fn undo(&mut self) -> bool {
        self.release();
        let Some((name, before)) = self.done.pop() else {
            return false;
        };
        self.undone
            .push((name, std::mem::replace(&mut self.now, before)));
        true
    }

    /// Do a step again that was taken back. False if there is none.
    pub fn redo(&mut self) -> bool {
        self.release();
        let Some((name, after)) = self.undone.pop() else {
            return false;
        };
        self.done
            .push((name, std::mem::replace(&mut self.now, after)));
        true
    }

    /// The name of the step that Undo would take back.
    pub fn undo_name(&self) -> Option<&'static str> {
        self.done.last().map(|step| step.0)
    }

    /// The name of the step that Redo would do again.
    pub fn redo_name(&self) -> Option<&'static str> {
        self.undone.last().map(|step| step.0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sound() -> Arc<Sound> {
        let samples = vec![0.5; 10_000];
        let mut sound = Sound::with_room(48_000, 1, 10_000);
        sound.push([&samples, &samples]);
        Arc::new(sound)
    }

    /// A document with one clip of the frames 2000 to 8000 of a sound, on frame 5000 of track 2.
    fn one() -> (Document, u32) {
        let mut document = Document::default();
        let id = document.place(sound(), 2, 3_000).unwrap();
        for (hold, frames) in [(Hold::Beginning, 2_000), (Hold::End, -2_000)] {
            assert!(document.grab(id, hold));
            document.drag(frames, 0);
            assert!(document.release());
        }
        (document, id)
    }

    fn shape(document: &Document, id: u32) -> (usize, usize, usize, usize) {
        let placed = document.arrangement().clip(id).unwrap();
        (
            placed.track,
            placed.start,
            placed.clip.from,
            placed.clip.frames,
        )
    }

    #[test]
    fn a_drag_stops_where_the_sound_or_the_timeline_ends() {
        let (mut document, id) = one();
        assert_eq!(shape(&document, id), (2, 5_000, 2_000, 6_000));
        for (hold, frames, tracks, expected) in [
            (Hold::Clip, -9_999, -9, (0, 0, 2_000, 6_000)),
            (Hold::Clip, 123, 1, (3, 5_123, 2_000, 6_000)),
            (
                Hold::Clip,
                isize::MAX,
                99,
                (4, LAST_FRAME - 6_000, 2_000, 6_000),
            ),
            (Hold::Beginning, -9_999, 0, (2, 3_000, 0, 8_000)),
            (
                Hold::Beginning,
                9_999,
                0,
                (2, 11_000 - SHORTEST, 8_000 - SHORTEST, SHORTEST),
            ),
            (Hold::End, 9_999, 0, (2, 5_000, 2_000, 8_000)),
            (Hold::End, -9_999, 0, (2, 5_000, 2_000, SHORTEST)),
        ] {
            assert!(document.grab(id, hold));
            document.drag(frames, tracks);
            assert_eq!(shape(&document, id), expected, "{hold:?} by {frames}");
            document.cancel();
            assert_eq!(shape(&document, id), (2, 5_000, 2_000, 6_000));
        }
    }

    #[test]
    fn fades_never_cross_and_a_whole_drag_is_one_step() {
        let (mut document, id) = one();
        document.grab(id, Hold::FadeIn);
        (0..500).for_each(|n| document.drag(10 * n, 0));
        assert!(document.release());
        document.grab(id, Hold::FadeOut);
        document.drag(-5_000, 0);
        assert!(document.release());
        let clip = document.arrangement().clip(id).unwrap().clip.clone();
        assert_eq!((clip.fade_in.length, clip.fade_out.length), (4_990, 1_010));
        assert_eq!(document.undo_name(), Some("Fade"));
        assert!(document.undo() && document.undo() && document.redo());
        let clip = document.arrangement().clip(id).unwrap().clip.clone();
        assert_eq!((clip.fade_in.length, clip.fade_out.length), (4_990, 0));
    }

    #[test]
    fn every_step_goes_back_and_forth_and_what_changes_nothing_is_none() {
        let (mut document, id) = one();
        let mut seen = vec![Arc::clone(document.arrangement())];
        let second = document.cut(Some(id), 7_000).unwrap();
        seen.push(Arc::clone(document.arrangement()));
        assert_eq!(shape(&document, second), (2, 7_000, 4_000, 4_000));
        let third = document.repeat(second).unwrap();
        seen.push(Arc::clone(document.arrangement()));
        assert_eq!(shape(&document, third), (2, 11_000, 4_000, 4_000));
        assert!(document.set_level(third, -6.0));
        seen.push(Arc::clone(document.arrangement()));
        assert!(document.delete(id));
        seen.push(Arc::clone(document.arrangement()));

        assert!(!document.delete(id) && !document.set_level(third, -6.0));
        assert!(document.cut(None, 7_000).is_none());
        for before in seen.iter().rev().skip(1) {
            assert!(document.undo());
            assert_eq!(document.arrangement(), before);
        }
        for after in &seen[1..] {
            assert!(document.redo());
            assert_eq!(document.arrangement(), after);
        }
        assert!(!document.redo());

        // Where one clip fades into another there is no cut, and just outside there is.
        assert!(document.grab(third, Hold::Clip));
        document.drag(-1_000, 0);
        assert!(document.release());
        assert!(document.cut(None, 10_500).is_none() && document.cut(None, 9_999).is_some());
    }

    /// Whoever listens is told the arrangement when a change is said to have happened. So nothing may bring an earlier one
    /// back unsaid.
    #[test]
    fn whatever_comes_during_a_drag_the_arrangement_changes_only_when_it_is_said() {
        type Other = fn(&mut Document, u32) -> bool;
        let others: [(&str, Other); 5] = [
            ("undo", |document, _| document.undo()),
            ("redo", |document, _| document.redo()),
            ("cut", |document, id| document.cut(Some(id), 0).is_some()),
            ("delete", |document, _| document.delete(9_999)),
            ("grab", |document, id| document.grab(id, Hold::Clip)),
        ];
        for (name, other) in others {
            let (mut document, id) = one();
            assert!(document.grab(id, Hold::Clip));
            document.drag(700, 1);
            let dragged = Arc::clone(document.arrangement());
            let said = other(&mut document, id);
            if name == "undo" {
                // It takes back the drag, and says so.
                assert!(said);
                assert_eq!(shape(&document, id), (2, 5_000, 2_000, 6_000));
                assert!(document.redo());
            }
            assert_eq!(document.arrangement(), &dragged, "{name}");
            assert_eq!(document.undo_name(), Some("Move"), "{name}");
        }
    }
}
