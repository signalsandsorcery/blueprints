//! The clip as a standard MIDI file, and a file as a clip.
//!
//! A file can hold much that one clip of a piano roll cannot: several tracks and channels, a tempo that changes, the
//! same key twice at a time, a song of an hour. [`open`] takes what fits and says in [`Left`] what did not, so nothing
//! is lost in silence. [`save`] writes all of a clip, and opening that file gives the same clip.

use std::fmt;

use procession::Ticks;
use scriptorium_midi::{Event, Format, Note as FileNote, Song, Time, Track, What, read, write};

use crate::clip::{Clip, MOST_BARS, MOST_BEATS, MOST_NOTES, Note, QUARTER, SHORTEST, TEMPOS};

/// The largest file that [`open`] looks at, in bytes.
pub const LARGEST: usize = 1 << 20;
/// A minute in microseconds: a file says how long a quarter note is, not how many there are in a minute.
const MINUTE: u32 = 60_000_000;

/// What a file had that the clip does not have.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Left {
    /// Notes that begin behind the last bar the roll can have.
    pub behind: usize,
    /// Notes that are shorter now or gone, because a key sounds once at a time and nothing reaches over the end.
    pub cut: usize,
    /// Changes of the tempo after the start. A clip has one tempo.
    pub tempos: usize,
    /// Changes of the meter after the start.
    pub meters: usize,
    /// The tempo of the file, if the roll cannot play it. The nearest it can play was taken.
    pub tempo: Option<u32>,
    /// The meter of the file, if the roll cannot show it. The clip is in 4/4.
    pub meter: Option<(u8, u8)>,
    /// Everything else: controllers, the pedal, the wheel, sounds, names, and what the reader stepped over.
    pub others: u64,
}

impl Left {
    /// Whether the clip is all there was.
    pub fn is_nothing(&self) -> bool {
        *self == Left::default()
    }
}

impl fmt::Display for Left {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let mut parts = Vec::new();
        let mut count = |what: &str, n: u64| {
            if n > 0 {
                parts.push(format!("{what}: {n}"));
            }
        };
        count("notes behind the last bar", self.behind as u64);
        count("notes cut short or left out", self.cut as u64);
        count("changes of tempo", self.tempos as u64);
        count("changes of meter", self.meters as u64);
        count("events that are not notes", self.others);
        if let Some(tempo) = self.tempo {
            parts.push(format!("its tempo of {tempo}"));
        }
        if let Some((beats, unit)) = self.meter {
            parts.push(format!("its meter of {beats}/{unit}"));
        }
        write!(f, "{}", parts.join(", "))
    }
}

/// Whether a file of `size` bytes is looked at.
pub fn fits(size: u64) -> Result<(), String> {
    match size > LARGEST as u64 {
        true => Err(format!(
            "the file has {size} bytes, and the most is {LARGEST}"
        )),
        false => Ok(()),
    }
}

/// A file as a clip, and what was left of the file. Or the reason why it is none.
///
/// All tracks and channels go into the one clip. Its length is the file's, in whole bars, at most sixteen.
pub fn open(bytes: &[u8]) -> Result<(Clip, Left), String> {
    fits(bytes.len() as u64)?;
    let file = read(bytes).map_err(|error| error.to_string())?;
    let Time::PerQuarter(per_quarter) = file.song.time else {
        return Err("its time is that of a film, which has no bars".into());
    };
    // A tick of the file in ticks of the clip, to the nearest.
    let per_quarter = u64::from(per_quarter);
    let ticks = |tick: u64| ((tick * QUARTER as u64 + per_quarter / 2) / per_quarter) as Ticks;

    let mut left = Left {
        others: file.skipped.metas + file.skipped.exclusives,
        ..Left::default()
    };
    // What the format says a file means that names neither: 120 quarter notes a minute, in 4/4.
    let (mut tempo, mut meter): (u32, (u8, u8)) = (500_000, (4, 4));
    let (mut notes, mut end): (Vec<Note>, Ticks) = (Vec::new(), 0);
    // One track after the other: in a file of several, tempo and meter are in the first.
    for track in &file.song.tracks {
        for event in &track.events {
            match event.what {
                What::NoteOn { .. } | What::NoteOff { .. } => {}
                What::Tempo(new) if event.tick == 0 => tempo = new,
                What::Tempo(new) => left.tempos += usize::from(new != tempo),
                What::Meter {
                    numerator,
                    denominator,
                    ..
                } => {
                    if event.tick == 0 {
                        meter = (numerator, denominator);
                    } else {
                        left.meters += usize::from((numerator, denominator) != meter);
                    }
                }
                _ => left.others += 1,
            }
        }
        let found = track.notes();
        left.others += found.stray;
        end = end.max(ticks(track.end));
        notes.extend(found.notes.iter().map(|note| {
            let start = ticks(note.tick);
            let length = ticks(note.tick + note.length) - start;
            Note {
                id: 0,
                start,
                // A note of no length is a click that nobody sees. It becomes the shortest that can be drawn.
                length: if length == 0 { SHORTEST } else { length },
                key: note.key,
                velocity: note.velocity,
            }
        }));
    }
    if notes.is_empty() {
        return Err("the file has no notes".into());
    }

    let mut clip = Clip::empty();
    let per_minute = (MINUTE + tempo / 2) / tempo;
    clip.tempo = per_minute.clamp(TEMPOS.0, TEMPOS.1);
    left.tempo = (clip.tempo != per_minute).then_some(per_minute);
    if (1..=MOST_BEATS).contains(&u16::from(meter.0)) && [2, 4, 8, 16].contains(&meter.1) {
        (clip.beats, clip.unit) = (meter.0.into(), meter.1.into());
    } else {
        left.meter = Some(meter);
    }
    end = notes.iter().map(Note::end).fold(end, Ticks::max);
    // Whole bars, and the last one may be partly empty.
    let bars = (end + clip.bar() - 1) / clip.bar();
    clip.bars = bars.clamp(1, Ticks::from(MOST_BARS)) as u32;

    let length = clip.length();
    let before = notes.len();
    notes.retain(|note| note.start < length);
    left.behind = before - notes.len();
    // Each gets a number, so that it is known again after the clip was brought in order.
    for (id, note) in (1..).zip(&mut notes) {
        note.id = id;
    }
    clip.notes = notes.clone();
    clip.tidy(&[]);
    let whole = |note: &&Note| notes[(note.id - 1) as usize] == **note;
    left.cut = notes.len() - clip.notes.iter().filter(whole).count();
    if clip.notes.len() > MOST_NOTES {
        let (count, bars) = (clip.notes.len(), clip.bars);
        return Err(format!(
            "its first {bars} bars have {count} notes, and the most is {MOST_NOTES}"
        ));
    }
    if !clip.is_sound() {
        return Err("the file gives no clip that can be played".into());
    }
    Ok((clip, left))
}

/// The clip as a file of one track: its tempo, its meter, its notes and its length. `None` if the clip is not one that
/// can be played.
pub fn save(clip: &Clip) -> Option<Vec<u8>> {
    if !clip.is_sound() {
        return None;
    }
    let at_start = |what| Event { tick: 0, what };
    let meter = What::Meter {
        numerator: clip.beats as u8,
        denominator: clip.unit as u8,
        // A metronome clicks on each beat. A quarter note has 24 of its clocks, and 8 written 32nd notes.
        clocks: (96 / clip.unit) as u8,
        thirty_seconds: 8,
    };
    let tempo = What::Tempo((MINUTE + clip.tempo / 2) / clip.tempo);
    let mut track = Track {
        events: vec![at_start(tempo), at_start(meter)],
        end: clip.length() as u64,
    };
    let notes = clip.notes.iter().map(|note| FileNote {
        tick: note.start as u64,
        length: note.length as u64,
        channel: 0,
        key: note.key,
        velocity: note.velocity,
        release: 64,
    });
    track.add_notes(&notes.collect::<Vec<_>>());
    let song = Song {
        format: Format::Single,
        // 26 880, which a file can say: its most is 32 767.
        time: Time::PerQuarter(QUARTER as u16),
        tracks: vec![track],
    };
    write(&song).ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Chance, the same at every run.
    struct Chance(u64);

    impl Chance {
        fn below(&mut self, most: u64) -> u64 {
            self.0 ^= self.0 << 13;
            self.0 ^= self.0 >> 7;
            self.0 ^= self.0 << 17;
            self.0 % most
        }
    }

    /// A note's number is the document's business, not the file's.
    fn unnumbered(clip: &Clip) -> Clip {
        let mut clip = clip.clone();
        clip.notes.iter_mut().for_each(|note| note.id = 0);
        clip
    }

    fn file(time: Time, tracks: Vec<Vec<Event>>) -> Vec<u8> {
        let tracks = tracks.into_iter().map(|events| Track {
            end: events.last().map_or(0, |event| event.tick),
            events,
        });
        let song = Song {
            format: Format::Tracks,
            time,
            tracks: tracks.collect(),
        };
        write(&song).unwrap()
    }

    fn on(tick: u64, key: u8) -> Event {
        let what = What::NoteOn {
            channel: 3,
            key,
            velocity: 90,
        };
        Event { tick, what }
    }

    fn off(tick: u64, key: u8) -> Event {
        let what = What::NoteOff {
            channel: 3,
            key,
            velocity: 0,
        };
        Event { tick, what }
    }

    #[test]
    fn a_note_of_no_length_gets_the_shortest_one() {
        let events = vec![on(0, 60), off(0, 60), on(480, 62), off(960, 62)];
        let (clip, _) = open(&file(Time::PerQuarter(480), vec![events])).unwrap();
        let notes: Vec<(Ticks, Ticks, u8)> = clip
            .notes
            .iter()
            .map(|note| (note.start, note.length, note.key))
            .collect();
        assert_eq!(notes, [(0, SHORTEST, 60), (QUARTER, QUARTER, 62)]);
    }

    #[test]
    fn a_saved_clip_opens_as_the_same_clip() {
        let mut chance = Chance(0x0C11_95EE);
        let mut clips = vec![Clip::demo()];
        // Every tempo the roll has: a file says it as the length of a quarter note, rounded to a microsecond.
        for tempo in TEMPOS.0..=TEMPOS.1 {
            clips.push(Clip {
                tempo,
                ..Clip::demo()
            });
        }
        while clips.len() < 600 {
            let mut clip = Clip {
                bars: 1 + chance.below(16) as u32,
                beats: 1 + chance.below(12) as u16,
                unit: [2, 4, 8, 16][chance.below(4) as usize],
                tempo: 30 + chance.below(271) as u32,
                notes: Vec::new(),
            };
            let length = clip.length() as u64;
            clip.notes = (1..=1 + chance.below(80) as u32)
                .map(|id| Note {
                    id,
                    start: chance.below(length) as Ticks,
                    length: 1 + chance.below(3 * QUARTER as u64) as Ticks,
                    // Few keys, so that notes often meet on one.
                    key: 58 + chance.below(5) as u8,
                    velocity: 1 + chance.below(127) as u8,
                })
                .collect();
            clip.tidy(&[]);
            clips.push(clip);
        }
        for (n, clip) in clips.iter().enumerate() {
            let bytes = save(clip).unwrap();
            // The file says the tempo as the length of a quarter note, to the nearest microsecond.
            let events = &read(&bytes).unwrap().song.tracks[0].events;
            let said = events.iter().find_map(|event| match event.what {
                What::Tempo(quarter) => Some(quarter),
                _ => None,
            });
            let nearest = (60_000_000.0 / f64::from(clip.tempo)).round() as u32;
            assert_eq!(said, Some(nearest), "clip {n}");
            let (found, left) = open(&bytes).unwrap();
            assert_eq!(unnumbered(&found), unnumbered(clip), "clip {n}");
            assert!(
                left.is_nothing() && left.to_string().is_empty(),
                "clip {n}: {left}"
            );
        }
    }

    #[test]
    fn a_clip_that_cannot_be_played_is_not_saved() {
        let mut clip = Clip::demo();
        clip.tempo = 0;
        assert_eq!(save(&clip), None);
    }

    #[test]
    fn a_file_becomes_a_clip_and_what_does_not_fit_is_counted() {
        let at = |tick, what| Event { tick, what };
        let meter = |numerator, denominator| What::Meter {
            numerator,
            denominator,
            clocks: 24,
            thirty_seconds: 8,
        };
        let pedal = What::Control {
            channel: 3,
            controller: 64,
            value: 127,
        };
        // 480 ticks to a quarter note, three quarters to a bar: a bar is 1440 ticks.
        let first = vec![
            at(0, What::Tempo(666_667)),
            at(0, meter(3, 4)),
            at(960, What::Tempo(500_000)),
            at(1440, meter(4, 4)),
        ];
        let second = vec![
            at(0, pedal),
            on(0, 60),
            // The same key again while it sounds: the first ends where this one begins.
            on(240, 60),
            off(480, 60),
            off(480, 60),
            on(480, 64),
            off(720, 64),
            // An end with no note.
            off(800, 70),
            // In bar 21, which the roll does not have.
            on(20 * 1440, 67),
            off(20 * 1440 + 480, 67),
        ];
        let (clip, left) = open(&file(Time::PerQuarter(480), vec![first, second])).unwrap();
        let quarter = QUARTER;
        let note = |start, length, key| Note {
            id: 0,
            start,
            length,
            key,
            velocity: 90,
        };
        let expected = Clip {
            bars: 16,
            beats: 3,
            unit: 4,
            tempo: 90,
            notes: vec![
                note(0, quarter / 2, 60),
                note(quarter / 2, quarter / 2, 60),
                note(quarter, quarter / 2, 64),
            ],
        };
        assert_eq!(unnumbered(&clip), expected);
        let counted = Left {
            behind: 1,
            cut: 1,
            tempos: 1,
            meters: 1,
            others: 2,
            ..Left::default()
        };
        assert_eq!(left, counted);
        assert_eq!(
            left.to_string(),
            "notes behind the last bar: 1, notes cut short or left out: 1, changes of tempo: 1, changes of meter: 1, \
             events that are not notes: 2"
        );
        assert!(clip.is_sound());
    }

    #[test]
    fn a_tick_of_any_size_falls_on_the_nearest_tick_of_the_clip() {
        // 1000 ticks to a quarter note do not divide 26 880. A third of a quarter note, and a note of one tick.
        let events = vec![on(333, 60), off(334, 60), on(1000, 62), off(2000, 62)];
        let (clip, _) = open(&file(Time::PerQuarter(1000), vec![events])).unwrap();
        let starts: Vec<(Ticks, Ticks)> = clip.notes.iter().map(|n| (n.start, n.length)).collect();
        assert_eq!(starts, [(8951, 27), (QUARTER, QUARTER)]);
    }

    #[test]
    fn a_tempo_or_a_meter_the_roll_does_not_have_is_replaced_and_told() {
        let with = |what| {
            let events = vec![Event { tick: 0, what }, on(0, 60), off(480, 60)];
            open(&file(Time::PerQuarter(480), vec![events])).unwrap()
        };
        let meter = |numerator, denominator| What::Meter {
            numerator,
            denominator,
            clocks: 24,
            thirty_seconds: 8,
        };
        let (clip, left) = with(What::Tempo(100_000));
        assert_eq!((clip.tempo, left.tempo), (300, Some(600)));
        let (clip, left) = with(What::Tempo(16_000_000));
        assert_eq!((clip.tempo, left.tempo), (30, Some(4)));
        let (clip, left) = with(What::Tempo(600_000));
        assert_eq!((clip.tempo, left.tempo), (100, None));
        for odd in [(13, 4), (7, 1), (4, 32)] {
            let (clip, left) = with(meter(odd.0, odd.1));
            assert_eq!((clip.beats, clip.unit, left.meter), (4, 4, Some(odd)));
            assert_eq!(
                left.to_string(),
                format!("its meter of {}/{}", odd.0, odd.1)
            );
        }
        let (clip, left) = with(meter(12, 16));
        assert_eq!((clip.beats, clip.unit, left.meter), (12, 16, None));
        // No tempo and no meter in the file: 120 and 4/4, as the format says.
        let (clip, left) = open(&file(
            Time::PerQuarter(96),
            vec![vec![on(0, 60), off(96, 60)]],
        ))
        .unwrap();
        assert_eq!(
            (clip.tempo, clip.beats, clip.unit, clip.bars),
            (120, 4, 4, 1)
        );
        assert!(left.is_nothing());
    }

    #[test]
    fn a_file_that_is_no_clip_is_refused_with_a_reason() {
        let refused = |bytes: &[u8]| open(bytes).unwrap_err();
        assert_eq!(refused(b"RIFF...."), "not a MIDI file (at byte 0)");
        assert!(refused(b"MThd\0\0\0\x06\0\x02\0\x01\x01\xE0").contains("type 2"));
        let film = Time::Film {
            frames: 25,
            ticks: 40,
        };
        let notes = vec![on(0, 60), off(480, 60)];
        assert!(refused(&file(film, vec![notes.clone()])).contains("film"));
        let no_notes = vec![Event {
            tick: 0,
            what: What::Tempo(500_000),
        }];
        assert_eq!(
            refused(&file(Time::PerQuarter(480), vec![no_notes])),
            "the file has no notes"
        );
        // One note more than the roll holds: sixteenths on eight keys.
        let mut many = Vec::new();
        for n in 0..=MOST_NOTES as u64 {
            let (tick, key) = (120 * (n / 8), 60 + (n % 8) as u8);
            many.push(vec![on(tick, key), off(tick + 120, key)]);
        }
        let text = refused(&file(Time::PerQuarter(480), many.clone()));
        assert_eq!(
            text,
            "its first 9 bars have 1025 notes, and the most is 1024"
        );
        many.pop();
        assert_eq!(
            open(&file(Time::PerQuarter(480), many))
                .unwrap()
                .0
                .notes
                .len(),
            MOST_NOTES
        );
        // A file of more than a megabyte is not looked at: it says so at once, whatever is in it.
        let mut large = file(Time::PerQuarter(480), vec![notes]);
        large.resize(LARGEST + 1, 0);
        assert!(refused(&large).starts_with("the file has 1048577 bytes"));
        large.pop();
        assert!(open(&large).is_ok());
    }
}
