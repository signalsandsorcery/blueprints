//! The document: a clip, every change to it, and the way back.
//!
//! A change is a step with a name, and Undo brings the clip back as it was before. A drag is many small changes and one
//! step: [`Document::grab`] remembers the clip, each move is made from there, and [`Document::release`] keeps the result.
//! Meanwhile [`Document::clip`] is what is heard and seen.

use procession::Ticks;

use crate::clip::{Clip, MOST_NOTES, Note, SHORTEST};

/// Steps that can be taken back.
const STEPS: usize = 200;

/// A drag that goes on.
#[derive(Debug)]
struct Drag {
    before: Clip,
    name: &'static str,
}

/// A clip that can be changed.
#[derive(Debug)]
pub struct Document {
    clip: Clip,
    /// The steps that can be taken back, and those that were: a name, and the clip on the other side.
    done: Vec<(&'static str, Clip)>,
    undone: Vec<(&'static str, Clip)>,
    drag: Option<Drag>,
    /// The notes that the next change is for.
    chosen: Vec<u32>,
    /// The notes that the last change made.
    made: Vec<u32>,
    copied: Vec<Note>,
    next_id: u32,
}

impl Document {
    /// A document with this clip.
    pub fn new(clip: Clip) -> Document {
        Document {
            next_id: clip.notes.iter().map(|n| n.id + 1).max().unwrap_or(1),
            clip,
            done: Vec::new(),
            undone: Vec::new(),
            drag: None,
            chosen: Vec::new(),
            made: Vec::new(),
            copied: Vec::new(),
        }
    }

    /// The clip as it is now, also in the middle of a drag.
    pub fn clip(&self) -> &Clip {
        &self.clip
    }

    /// Choose the notes that the next changes are for.
    pub fn choose(&mut self, ids: &[u32]) {
        self.chosen = ids.to_vec();
    }

    /// The notes that the last change made, to choose them next.
    pub fn made(&self) -> &[u32] {
        &self.made
    }

    /// Make a change as one step. False if nothing is different after it. Notes that are held are let go first, where they
    /// are: if they went back, that would be a change nobody is told of.
    fn step(&mut self, name: &'static str, change: impl FnOnce(&mut Clip, &[u32])) -> bool {
        self.release();
        let before = self.clip.clone();
        change(&mut self.clip, &self.chosen);
        self.clip.tidy(&self.chosen);
        self.keep(name, before)
    }

    fn keep(&mut self, name: &'static str, before: Clip) -> bool {
        if !self.clip.is_sound() {
            self.clip = before;
            return false;
        }
        if self.clip == before {
            return false;
        }
        if self.done.len() == STEPS {
            self.done.remove(0);
        }
        self.done.push((name, before));
        self.undone.clear();
        true
    }

    /// Put notes in, with new numbers, and choose them.
    fn put(&mut self, name: &'static str, notes: Vec<Note>) -> bool {
        self.release();
        if notes.is_empty() || self.clip.notes.len() + notes.len() > MOST_NOTES {
            return false;
        }
        let first = self.next_id;
        self.next_id += notes.len() as u32;
        let notes: Vec<Note> = (first..)
            .zip(notes)
            .map(|(id, note)| Note { id, ..note })
            .collect();
        self.chosen = notes.iter().map(|n| n.id).collect();
        let put = self.step(name, |clip, _| clip.notes.extend(notes));
        self.made = self
            .clip
            .notes
            .iter()
            .map(|n| n.id)
            .filter(|id| *id >= first)
            .collect();
        put
    }

    /// Another clip in place of this one, as one step. Its notes get new numbers.
    pub fn replace(&mut self, name: &'static str, mut clip: Clip) -> bool {
        for note in &mut clip.notes {
            note.id = self.next_id;
            self.next_id += 1;
        }
        self.step(name, |now, _| *now = clip)
    }

    /// Add a note. Returns its number, or `None` if it does not fit into the clip.
    pub fn add(&mut self, start: Ticks, length: Ticks, key: u8, velocity: u8) -> Option<u32> {
        let note = Note {
            id: 0,
            start,
            length: length.max(SHORTEST),
            key: key.min(127),
            velocity: velocity.clamp(1, 127),
        };
        self.put("Add", vec![note])
            .then(|| self.made.first().copied())
            .flatten()
    }

    /// The chosen notes, with where each is.
    fn chosen_notes(&self) -> Vec<Note> {
        let chosen = |n: &&Note| self.chosen.contains(&n.id);
        self.clip.notes.iter().filter(chosen).copied().collect()
    }

    /// Take the chosen notes out.
    pub fn remove(&mut self) -> bool {
        self.step("Delete", |clip, chosen| {
            clip.notes.retain(|n| !chosen.contains(&n.id));
        })
    }

    /// The chosen notes once more, this much later. Those that would begin behind the end are left out.
    pub fn duplicate(&mut self, later: Ticks) -> bool {
        let mut notes = self.chosen_notes();
        notes
            .iter_mut()
            .for_each(|n| n.start = n.start.saturating_add(later));
        self.put("Duplicate", notes)
    }

    /// Remember the chosen notes for [`Document::paste`].
    pub fn copy(&mut self) -> bool {
        self.copied = self.chosen_notes();
        !self.copied.is_empty()
    }

    /// Put what was copied in, with the first of its notes at this tick.
    pub fn paste(&mut self, at: Ticks) -> bool {
        let first = self.copied.iter().map(|n| n.start).min().unwrap_or(0);
        let mut notes = self.copied.clone();
        notes
            .iter_mut()
            .for_each(|n| n.start = n.start.saturating_add(at.saturating_sub(first)));
        self.put("Paste", notes)
    }

    /// Set how hard the chosen notes are struck.
    pub fn set_velocity(&mut self, velocity: u8) -> bool {
        self.each("Velocity", |note, _| note.velocity = velocity.clamp(1, 127))
    }

    /// Move the starts of the chosen notes towards the grid: all the way with a `strength` of 1. They keep their lengths.
    pub fn quantize(&mut self, grid: Ticks, strength: f64) -> bool {
        if !(1..=self.clip.length()).contains(&grid) {
            return false;
        }
        let strength = if strength.is_nan() {
            1.0
        } else {
            strength.clamp(0.0, 1.0)
        };
        self.each("Quantize", |note, length| {
            let line = (note.start + grid / 2).div_euclid(grid) * grid;
            // The last line is the one before the end.
            let line = if line >= length { line - grid } else { line };
            note.start += ((line - note.start) as f64 * strength).round() as Ticks;
            note.length = note.length.min(length - note.start);
        })
    }

    fn each(&mut self, name: &'static str, change: impl Fn(&mut Note, Ticks)) -> bool {
        self.step(name, |clip, chosen| {
            let length = clip.length();
            for note in clip.notes.iter_mut().filter(|n| chosen.contains(&n.id)) {
                change(note, length);
            }
        })
    }

    /// Set the number of bars. Notes behind the end go.
    pub fn set_bars(&mut self, bars: u32) -> bool {
        self.step("Length", |clip, _| clip.bars = bars)
    }

    /// Set the meter. The notes stay where they are in time.
    pub fn set_meter(&mut self, beats: u16, unit: u16) -> bool {
        if unit == 0 || beats == 0 {
            return false;
        }
        self.step("Meter", |clip, _| (clip.beats, clip.unit) = (beats, unit))
    }

    /// Set the tempo, in quarter notes a minute.
    pub fn set_tempo(&mut self, tempo: u32) -> bool {
        self.step("Tempo", |clip, _| clip.tempo = tempo)
    }

    /// Take hold of the chosen notes. False if there are none.
    pub fn grab(&mut self) -> bool {
        self.release();
        if self.chosen_notes().is_empty() {
            return false;
        }
        self.drag = Some(Drag {
            before: self.clip.clone(),
            name: "Move",
        });
        true
    }

    /// Change the held notes from where they were when they were taken hold of.
    fn pull(&mut self, name: &'static str, change: impl Fn(&mut Note)) -> bool {
        let Some(drag) = &mut self.drag else {
            return false;
        };
        drag.name = name;
        self.clip.clone_from(&drag.before);
        for note in &mut self.clip.notes {
            if self.chosen.contains(&note.id) {
                change(note);
            }
        }
        self.clip.tidy(&self.chosen);
        true
    }

    /// The held notes as they were, for how far they can go.
    fn held(&self) -> impl Iterator<Item = &Note> {
        let notes = self.drag.iter().flat_map(|drag| &drag.before.notes);
        notes.filter(|n| self.chosen.contains(&n.id))
    }

    /// Move the held notes, all by the same: so far that none leaves the clip or the keys.
    pub fn drag(&mut self, ticks: Ticks, keys: i32) -> bool {
        let length = self.clip.length();
        let first = self.held().map(|n| n.start).min().unwrap_or(0);
        let last = self.held().map(Note::end).max().unwrap_or(length);
        let low = self.held().map(|n| i32::from(n.key)).min().unwrap_or(0);
        let high = self.held().map(|n| i32::from(n.key)).max().unwrap_or(127);
        let ticks = ticks.clamp(-first, length - last);
        let keys = keys.clamp(-low, 127 - high);
        self.pull("Move", |note| {
            note.start += ticks;
            note.key = (i32::from(note.key) + keys) as u8;
        })
    }

    /// Move the ends of the held notes.
    pub fn stretch(&mut self, ticks: Ticks) -> bool {
        let length = self.clip.length();
        self.pull("Resize", |note| {
            let longest = length - note.start;
            note.length = note
                .length
                .saturating_add(ticks)
                .clamp(SHORTEST.min(longest), longest);
        })
    }

    /// Strike the held notes harder or softer.
    pub fn bend(&mut self, by: i32) -> bool {
        self.pull("Velocity", |note| {
            note.velocity = (i32::from(note.velocity).saturating_add(by)).clamp(1, 127) as u8;
        })
    }

    /// Let go of the held notes. The drag is one step. False if nothing is different.
    pub fn release(&mut self) -> bool {
        match self.drag.take() {
            Some(drag) => self.keep(drag.name, drag.before),
            None => false,
        }
    }

    /// Let go, and put the notes back where they were.
    pub fn cancel(&mut self) {
        if let Some(drag) = self.drag.take() {
            self.clip = drag.before;
        }
    }

    /// Take the last step back. False if there is none.
    pub fn undo(&mut self) -> bool {
        self.release();
        let Some((name, before)) = self.done.pop() else {
            return false;
        };
        let after = std::mem::replace(&mut self.clip, before);
        self.undone.push((name, after));
        true
    }

    /// Do a step again that was taken back. False if there is none.
    pub fn redo(&mut self) -> bool {
        self.release();
        let Some((name, after)) = self.undone.pop() else {
            return false;
        };
        let before = std::mem::replace(&mut self.clip, after);
        self.done.push((name, before));
        true
    }

    /// The name of the step that [`Document::undo`] takes back.
    pub fn undo_name(&self) -> Option<&'static str> {
        self.done.last().map(|(name, _)| *name)
    }

    /// The same for [`Document::redo`].
    pub fn redo_name(&self) -> Option<&'static str> {
        self.undone.last().map(|(name, _)| *name)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn starts(document: &Document) -> Vec<(u32, Ticks, Ticks, u8)> {
        let notes = document.clip().notes.iter();
        notes.map(|n| (n.id, n.start, n.length, n.key)).collect()
    }

    fn three() -> Document {
        let mut document = Document::new(Clip::empty());
        assert_eq!(document.add(0, 1_000, 60, 100), Some(1));
        assert_eq!(document.add(2_000, 1_000, 60, 100), Some(2));
        assert_eq!(document.add(4_000, 1_000, 64, 100), Some(3));
        document
    }

    #[test]
    fn a_drag_is_heard_all_the_way_and_is_one_step() {
        let mut document = three();
        document.choose(&[1]);
        assert!(document.grab());
        assert!(document.drag(2_100, 0));
        // It lies on the second note now, which ends its own.
        assert_eq!(starts(&document)[0], (2, 2_000, 100, 60));
        assert!(document.drag(500, 2));
        // From where it was, and the other one is whole again.
        assert_eq!(
            starts(&document)[..2],
            [(1, 500, 1_000, 62), (2, 2_000, 1_000, 60)]
        );
        assert!(document.release());
        assert_eq!(document.undo_name(), Some("Move"));
        assert!(document.undo());
        assert_eq!(document.clip(), three().clip());
        assert!(document.redo());
        assert_eq!(starts(&document)[0], (1, 500, 1_000, 62));
        // Back where it began is no step.
        document.choose(&[1]);
        assert!(document.grab() && document.drag(700, 0) && document.drag(0, 0));
        assert!(!document.release());
    }

    #[test]
    fn a_group_stops_together_at_the_edges() {
        let mut document = three();
        document.choose(&[1, 3]);
        assert!(document.grab() && document.drag(-5_000, 100));
        assert_eq!(starts(&document)[0], (1, 0, 1_000, 123));
        assert_eq!(starts(&document)[2], (3, 4_000, 1_000, 127));
        document.drag(Ticks::MAX / 4, -1_000);
        let end = document.clip().length();
        assert_eq!(starts(&document).last(), Some(&(3, end - 1_000, 1_000, 4)));
        document.cancel();
        assert_eq!(document.clip(), three().clip());
    }

    #[test]
    fn what_was_made_is_chosen_next() {
        let mut document = three();
        document.choose(&[1, 3]);
        assert!(document.copy() && document.paste(10_000));
        let made = document.made().to_vec();
        assert_eq!(made.len(), 2);
        assert!(document.set_velocity(9));
        let changed = document.clip().notes.iter().filter(|n| n.velocity == 9);
        assert_eq!(changed.map(|n| n.id).collect::<Vec<_>>(), made);
        assert_eq!(document.clip().notes.len(), 5);
        // Behind the end there is no room.
        let end = document.clip().length();
        assert!(!document.duplicate(end));
        assert_eq!(document.clip().notes.len(), 5);
    }

    #[test]
    fn whatever_comes_during_a_drag_the_clip_changes_only_when_it_is_said() {
        let others: [fn(&mut Document) -> bool; 8] = [
            |d| d.set_tempo(5),
            |d| d.paste(0),
            |d| d.duplicate(Ticks::MAX),
            |d| d.redo(),
            |d| d.set_meter(4, 3),
            |d| d.quantize(0, 1.0),
            |d| d.grab(),
            |d| d.release(),
        ];
        for (n, other) in others.into_iter().enumerate() {
            let mut document = three();
            document.choose(&[1]);
            assert!(document.grab() && document.drag(0, 5));
            let held = document.clip().clone();
            other(&mut document);
            assert_eq!(document.clip(), &held, "{n}");
        }
        // Undo takes the drag back.
        let mut document = three();
        document.choose(&[1]);
        assert!(document.grab() && document.drag(0, 5) && document.undo());
        assert_eq!(document.clip(), three().clip());
        assert_eq!(document.redo_name(), Some("Move"));
    }

    #[test]
    fn quantizing_goes_to_the_nearest_line_or_part_of_the_way() {
        let mut document = Document::new(Clip::empty());
        let end = document.clip().length();
        for start in [90, 260, end - 20] {
            document.add(start, 1_000, 60 + (start % 7) as u8, 100);
        }
        let all: Vec<u32> = document.clip().notes.iter().map(|n| n.id).collect();
        document.choose(&all);
        assert!(document.quantize(240, 0.5));
        let halfway: Vec<_> = document.clip().notes.iter().map(|n| n.start).collect();
        assert_eq!(halfway, [45, 250, end - 130]);
        assert!(document.undo() && document.quantize(240, 1.0));
        let whole: Vec<_> = document.clip().notes.iter().map(|n| n.start).collect();
        assert_eq!(whole, [0, 240, end - 240]);
    }

    #[test]
    fn nonsense_changes_nothing() {
        let mut document = three();
        assert!(!document.set_bars(0) && !document.set_bars(17));
        assert!(!document.set_meter(4, 3) && !document.set_meter(4, 0));
        assert!(!document.set_tempo(5));
        assert_eq!(document.add(-1, 100, 60, 100), None);
        assert_eq!(document.add(document.clip().length(), 100, 60, 100), None);
        document.choose(&[99]);
        assert!(!document.remove() && !document.grab() && !document.drag(5, 5));
        assert_eq!(document.clip(), three().clip());
        assert_eq!(document.undo_name(), Some("Add"));
    }
}
