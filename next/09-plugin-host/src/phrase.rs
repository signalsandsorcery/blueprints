//! Notes: the built-in phrase, and letters of the computer keyboard as a piano.
//!
//! Both become a list of [`Cue`]s: a wait in frames, then three MIDI bytes. The audio callback counts the frames, so the
//! timing does not depend on how busy the control thread is.

/// Middle C, the note of the letter `a`.
pub const MIDDLE_C: u8 = 60;
/// The keyboard as a piano: the middle row has the white keys, the row above it the black ones. `a` is middle C.
pub const KEYS: &str = "awsedftgyhujkolp;";

/// A note of a melody: when it starts, how long it is held (both in milliseconds) and its MIDI number.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Note {
    /// When it starts.
    pub start_ms: u32,
    /// How long it is held.
    pub held_ms: u32,
    /// Its MIDI number.
    pub key: u8,
}

/// Three MIDI bytes, `wait` frames after the callback takes the list they are in.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Cue {
    /// Frames from the list's start.
    pub wait: u32,
    /// The message: `0x90` note on, `0x80` note off.
    pub bytes: [u8; 3],
}

/// The built-in phrase: up a chord, down again, and the whole chord. Just under three seconds.
pub fn built_in() -> Vec<Note> {
    let run = [60, 64, 67, 71, 72, 71, 67, 64];
    let mut notes: Vec<Note> = run
        .iter()
        .enumerate()
        .map(|(i, &key)| Note {
            start_ms: i as u32 * 200,
            held_ms: 180,
            key,
        })
        .collect();
    notes.extend([48, 60, 64, 67].map(|key| Note {
        start_ms: 1600,
        held_ms: 1200,
        key,
    }));
    notes
}

/// Letters as notes, one after another. A space or `-` is a rest. `None` when a letter is not on the piano.
pub fn from_letters(line: &str) -> Option<Vec<Note>> {
    let mut notes = Vec::new();
    for (i, letter) in line.chars().enumerate() {
        if letter == ' ' || letter == '-' {
            continue;
        }
        let step = KEYS.find(letter.to_ascii_lowercase())?;
        notes.push(Note {
            start_ms: i as u32 * 250,
            held_ms: 230,
            key: MIDDLE_C + step as u8,
        });
    }
    (!notes.is_empty()).then_some(notes)
}

/// The notes as cues at `rate` frames a second, in time order. Where one note ends as the next starts, the end comes
/// first, so a repeated note sounds again.
pub fn cues(notes: &[Note], rate: u32) -> Vec<Cue> {
    let frames = |ms: u32| (u64::from(ms) * u64::from(rate) / 1000) as u32;
    let mut cues: Vec<Cue> = notes
        .iter()
        .flat_map(|n| {
            [
                Cue {
                    wait: frames(n.start_ms),
                    bytes: [0x90, n.key, 100],
                },
                Cue {
                    wait: frames(n.start_ms + n.held_ms),
                    bytes: [0x80, n.key, 0],
                },
            ]
        })
        .collect();
    cues.sort_by_key(|c| (c.wait, c.bytes[0]));
    cues
}

/// How many milliseconds the notes last, to the end of the last one.
pub fn length_ms(notes: &[Note]) -> u32 {
    notes
        .iter()
        .map(|n| n.start_ms + n.held_ms)
        .max()
        .unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn letters_are_piano_keys() {
        let notes = from_letters("a k-W").unwrap();
        let keys: Vec<u8> = notes.iter().map(|n| n.key).collect();
        assert_eq!(keys, [60, 72, 61]);
        assert_eq!(notes[2].start_ms, 4 * 250);
        assert_eq!(from_letters("ax"), None);
        assert_eq!(from_letters(" - "), None);
    }

    #[test]
    fn every_note_that_starts_ends_and_ends_come_first() {
        let cues = cues(&built_in(), 48_000);
        for key in 0..128 {
            let of = |status| {
                cues.iter()
                    .filter(|c| c.bytes[0] == status && c.bytes[1] == key)
                    .count()
            };
            assert_eq!(of(0x90), of(0x80), "key {key}");
        }
        assert!(cues.windows(2).all(|w| w[0].wait <= w[1].wait));
        let same = super::cues(
            &[
                Note {
                    start_ms: 0,
                    held_ms: 100,
                    key: 60,
                },
                Note {
                    start_ms: 100,
                    held_ms: 100,
                    key: 60,
                },
            ],
            48_000,
        );
        assert_eq!(
            same.iter().map(|c| c.bytes[0]).collect::<Vec<_>>(),
            [0x90, 0x80, 0x90, 0x80]
        );
    }
}
