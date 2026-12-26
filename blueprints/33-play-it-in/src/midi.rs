//! The notes as a MIDI file, for the piano roll or any other program.

use orrery_time::PPQ;
use scriptorium_midi::{Event, Format, Note as FileNote, Song, Time, Track, What, write};

use crate::phrase::{Note, ROUND};

/// Microseconds in a minute: a file says a tempo as the length of a quarter note.
const MINUTE: u32 = 60_000_000;

/// The notes that sound, as a file of one track with the tempo, the meter and the four bars' length.
///
/// A file has no round. A note that goes on over the round's end is written as two: up to the end, and its rest at
/// the beginning. `None` if a note is no note of the round or the tempo is none.
pub fn save(notes: &[Note], tempo: u32) -> Option<Vec<u8>> {
    let is_note = |n: &Note| (0..ROUND).contains(&n.start) && (1..=ROUND).contains(&n.length);
    if tempo == 0 || !notes.iter().all(is_note) {
        return None;
    }
    let at_start = |what| Event { tick: 0, what };
    let meter = What::Meter {
        numerator: 4,
        denominator: 4,
        // A metronome clicks on each quarter note, which has 24 of its clocks and 8 written 32nd notes.
        clocks: 24,
        thirty_seconds: 8,
    };
    let tempo = What::Tempo((MINUTE + tempo / 2) / tempo);
    let mut track = Track {
        events: vec![at_start(tempo), at_start(meter)],
        end: ROUND as u64,
    };
    let mut parts = Vec::with_capacity(notes.len() + 1);
    for note in notes {
        let part = |tick: i64, length: i64| FileNote {
            tick: tick as u64,
            length: length as u64,
            channel: 0,
            key: note.key,
            velocity: note.velocity,
            release: 64,
        };
        let over = note.start + note.length - ROUND;
        parts.push(part(note.start, note.length - over.max(0)));
        if over > 0 {
            parts.push(part(0, over));
        }
    }
    track.add_notes(&parts);
    let song = Song {
        format: Format::Single,
        // 26 880 ticks in a quarter note, which a file can say: its most is 32 767.
        time: Time::PerQuarter(PPQ as u16),
        tracks: vec![track],
    };
    write(&song).ok()
}

#[cfg(test)]
mod tests {
    use scriptorium_midi::read;

    use super::*;

    #[test]
    fn the_file_holds_the_notes_and_a_note_over_the_end_as_two() {
        let note = |id, start, length, key| Note {
            id,
            start,
            length,
            key,
            velocity: 90,
        };
        let notes = [
            note(1, 0, PPQ, 60),
            note(2, ROUND - 100, 300, 64),
            note(3, PPQ, ROUND - PPQ, 67),
        ];
        let song = read(&save(&notes, 97).unwrap()).unwrap().song;
        assert_eq!(song.time, Time::PerQuarter(26_880));
        let track = &song.tracks[0];
        assert_eq!(track.end, ROUND as u64);
        assert!(track.events.contains(&Event {
            tick: 0,
            what: What::Tempo(618_557)
        }));
        let mut found: Vec<(u64, u64, u8, u8)> = track
            .notes()
            .notes
            .iter()
            .map(|n| (n.tick, n.length, n.key, n.velocity))
            .collect();
        found.sort_unstable();
        let (quarter, round) = (PPQ as u64, ROUND as u64);
        assert_eq!(
            found,
            [
                (0, 200, 64, 90),
                (0, quarter, 60, 90),
                (quarter, round - quarter, 67, 90),
                (round - 100, 100, 64, 90),
            ]
        );
        // What is no note of the round is not written.
        assert_eq!(save(&[note(1, ROUND, 10, 60)], 100), None);
        assert_eq!(save(&[note(1, 0, 0, 60)], 100), None);
        assert_eq!(save(&notes, 0), None);
        assert!(save(&[], 100).is_some());
    }
}
