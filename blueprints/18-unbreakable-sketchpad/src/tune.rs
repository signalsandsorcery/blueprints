//! The tune, every change to it, and Undo. Plain data, with no sound and no file in it.
//!
//! A [`Sketch`] is made of its [`Edit`]s and of nothing else: the same edits give the same tune and the same Undo. So
//! whoever keeps the edits has kept everything. Undo is an edit like any other, and that is why it still works after the
//! program was ended without a word.

use std::fmt;

/// Sixteenths in a bar.
pub const BAR: usize = 16;
/// Sixteenths in the loop: four bars.
pub const STEPS: usize = 4 * BAR;
/// The keys, from the lowest note to the highest: a scale of C from middle C up.
pub const KEYS: [char; 8] = ['a', 's', 'd', 'f', 'g', 'h', 'j', 'k'];
/// The slowest and the fastest tempo, in beats a minute.
pub const TEMPO: std::ops::RangeInclusive<u16> = 40..=240;

/// What is played: for each sixteenth the keys that begin there, one bit for each key, and the tempo.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Tune {
    /// Bit 0 is the key `a`.
    pub steps: [u8; STEPS],
    /// Beats a minute.
    pub tempo: u16,
}

impl Default for Tune {
    fn default() -> Tune {
        Tune {
            steps: [0; STEPS],
            tempo: 100,
        }
    }
}

impl Tune {
    /// How many notes there are.
    pub fn notes(&self) -> u32 {
        self.steps.iter().map(|keys| keys.count_ones()).sum()
    }
}

/// One line for each key, the highest first, and a gap between the bars.
impl fmt::Display for Tune {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        writeln!(f, "tempo {}", self.tempo)?;
        for (bit, key) in KEYS.iter().enumerate().rev() {
            write!(f, "{key}")?;
            for (step, keys) in self.steps.iter().enumerate() {
                let gap = if step % BAR == 0 { " " } else { "" };
                let mark = if keys >> bit & 1 == 1 { 'x' } else { '-' };
                write!(f, "{gap}{mark}")?;
            }
            writeln!(f)?;
        }
        Ok(())
    }
}

/// One thing that the user did.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Edit {
    /// Notes from a step on, one step for each letter. A `-` is a rest. One letter is a tap.
    Put {
        /// The step of the first letter, from 0.
        step: usize,
        /// Letters of [`KEYS`] and `-`, at most as many as the loop has steps.
        notes: String,
    },
    /// Every note is gone.
    Clear,
    /// Another tempo, within [`TEMPO`].
    Tempo(u16),
    /// The last change is taken back.
    Undo,
    /// What was taken back is there again.
    Redo,
    /// The plug was pulled here. It changes nothing.
    Plug,
}

/// The line in the edit log.
impl fmt::Display for Edit {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Edit::Put { step, notes } => write!(f, "put {step} {notes}"),
            Edit::Clear => write!(f, "clear"),
            Edit::Tempo(tempo) => write!(f, "tempo {tempo}"),
            Edit::Undo => write!(f, "undo"),
            Edit::Redo => write!(f, "redo"),
            Edit::Plug => write!(f, "plug"),
        }
    }
}

impl Edit {
    /// Reads a line of the edit log.
    pub fn from_line(line: &str) -> Option<Edit> {
        let mut words = line.split(' ');
        let edit = match (words.next()?, words.next(), words.next()) {
            ("put", Some(step), Some(notes)) => Edit::Put {
                step: step.parse().ok().filter(|step| *step < STEPS)?,
                notes: are_notes(notes).then(|| notes.to_string())?,
            },
            ("tempo", Some(tempo), None) => {
                Edit::Tempo(tempo.parse().ok().filter(|t| TEMPO.contains(t))?)
            }
            ("clear", None, None) => Edit::Clear,
            ("undo", None, None) => Edit::Undo,
            ("redo", None, None) => Edit::Redo,
            ("plug", None, None) => Edit::Plug,
            _ => return None,
        };
        words.next().is_none().then_some(edit)
    }
}

/// Whether this is a row of notes and rests, with a note in it.
pub fn are_notes(text: &str) -> bool {
    text.chars().all(|c| c == '-' || KEYS.contains(&c))
        && text.contains(KEYS)
        && text.len() <= STEPS
}

/// A tune and the way it was made.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Sketch {
    /// The tune after every change that can be undone or redone, the empty one first.
    tunes: Vec<Tune>,
    /// Which of them is the tune now.
    now: usize,
    /// How often the plug was pulled.
    plugs: usize,
}

impl Default for Sketch {
    fn default() -> Sketch {
        Sketch {
            tunes: vec![Tune::default()],
            now: 0,
            plugs: 0,
        }
    }
}

impl Sketch {
    /// The sketch that these edits make.
    pub fn of(edits: &[Edit]) -> Sketch {
        let mut sketch = Sketch::default();
        for edit in edits {
            sketch.apply(edit);
        }
        sketch
    }

    /// The tune now.
    pub fn tune(&self) -> &Tune {
        &self.tunes[self.now]
    }

    /// How often the plug was pulled.
    pub fn plugs(&self) -> usize {
        self.plugs
    }

    /// Does what the edit says. It gives false, and nothing is to be kept, if that changes nothing: a note that is there
    /// already, or an Undo with nothing left to undo.
    pub fn apply(&mut self, edit: &Edit) -> bool {
        let mut tune = *self.tune();
        match edit {
            Edit::Undo if self.now > 0 => {
                self.now -= 1;
                return true;
            }
            Edit::Redo if self.now + 1 < self.tunes.len() => {
                self.now += 1;
                return true;
            }
            Edit::Undo | Edit::Redo => return false,
            Edit::Plug => {
                self.plugs += 1;
                return true;
            }
            Edit::Put { step, notes } => {
                for (i, letter) in notes.chars().enumerate() {
                    if let Some(bit) = KEYS.iter().position(|key| *key == letter) {
                        tune.steps[(step + i) % STEPS] |= 1 << bit;
                    }
                }
            }
            Edit::Clear => tune.steps = [0; STEPS],
            Edit::Tempo(tempo) => tune.tempo = *tempo,
        }
        if tune == *self.tune() {
            return false;
        }
        // A new change after an Undo: what was taken back can no longer come again.
        self.now += 1;
        self.tunes.truncate(self.now);
        self.tunes.push(tune);
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn put(step: usize, notes: &str) -> Edit {
        Edit::Put {
            step,
            notes: notes.into(),
        }
    }

    #[test]
    fn a_line_of_the_log_is_the_edit_again() {
        let edits = [
            put(63, "a"),
            put(0, "a-s-k"),
            Edit::Clear,
            Edit::Tempo(240),
            Edit::Undo,
            Edit::Redo,
            Edit::Plug,
        ];
        for edit in edits {
            assert_eq!(Edit::from_line(&edit.to_string()), Some(edit));
        }
        for line in [
            "",
            "put 64 a",
            "put 1 x",
            "put 1 --",
            "put 1",
            "put 1 a b",
            "tempo 0",
            "tempo",
            "undo 1",
            "Undo",
        ] {
            assert_eq!(Edit::from_line(line), None, "{line:?}");
        }
    }

    #[test]
    fn undo_goes_back_through_every_change_and_redo_forward() {
        let mut sketch = Sketch::default();
        let edits = [put(62, "a-s"), Edit::Tempo(90), Edit::Clear, put(0, "k")];
        let mut seen = vec![*sketch.tune()];
        for edit in &edits {
            assert!(sketch.apply(edit));
            seen.push(*sketch.tune());
        }
        assert_eq!(seen[1].steps[62], 1);
        assert_eq!(seen[1].steps[0], 2, "it goes on at the loop's beginning");
        for tune in seen.iter().rev().skip(1) {
            assert!(sketch.apply(&Edit::Undo));
            assert_eq!(sketch.tune(), tune);
        }
        assert!(!sketch.apply(&Edit::Undo), "there is no more");
        for tune in &seen[1..] {
            assert!(sketch.apply(&Edit::Redo));
            assert_eq!(sketch.tune(), tune);
        }
        assert!(!sketch.apply(&Edit::Redo));
        assert!(!sketch.apply(&put(0, "k")), "the note is there already");
        assert!(sketch.apply(&Edit::Undo));
        assert!(sketch.apply(&put(5, "g")));
        assert!(!sketch.apply(&Edit::Redo), "another way was taken");
    }
}
