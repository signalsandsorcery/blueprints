//! Keys, scales, chords and what leads from one chord to the next.
//!
//! # The line of fifths
//!
//! A note's *name* matters: F♯ and G♭ are one key on a piano and two different notes in a scale. So a note here is a
//! place on the line of fifths and not a number from 0 to 11:
//!
//! ```text
//!  … E♭ B♭  F  C  G  D  A  E  B  F♯ C♯ …
//!    −3 −2 −1  0  1  2  3  4  5  6  7
//! ```
//!
//! Seven neighbours on the line are a scale, in whatever order they are played. C major is −1 to 5. A minor is the same
//! seven. The letters repeat every seven places, one sharp higher, which gives every scale its right names for free.

use std::fmt::Write as _;

/// Scale degrees: seven notes, seven chords.
pub const DEGREES: usize = 7;

/// A note by name: its place on the line of fifths, with C at 0.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Note(pub i32);

impl Note {
    /// The key on a piano within the octave: 0 is C, 11 is B.
    pub fn pitch(self) -> i32 {
        (self.0 * 7).rem_euclid(12)
    }

    /// The name, such as "F♯".
    pub fn name(self) -> String {
        let letter = ["F", "C", "G", "D", "A", "E", "B"][(self.0 + 1).rem_euclid(7) as usize];
        let sharps = (self.0 + 1).div_euclid(7);
        let sign = if sharps < 0 { "♭" } else { "♯" };
        format!("{letter}{}", sign.repeat(sharps.unsigned_abs() as usize))
    }
}

/// A scale to build a key on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Scale {
    /// The major scale.
    Major,
    /// The natural minor scale.
    Minor,
    /// Minor with a raised seventh, for a dominant chord that pulls home.
    HarmonicMinor,
    /// Minor with a raised sixth.
    Dorian,
    /// Major with a lowered seventh.
    Mixolydian,
}

impl Scale {
    /// Every scale.
    pub const ALL: [Scale; 5] = [
        Scale::Major,
        Scale::Minor,
        Scale::HarmonicMinor,
        Scale::Dorian,
        Scale::Mixolydian,
    ];

    /// The name.
    pub fn name(self) -> &'static str {
        match self {
            Scale::Major => "major",
            Scale::Minor => "minor",
            Scale::HarmonicMinor => "harmonic minor",
            Scale::Dorian => "Dorian",
            Scale::Mixolydian => "Mixolydian",
        }
    }

    /// How many places below the tonic the scale's seven neighbours on the line of fifths begin.
    fn below(self) -> i32 {
        match self {
            Scale::Major => 1,
            Scale::Mixolydian => 2,
            Scale::Dorian => 3,
            Scale::Minor | Scale::HarmonicMinor => 4,
        }
    }
}

/// What a chord does in its key.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Function {
    /// At rest.
    Home,
    /// Moving away.
    Away,
    /// Wanting to go home.
    Tension,
}

/// A tonic and a scale.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Key {
    /// The first note.
    pub tonic: Note,
    /// The scale on it.
    pub scale: Scale,
}

impl Key {
    /// The key on a piano key (0 is C), with the name that needs the fewest sharps or flats. Where
    /// both need six, it is F♯ major and E♭ minor, as most music is written.
    pub fn on(pitch: i32, scale: Scale) -> Key {
        // Two names of one piano key are twelve places apart. The signature is the scale's distance from C major's.
        let signature = |tonic: i32| (tonic - scale.below() + 1).abs();
        let minor = matches!(scale, Scale::Minor | Scale::HarmonicMinor);
        let tonic = (-12..=12)
            .filter(|t| Note(*t).pitch() == pitch.rem_euclid(12))
            .min_by_key(|t| (signature(*t), if minor { *t } else { -t }))
            .unwrap_or(0);
        Key {
            tonic: Note(tonic),
            scale,
        }
    }

    /// The scale's note on a degree, counted from 0.
    pub fn note(&self, degree: usize) -> Note {
        // Two fifths up is one step of the scale up, an octave aside.
        let low = self.tonic.0 - self.scale.below();
        let place = (self.scale.below() + 2 * degree as i32).rem_euclid(7);
        let raised = self.scale == Scale::HarmonicMinor && degree % DEGREES == 6;
        Note(low + place + if raised { 7 } else { 0 })
    }

    /// "D major".
    pub fn name(&self) -> String {
        format!("{} {}", self.tonic.name(), self.scale.name())
    }

    /// The chord on a degree: every other note of the scale from there, three of them or four.
    pub fn chord(&self, degree: usize, sevenths: bool) -> Chord {
        let degree = degree % DEGREES;
        let size = if sevenths { 4 } else { 3 };
        Chord {
            degree,
            notes: (0..size)
                .map(|i| self.note((degree + 2 * i) % DEGREES))
                .collect(),
        }
    }
}

/// A chord of a key.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Chord {
    /// The degree it is built on, counted from 0.
    pub degree: usize,
    /// Its notes, the root first.
    pub notes: Vec<Note>,
}

/// The lowest key of the octave the bass note is played in (G2), and of the one the chord is played in (A3).
const BASS: i32 = 43;
const HAND: i32 = 57;

impl Chord {
    /// Semitones from the root to each other note.
    fn shape(&self) -> Vec<i32> {
        let root = self.notes[0].pitch();
        self.notes[1..]
            .iter()
            .map(|n| (n.pitch() - root).rem_euclid(12))
            .collect()
    }

    /// The symbol, such as "Am7".
    pub fn symbol(&self) -> String {
        let suffix = match self.shape()[..] {
            [4, 7] => "",
            [3, 7] => "m",
            [3, 6] => "dim",
            [4, 8] => "aug",
            [4, 7, 11] => "maj7",
            [4, 7, 10] => "7",
            [3, 7, 10] => "m7",
            [3, 7, 11] => "m(maj7)",
            [3, 6, 10] => "m7♭5",
            [3, 6, 9] => "dim7",
            [4, 8, 11] => "maj7♯5",
            _ => "?",
        };
        format!("{}{suffix}", self.notes[0].name())
    }

    /// The Roman numeral: capital for a major third, ° for diminished, + for augmented.
    pub fn roman(&self) -> String {
        let shape = self.shape();
        let numeral = ["I", "II", "III", "IV", "V", "VI", "VII"][self.degree];
        let mut text = if shape[0] == 4 {
            numeral.to_string()
        } else {
            numeral.to_lowercase()
        };
        text.push_str(match shape[1] {
            6 => "°",
            8 => "+",
            _ => "",
        });
        if shape.len() == 3 {
            text.push('7');
        }
        text
    }

    /// What the chord does. By degree, as beginners' books have it: the chords on 1, 3 and 6 share two notes with home,
    /// those on 5 and 7 have the note below the tonic.
    pub fn function(&self) -> Function {
        match self.degree {
            1 | 3 => Function::Away,
            4 | 6 => Function::Tension,
            _ => Function::Home,
        }
    }

    /// The piano keys to play: the root in the bass, then every note within one octave of the right hand. So from one
    /// chord to the next each note moves as little as it can.
    pub fn keys(&self) -> Vec<u8> {
        let at = |low: i32, note: Note| (low + (note.pitch() - low).rem_euclid(12)) as u8;
        let mut hand: Vec<u8> = self.notes.iter().map(|n| at(HAND, *n)).collect();
        hand.sort_unstable();
        let mut keys = vec![at(BASS, self.notes[0])];
        keys.append(&mut hand);
        keys
    }

    fn has(&self, pitch: i32) -> bool {
        self.notes.iter().any(|n| n.pitch() == pitch.rem_euclid(12))
    }

    /// What happens between this chord and the next.
    pub fn to(&self, next: &Chord) -> Move {
        let shared = next
            .notes
            .iter()
            .filter(|n| self.has(n.pitch()))
            .copied()
            .collect();
        let half_steps = next
            .notes
            .iter()
            .filter(|n| !self.has(n.pitch()))
            .filter_map(|n| {
                self.notes
                    .iter()
                    .find(|old| {
                        let by = (n.pitch() - old.pitch()).rem_euclid(12);
                        (by == 1 || by == 11) && !next.has(old.pitch())
                    })
                    .map(|old| (*old, *n))
            })
            .collect();
        Move {
            root: (next.notes[0].pitch() - self.notes[0].pitch()).rem_euclid(12),
            home: self.function() == Function::Tension && next.degree == 0,
            builds: self.function() == Function::Away && next.function() == Function::Tension,
            shared,
            half_steps,
        }
    }
}

/// What happens between two chords.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Move {
    /// Semitones the root goes up, 0 to 11. 5 up is the same as a fifth down.
    pub root: i32,
    /// From tension to the tonic.
    pub home: bool,
    /// From away to tension.
    pub builds: bool,
    /// The notes both have.
    pub shared: Vec<Note>,
    /// Notes that move by a half step, from and to.
    pub half_steps: Vec<(Note, Note)>,
}

impl Move {
    /// How strongly the first chord leads to the second. A rule of thumb, for pointing out good next chords:
    /// tension going home counts most, then a root that falls a fifth and tension that builds, then notes that slide or
    /// stay and a root that steps up.
    pub fn pull(&self) -> u32 {
        if self.root == 0 {
            return 0;
        }
        3 * u32::from(self.root == 5)
            + 4 * u32::from(self.home)
            + 3 * u32::from(self.builds)
            + u32::from(self.root == 2)
            + self.half_steps.len().min(2) as u32
            + self.shared.len().min(2) as u32
    }

    /// The reason in two or three words.
    pub fn tag(&self) -> String {
        if self.root == 0 {
            String::new()
        } else if self.home {
            "tension goes home".into()
        } else if self.builds {
            "builds tension".into()
        } else if self.root == 5 {
            "root falls a fifth".into()
        } else if self.shared.len() >= 2 {
            format!("shares {}", names(&self.shared))
        } else if let Some((from, to)) = self.half_steps.first() {
            format!("{} slides to {}", from.name(), to.name())
        } else if self.shared.is_empty() {
            "a fresh start".into()
        } else {
            format!("shares {}", names(&self.shared))
        }
    }

    /// The reasons in sentences.
    pub fn why(&self) -> String {
        if self.root == 0 {
            return String::new();
        }
        let mut text = match (self.home, self.builds) {
            (true, _) => "Tension goes home. ".to_string(),
            (_, true) => "Tension builds. ".to_string(),
            _ => String::new(),
        };
        match self.root {
            5 => text.push_str("The root falls a fifth, the strongest step. "),
            2 => text.push_str("The root steps up. "),
            7 => text.push_str("The root climbs a fifth. "),
            _ => {}
        }
        for (from, to) in &self.half_steps {
            let up = (to.pitch() - from.pitch()).rem_euclid(12) == 1;
            let way = if up { "up" } else { "down" };
            let _ = write!(text, "{} slides {way} to {}. ", from.name(), to.name());
        }
        match self.shared.len() {
            0 if self.half_steps.is_empty() => {
                text.push_str("Every note moves by a whole step or more. ");
            }
            0 => {}
            1 => {
                let _ = write!(text, "{} stays. ", names(&self.shared));
            }
            _ => {
                let _ = write!(text, "{} stay. ", names(&self.shared));
            }
        }
        text.truncate(text.trim_end().len());
        text
    }
}

fn names(notes: &[Note]) -> String {
    let names: Vec<String> = notes.iter().map(|n| n.name()).collect();
    match names.split_last() {
        Some((last, rest)) if !rest.is_empty() => format!("{} and {last}", rest.join(", ")),
        Some((last, _)) => last.clone(),
        None => String::new(),
    }
}

/// A key as JSON, for a page: its scale, its seven chords, and the move from each chord to each other.
pub fn describe(key: &Key, sevenths: bool) -> String {
    let list = |items: Vec<String>| format!("[{}]", items.join(","));
    // Every name is letters, digits, signs and spaces, so nothing needs escaping.
    let quote = |text: String| format!("\"{text}\"");
    let chords: Vec<Chord> = (0..DEGREES).map(|d| key.chord(d, sevenths)).collect();
    let chord = |c: &Chord| {
        let moves = chords.iter().map(|next| {
            let to = c.to(next);
            format!(
                "{{\"pull\":{},\"tag\":\"{}\",\"why\":\"{}\"}}",
                to.pull(),
                to.tag(),
                to.why()
            )
        });
        format!(
            "{{\"symbol\":\"{}\",\"roman\":\"{}\",\"function\":{},\"notes\":{},\"keys\":{},\"moves\":{}}}",
            c.symbol(),
            c.roman(),
            c.function() as u8,
            list(c.notes.iter().map(|n| quote(n.name())).collect()),
            list(c.keys().iter().map(u8::to_string).collect()),
            list(moves.collect()),
        )
    };
    let scale = (0..DEGREES).map(|d| key.note(d));
    format!(
        "{{\"name\":\"{}\",\"scale\":{},\"pitches\":{},\"chords\":{}}}",
        key.name(),
        list(scale.clone().map(|n| quote(n.name())).collect()),
        list(scale.map(|n| n.pitch().to_string()).collect()),
        list(chords.iter().map(chord).collect()),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn scale(pitch: i32, scale: Scale) -> String {
        let key = Key::on(pitch, scale);
        let names: Vec<_> = (0..DEGREES).map(|d| key.note(d).name()).collect();
        names.join(" ")
    }

    fn chords(pitch: i32, scale: Scale, sevenths: bool) -> String {
        let key = Key::on(pitch, scale);
        let all: Vec<_> = (0..DEGREES)
            .map(|d| key.chord(d, sevenths))
            .map(|c| format!("{}={}", c.roman(), c.symbol()))
            .collect();
        all.join(" ")
    }

    #[test]
    fn scales_have_every_letter_once_with_the_right_signs() {
        assert_eq!(scale(0, Scale::Major), "C D E F G A B");
        assert_eq!(scale(3, Scale::Major), "E♭ F G A♭ B♭ C D");
        assert_eq!(scale(6, Scale::Major), "F♯ G♯ A♯ B C♯ D♯ E♯");
        assert_eq!(scale(9, Scale::Minor), "A B C D E F G");
        assert_eq!(scale(1, Scale::Minor), "C♯ D♯ E F♯ G♯ A B");
        assert_eq!(scale(9, Scale::HarmonicMinor), "A B C D E F G♯");
        assert_eq!(scale(3, Scale::HarmonicMinor), "E♭ F G♭ A♭ B♭ C♭ D");
        assert_eq!(scale(2, Scale::Dorian), "D E F G A B C");
        assert_eq!(scale(7, Scale::Mixolydian), "G A B C D E F");
        for pitch in 0..12 {
            for s in Scale::ALL {
                let mut letters: Vec<char> = scale(pitch, s)
                    .split(' ')
                    .filter_map(|n| n.chars().next())
                    .collect();
                letters.sort_unstable();
                assert_eq!(
                    letters,
                    ['A', 'B', 'C', 'D', 'E', 'F', 'G'],
                    "{pitch} {s:?}"
                );
                assert_eq!(Key::on(pitch, s).note(0).pitch(), pitch);
            }
        }
    }

    #[test]
    fn chords_have_their_textbook_names() {
        assert_eq!(
            chords(0, Scale::Major, false),
            "I=C ii=Dm iii=Em IV=F V=G vi=Am vii°=Bdim"
        );
        assert_eq!(
            chords(0, Scale::Major, true),
            "I7=Cmaj7 ii7=Dm7 iii7=Em7 IV7=Fmaj7 V7=G7 vi7=Am7 vii°7=Bm7♭5"
        );
        assert_eq!(
            chords(9, Scale::HarmonicMinor, true),
            "i7=Am(maj7) ii°7=Bm7♭5 III+7=Cmaj7♯5 iv7=Dm7 V7=E7 VI7=Fmaj7 vii°7=G♯dim7"
        );
        for pitch in 0..12 {
            for s in Scale::ALL {
                for sevenths in [false, true] {
                    assert!(!chords(pitch, s, sevenths).contains('?'), "{pitch} {s:?}");
                }
            }
        }
    }

    #[test]
    fn the_dominant_goes_home_for_the_reasons_in_the_book() {
        let c = Key::on(0, Scale::Major);
        let to = c.chord(4, true).to(&c.chord(0, false));
        assert_eq!((to.root, to.home), (5, true));
        assert_eq!(to.half_steps, [(Note(5), Note(0)), (Note(-1), Note(4))]);
        assert_eq!(
            to.why(),
            "Tension goes home. The root falls a fifth, the strongest step. B slides up to C. F slides down to E. G stays."
        );
        // Of all seven chords, home is where G pulls the most.
        let g = c.chord(4, false);
        let pulls: Vec<u32> = (0..DEGREES)
            .map(|d| g.to(&c.chord(d, false)).pull())
            .collect();
        assert_eq!(pulls.iter().max(), Some(&pulls[0]));
        assert_eq!(pulls.iter().filter(|p| **p == pulls[0]).count(), 1);
        assert_eq!(pulls[4], 0);
        // From F the book goes to G or back to C, from Dm to G, from B diminished to C.
        let best = |degree: usize| {
            let from = c.chord(degree, false);
            let pull = |d: &usize| from.to(&c.chord(*d, false)).pull();
            let most = (0..DEGREES).map(|d| pull(&d)).max().unwrap_or(0);
            (0..DEGREES).filter(|d| pull(d) == most).collect::<Vec<_>>()
        };
        assert_eq!((best(1), best(6)), (vec![4], vec![0]));
        assert!(best(3).contains(&4), "{:?}", best(3));
    }

    #[test]
    fn a_chord_is_played_in_one_octave_over_its_root() {
        let c = Key::on(0, Scale::Major);
        assert_eq!(c.chord(0, false).keys(), [48, 60, 64, 67]);
        assert_eq!(c.chord(5, false).keys(), [45, 57, 60, 64]);
        for pitch in 0..12 {
            for s in Scale::ALL {
                for d in 0..DEGREES {
                    let keys = Key::on(pitch, s).chord(d, true).keys();
                    assert_eq!(keys.len(), 5);
                    assert!((43..55).contains(&keys[0]), "{keys:?}");
                    assert!(keys[1..].iter().all(|k| (57..69).contains(k)), "{keys:?}");
                    assert!(keys[1..].windows(2).all(|w| w[0] < w[1]), "{keys:?}");
                }
            }
        }
    }
}
