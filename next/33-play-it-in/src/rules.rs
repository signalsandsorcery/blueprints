//! The rules for whole notes when their timing is tightened.
//!
//! This is plain arithmetic on ticks. It knows no component, no clock and no sound, so it can move to a library as it
//! is when a second app wants it. Where a beginning goes is not decided here: the caller says it. In this app that is
//! Orrery's nearest line, and a part of the way to it.
//!
//! The played notes are never changed. [`tighten`] makes another row of notes from them, every time anew. So turning a
//! knob back gives back what was played, to the tick.
//!
//! # The rules
//!
//! 1. **The round is a circle.** A beginning that is moved onto the round's end lies on its beginning. A note may go on
//!    over the end: its rest is heard at the beginning.
//! 2. **The end of a moved note** follows [`Ends`]: the note keeps its length, or it keeps its end.
//! 3. **A key sounds once at a time.** Notes of one key that begin less than the shortest note apart are one note. It
//!    begins with the first of them, is as loud as the loudest and ends with the one that ends last. Any other note
//!    ends where the next note of its key begins.
//! 4. **Every note has a length**, from one tick to the whole round. The notes come out in order: by their beginning,
//!    then by their key.

/// Time in ticks. How many make a quarter note is the caller's business.
pub type Ticks = i64;

/// A note.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Note {
    /// It keeps this number through every change.
    pub id: u32,
    /// Where it begins, from 0 to the round's last tick.
    pub start: Ticks,
    /// How long it lasts, from 1 tick to the round. Its end may lie beyond the round's end.
    pub length: Ticks,
    /// 0 to 127. Middle C is 60.
    pub key: u8,
    /// 1 to 127.
    pub velocity: u8,
}

/// What becomes of a note's end when its beginning is moved.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Ends {
    /// The note keeps its length: its end moves with its beginning.
    #[default]
    Length,
    /// The note keeps its end where it was played: it gets longer or shorter, and never shorter than the shortest note.
    End,
}

/// The measures that the rules need.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Rules {
    /// The round's length.
    pub round: Ticks,
    /// The shortest note. Notes of one key that begin closer together than this are one note.
    pub shortest: Ticks,
    /// What becomes of a note's end.
    pub ends: Ends,
}

/// The notes as they sound when every beginning has gone where `to` says.
///
/// `to` gets a beginning and gives the place for it, from 0 to the round's end. `played` is left as it is; its order is
/// the order of playing. A note that is no note of the round is left out.
pub fn tighten(played: &[Note], rules: Rules, to: impl Fn(Ticks) -> Ticks) -> Vec<Note> {
    let round = rules.round.max(1);
    let shortest = rules.shortest.clamp(1, round);
    let is_note = |n: &&Note| (0..round).contains(&n.start) && (1..=round).contains(&n.length);
    let mut notes: Vec<Note> = played
        .iter()
        .filter(is_note)
        .map(|note| {
            let by = to(note.start).clamp(0, round) - note.start;
            let length = match rules.ends {
                Ends::Length => note.length,
                Ends::End => (note.length - by).clamp(shortest, round),
            };
            Note {
                start: (note.start + by) % round,
                length,
                ..*note
            }
        })
        .collect();
    // One key after the other, each in the order of the round. Of those that begin together, the one played first
    // stays first: the sort keeps their order.
    notes.sort_by_key(|note| (note.key, note.start));
    let mut out: Vec<Note> = Vec::with_capacity(notes.len());
    for of_key in notes.chunk_by(|a, b| a.key == b.key) {
        let from = out.len();
        for note in of_key {
            match out[from..].last_mut() {
                Some(last) if note.start - last.start < shortest => {
                    join(last, note, note.start - last.start, round);
                }
                _ => out.push(*note),
            }
        }
        // The last of a key and its first can lie on each other too, over the round's end.
        let last = out[out.len() - 1];
        let before = last.start - round - out[from].start;
        if out.len() - from > 1 && -before < shortest {
            out.pop();
            join(&mut out[from], &last, before, round);
        }
        // A note ends where the next one of its key begins.
        let count = out.len() - from;
        for at in 0..count {
            let next = out[from + (at + 1) % count].start;
            let note = &mut out[from + at];
            if count > 1 {
                note.length = note.length.min((next - note.start).rem_euclid(round));
            }
        }
    }
    out.sort_by_key(|note| (note.start, note.key));
    out
}

/// Make one note of two of one key. `other` begins `after` ticks after `into`, or before it if that is negative.
fn join(into: &mut Note, other: &Note, after: Ticks, round: Ticks) {
    into.length = into.length.max(after + other.length).min(round);
    into.velocity = into.velocity.max(other.velocity);
}

#[cfg(test)]
mod tests {
    use super::*;

    const RULES: Rules = Rules {
        round: 1_000,
        shortest: 10,
        ends: Ends::Length,
    };

    fn note(id: u32, start: Ticks, length: Ticks, key: u8) -> Note {
        Note {
            id,
            start,
            length,
            key,
            velocity: 64,
        }
    }

    /// Lines every hundred ticks, and the nearest of them. Half way goes to the later one.
    fn line(tick: Ticks) -> Ticks {
        (tick + 50) / 100 * 100
    }

    fn places(notes: &[Note]) -> Vec<(u32, Ticks, Ticks)> {
        notes.iter().map(|n| (n.id, n.start, n.length)).collect()
    }

    #[test]
    fn what_is_not_moved_stays_as_it_was_played() {
        let played = [
            note(1, 130, 50, 60),
            note(2, 7, 990, 62),
            note(3, 131, 20, 61),
        ];
        let same = tighten(&played, RULES, |tick| tick);
        // In order: by beginning, then by key.
        assert_eq!(same, [played[1], played[0], played[2]]);
    }

    #[test]
    fn a_beginning_goes_where_it_is_sent_and_the_end_follows_the_rule() {
        let played = [note(1, 130, 50, 60), note(2, 370, 50, 60)];
        let kept = tighten(&played, RULES, line);
        assert_eq!(places(&kept), [(1, 100, 50), (2, 400, 50)]);
        let ends = Rules {
            ends: Ends::End,
            ..RULES
        };
        // The ends stay on 180 and 420: one note is longer by 30, the other shorter by 30.
        assert_eq!(
            places(&tighten(&played, ends, line)),
            [(1, 100, 80), (2, 400, 20)]
        );
        // A beginning that is moved to its note's end or beyond leaves the shortest note.
        let short = [note(1, 60, 20, 60)];
        assert_eq!(places(&tighten(&short, ends, line)), [(1, 100, 10)]);
        // Done twice it is the same as done once.
        assert_eq!(tighten(&kept, RULES, line), kept);
    }

    #[test]
    fn the_rounds_end_is_its_beginning() {
        // Played a little before the one: it is meant for the one.
        let played = [note(1, 970, 40, 60), note(2, 500, 700, 62)];
        let moved = tighten(&played, RULES, line);
        assert_eq!(places(&moved), [(1, 0, 40), (2, 500, 700)]);
        // With its end kept, it loses what lay before the one.
        let ends = Rules {
            ends: Ends::End,
            ..RULES
        };
        assert_eq!(places(&tighten(&played, ends, line))[0], (1, 0, 10));
    }

    #[test]
    fn notes_of_one_key_that_land_on_each_other_are_one_note() {
        let mut soft = note(1, 95, 30, 60);
        soft.velocity = 40;
        let played = [soft, note(2, 108, 60, 60), note(3, 104, 20, 61)];
        // As played they are 13 ticks apart: two notes, and the first ends where the second begins.
        assert_eq!(
            places(&tighten(&played, RULES, |tick| tick)),
            [(1, 95, 13), (3, 104, 20), (2, 108, 60)]
        );
        // On the line they are one: it begins there, lasts as long as the longer and is as loud as the louder.
        let one = tighten(&played, RULES, line);
        assert_eq!(places(&one), [(1, 100, 60), (3, 100, 20)]);
        assert_eq!(one[0].velocity, 64);
        // Less than the shortest note apart is on each other too.
        let near = |tick| if tick == 95 { 100 } else { tick };
        assert_eq!(places(&tighten(&played, RULES, near))[0], (1, 100, 68));
    }

    #[test]
    fn a_note_ends_where_the_next_of_its_key_begins_also_over_the_rounds_end() {
        let played = [
            note(1, 100, 950, 60),
            note(2, 400, 700, 60),
            note(3, 400, 700, 61),
        ];
        // Key 60: the first ends at 400, the second goes over the end and stops at 100. Key 61 is alone and keeps all.
        assert_eq!(
            places(&tighten(&played, RULES, |tick| tick)),
            [(1, 100, 300), (2, 400, 700), (3, 400, 700)]
        );
        // The last of a key and its first lie on each other over the end: one note, from the first of the round.
        let seam = [
            note(1, 3, 50, 60),
            note(2, 996, 100, 60),
            note(3, 500, 20, 60),
        ];
        assert_eq!(
            places(&tighten(&seam, RULES, |tick| tick)),
            [(1, 3, 93), (3, 500, 20)]
        );
    }

    #[test]
    fn what_is_no_note_of_the_round_is_left_out() {
        let played = [
            note(1, -1, 10, 60),
            note(2, 1_000, 10, 60),
            note(3, 0, 0, 60),
            note(4, 0, 1_001, 60),
        ];
        assert!(tighten(&played, RULES, |tick| tick).is_empty());
        assert!(tighten(&[], RULES, line).is_empty());
    }
}
