//! An open file: its edits so far, Undo and Redo, and what was copied.

use std::ops::Range;
use std::sync::Arc;

use cantrips::gain::db_to_gain;

use crate::edit::{Edit, Piece};
use crate::sound::Sound;

/// The level that [`Command::Normalize`] brings the largest sample to.
pub const NORMAL_DB: f32 = -1.0;

/// What can be done to a stretch.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Command {
    /// Keep a copy of it.
    Copy,
    /// Keep a copy of it and take it out.
    Cut,
    /// Put the copy in its place.
    Paste,
    /// Take it out.
    Delete,
    /// Take out everything else.
    Trim,
    /// Let it rise from silence.
    FadeIn,
    /// Let it fall to silence.
    FadeOut,
    /// Make it louder or softer, in decibels.
    Gain(f32),
    /// Bring its largest sample to [`NORMAL_DB`].
    Normalize,
    /// Turn it round.
    Reverse,
}

impl Command {
    fn name(self) -> &'static str {
        match self {
            Command::Copy => "Copy",
            Command::Cut => "Cut",
            Command::Paste => "Paste",
            Command::Delete => "Delete",
            Command::Trim => "Trim",
            Command::FadeIn => "Fade in",
            Command::FadeOut => "Fade out",
            Command::Gain(_) => "Gain",
            Command::Normalize => "Normalize",
            Command::Reverse => "Reverse",
        }
    }

    /// Whether it needs a stretch. The others change the whole file if nothing is selected.
    fn needs_a_selection(self) -> bool {
        matches!(
            self,
            Command::Copy | Command::Cut | Command::Delete | Command::Trim
        )
    }
}

/// How an edit moved the sound: the frames `from..to` became `now` frames. What plays uses it to stay where it is.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Moved {
    /// The first frame that was replaced.
    pub from: usize,
    /// The frame after the last one.
    pub to: usize,
    /// How many frames are there now.
    pub now: usize,
}

impl Moved {
    /// Where a place is after the edit.
    pub fn place(self, at: usize) -> usize {
        if at < self.from || self.to - self.from == self.now {
            at
        } else if at < self.to {
            self.from
        } else {
            at - self.to + self.from + self.now
        }
    }

    fn back(self) -> Moved {
        Moved {
            from: self.from,
            to: self.from + self.now,
            now: self.to - self.from,
        }
    }
}

/// An edit moves the sound at most twice: Trim takes out the end and the beginning.
pub type Moves = [Moved; 2];

/// One step of the history.
#[derive(Clone, Debug)]
struct Step {
    name: &'static str,
    edit: Arc<Edit>,
    moves: Moves,
    /// What was selected before and after.
    before: Range<usize>,
    after: Range<usize>,
}

/// An open file.
#[derive(Debug)]
pub struct Document {
    /// The file as it was opened, and one step for each edit.
    steps: Vec<Step>,
    /// How many of the edits are done. Those after it were undone.
    done: usize,
    copied: Option<Edit>,
    smooth: bool,
    next_id: u32,
}

/// What an edit, an Undo or a Redo did: where the sound went, and what is selected now.
pub type Done = (Moves, Range<usize>);

impl Document {
    /// Open a sound. The next sound the document makes itself has the id after this one's.
    pub fn new(sound: Sound) -> Document {
        let next_id = sound.id + 1;
        Document {
            steps: vec![Step {
                name: "",
                edit: Arc::new(Edit::of(Arc::new(sound))),
                moves: Moves::default(),
                before: 0..0,
                after: 0..0,
            }],
            done: 0,
            copied: None,
            smooth: true,
            next_id,
        }
    }

    /// Open another file in its place. What was copied stays.
    pub fn open(&mut self, sound: Sound) {
        let (copied, smooth) = (self.copied.take(), self.smooth);
        *self = Document::new(sound);
        self.copied = copied;
        self.set_smooth(smooth);
    }

    /// The id for the next sound.
    pub fn next_id(&self) -> u32 {
        self.next_id
    }

    /// The edit as it is now.
    pub fn edit(&self) -> &Arc<Edit> {
        &self.steps[self.done].edit
    }

    /// Whether joins are smoothed. It is a way of listening to the whole file, not a step of the history.
    pub fn smooth(&self) -> bool {
        self.smooth
    }

    /// Smooth the joins, or leave them exactly as cut.
    pub fn set_smooth(&mut self, smooth: bool) {
        self.smooth = smooth;
        for step in &mut self.steps {
            step.edit = Arc::new(step.edit.smoothed(smooth));
        }
    }

    /// Whether something was copied.
    pub fn has_copy(&self) -> bool {
        self.copied.is_some()
    }

    /// The number of edits that are done, and of all that can be done again.
    pub fn history(&self) -> (usize, usize) {
        (self.done, self.steps.len() - 1)
    }

    /// The name of the edit that Undo would take back.
    pub fn undo_name(&self) -> Option<&'static str> {
        (self.done > 0).then(|| self.steps[self.done].name)
    }

    /// The name of the edit that Redo would do again.
    pub fn redo_name(&self) -> Option<&'static str> {
        self.steps.get(self.done + 1).map(|step| step.name)
    }

    /// Take the last edit back.
    pub fn undo(&mut self) -> Option<Done> {
        let step = self.steps[..=self.done].last().filter(|_| self.done > 0)?;
        self.done -= 1;
        let [first, second] = step.moves;
        Some(([second.back(), first.back()], step.before.clone()))
    }

    /// Do an edit again that was taken back.
    pub fn redo(&mut self) -> Option<Done> {
        let step = self.steps.get(self.done + 1)?;
        self.done += 1;
        Some((step.moves, step.after.clone()))
    }

    /// Do something to a stretch. The error is a sentence for a person, and then nothing has changed.
    pub fn run(&mut self, command: Command, range: Range<usize>) -> Result<Done, String> {
        let edit = Arc::clone(self.edit());
        let whole = 0..edit.frames();
        let start = range.start.min(whole.end);
        let range = start..range.end.clamp(start, whole.end);
        if range.is_empty() && command.needs_a_selection() {
            return Err("Select a stretch first".into());
        }
        // Where it goes, or what it changes.
        let stretch = if range.is_empty() && command != Command::Paste {
            whole
        } else {
            range.clone()
        };
        if stretch.is_empty() && command != Command::Paste {
            return Err("There is no sound left".into());
        }
        let nothing = Moved::default();
        let gone = Moved {
            from: stretch.start,
            to: stretch.end,
            now: 0,
        };
        let caret = stretch.start..stretch.start;
        let (new, moves, after) = match command {
            Command::Copy => {
                self.copied = Some(edit.only(stretch));
                return Ok((Moves::default(), range));
            }
            Command::Cut | Command::Delete => {
                if command == Command::Cut {
                    self.copied = Some(edit.only(stretch.clone()));
                }
                (edit.replaced(stretch, Vec::new()), [gone, nothing], caret)
            }
            Command::Paste => {
                let pieces = self.pieces_to_paste(&edit)?;
                let new = edit.replaced(stretch.clone(), pieces);
                let now = new.frames() + stretch.len() - edit.frames();
                let after = stretch.start..stretch.start + now;
                (new, [Moved { now, ..gone }, nothing], after)
            }
            Command::Trim => {
                let end = Moved {
                    from: stretch.end,
                    to: edit.frames(),
                    now: 0,
                };
                let beginning = Moved {
                    from: 0,
                    to: stretch.start,
                    now: 0,
                };
                let after = 0..stretch.len();
                (edit.only(stretch), [end, beginning], after)
            }
            Command::FadeIn => (edit.faded(stretch, true), Moves::default(), range.clone()),
            Command::FadeOut => (edit.faded(stretch, false), Moves::default(), range.clone()),
            Command::Reverse => (edit.reversed(stretch), Moves::default(), range.clone()),
            Command::Gain(db) => (
                edit.louder(stretch, db_to_gain(db)),
                Moves::default(),
                range.clone(),
            ),
            Command::Normalize => {
                // Smoothing mixes in what lies outside of the stretch, so it is measured without.
                let most = edit.smoothed(false).peak(stretch.clone());
                if most == 0.0 {
                    return Err("There is only silence".into());
                }
                let gain = db_to_gain(NORMAL_DB) / most;
                (edit.louder(stretch, gain), Moves::default(), range.clone())
            }
        };
        self.steps.truncate(self.done + 1);
        self.steps.push(Step {
            name: command.name(),
            edit: Arc::new(new),
            moves,
            before: range,
            after: after.clone(),
        });
        self.done += 1;
        Ok((moves, after))
    }

    /// The copied pieces. If they come from a file with another sample rate, or with two channels where this one has one,
    /// they are made into a sound that fits.
    fn pieces_to_paste(&mut self, edit: &Edit) -> Result<Vec<Piece>, String> {
        let copied = self.copied.as_ref().ok_or("Nothing was copied yet")?;
        if copied.rate() == edit.rate() && copied.channels() <= edit.channels() {
            return Ok(copied.pieces().to_vec());
        }
        // Its two ends become joins of this file, and are smoothed there.
        let copied = copied.without_edges();
        let sound = copied.bake(self.next_id, edit.rate(), edit.channels())?;
        self.next_id += 1;
        Ok(vec![Piece::whole(Arc::new(sound))])
    }
}
