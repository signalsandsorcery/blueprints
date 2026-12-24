//! The text of a tune, and what is wrong with it.
//!
//! A mistake is named with its line, its column and what was expected there. The column counts letters, not bytes, as an
//! editor does.

use std::fmt;

use orrery_time::PPQ;

/// Ticks of a bar. Every bar has four beats.
pub const BAR: i64 = 4 * PPQ;
/// The slowest and the fastest tempo, in beats a minute.
const TEMPOS: (u16, u16) = (40, 240);
const MOST_TRACKS: usize = 8;
/// The most bars of a scene.
const MOST_BARS: i64 = 64;
/// The most steps of one bar.
const MOST_STEPS: usize = 64;
/// The most notes of one step.
const MOST_NOTES: usize = 8;
/// The most places of an order.
const MOST_PLACES: usize = 32;
/// The quietest and the loudest level of a track, in decibels.
const LEVELS: (f32, f32) = (-40.0, 12.0);
/// The longest name.
const MOST_LETTERS: usize = 24;
/// The most time that all scenes take together, in minutes. The app holds every scene in memory.
const MOST_MINUTES: i64 = 10;
/// The words a line can begin with, which are no names for a track.
const WORDS: [&str; 4] = ["tempo", "track", "scene", "order"];

/// The sound of a track.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Sound {
    /// Two bright waves side by side.
    Saw,
    /// Hollow, like an old computer game.
    Square,
    /// Round and slow to begin.
    Soft,
    /// Struck, and then it rings.
    Bell,
    /// Drums, by letter: see [`DRUMS`].
    Kit,
}

/// Every sound with its name in the text.
pub const SOUNDS: [(&str, Sound); 5] = [
    ("saw", Sound::Saw),
    ("square", Sound::Square),
    ("soft", Sound::Soft),
    ("bell", Sound::Bell),
    ("kit", Sound::Kit),
];

/// The kit's letters, each with its key, and what they stand for.
pub const DRUMS: [(&str, u8, &str); 5] = [
    ("k", 36, "kick"),
    ("s", 38, "snare"),
    ("c", 39, "clap"),
    ("h", 42, "closed hat"),
    ("o", 46, "open hat"),
];

/// One instrument.
#[derive(Clone, Debug, PartialEq)]
pub struct Track {
    /// Its name in the text.
    pub name: String,
    /// What it sounds like.
    pub sound: Sound,
    /// How much louder or quieter than by itself, in decibels.
    pub level: f32,
}

/// One note, in ticks from the start of its line.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Note {
    /// Where it starts.
    pub start: i64,
    /// How long its key is down.
    pub length: i64,
    /// Its MIDI key: 60 is c4.
    pub key: u8,
}

/// Where a step stands in the text, for a page that shows what sounds.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Step {
    /// Where it starts, in ticks from the start of its line's sound.
    pub start: i64,
    /// Its first letter in the line, from 1.
    pub column: usize,
    /// How many letters it has.
    pub letters: usize,
}

/// What one track plays in a scene, again and again until the scene is over.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Part {
    /// The track, by its place in [`Tune::tracks`].
    pub track: usize,
    /// The notes, in the order they start.
    pub notes: Vec<Note>,
    /// After how many ticks it begins again.
    pub length: i64,
    /// Its line in the text, from 1.
    pub line: usize,
    /// All its steps, rests too.
    pub steps: Vec<Step>,
}

/// One scene.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Scene {
    /// Its name.
    pub name: String,
    /// Its length in bars.
    pub bars: i64,
    /// Its line in the text, from 1.
    pub line: usize,
    /// What the tracks play.
    pub parts: Vec<Part>,
}

/// A whole tune.
#[derive(Clone, Debug, PartialEq)]
pub struct Tune {
    /// Beats a minute.
    pub tempo: u16,
    /// The instruments.
    pub tracks: Vec<Track>,
    /// The scenes, as the text gives them.
    pub scenes: Vec<Scene>,
    /// The order they are played in, by their places in [`Tune::scenes`].
    pub order: Vec<usize>,
}

/// A mistake in the text.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Mistake {
    /// The line, from 1.
    pub line: usize,
    /// The letter in that line, from 1.
    pub column: usize,
    /// How many letters are wrong. 0 if something is missing there.
    pub letters: usize,
    /// What was expected.
    pub what: String,
}

impl fmt::Display for Mistake {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "line {}, column {}: {}",
            self.line, self.column, self.what
        )
    }
}

/// A word, and where it stands.
#[derive(Clone, Copy)]
struct Word<'a> {
    text: &'a str,
    line: usize,
    column: usize,
}

impl Word<'_> {
    /// The word for a sentence: only its beginning if it is long, and with nothing in it that moves a terminal's cursor.
    fn shown(&self) -> String {
        const LETTERS: usize = 40;
        let start: String = self.text.chars().take(LETTERS).collect();
        let more = if start.len() < self.text.len() {
            "…"
        } else {
            ""
        };
        format!("{start:?}{more}")
    }

    fn letters(self) -> usize {
        self.text.chars().count()
    }

    fn wrong<T>(self, what: impl Into<String>) -> Result<T, Mistake> {
        Err(Mistake {
            line: self.line,
            column: self.column,
            letters: self.letters(),
            what: what.into(),
        })
    }
}

/// The words of one line.
struct Line<'a> {
    words: Vec<Word<'a>>,
    /// An empty word where the line ends.
    end: Word<'a>,
}

impl<'a> Line<'a> {
    /// The words up to a `#`. A `|` is a word of its own.
    ///
    /// `#` also makes a note sharp, as in `f#3`. So it begins a remark only at the start of a word.
    fn new(line: usize, text: &'a str) -> Line<'a> {
        let word = |text, column| Word { text, line, column };
        let mut words: Vec<Word<'a>> = Vec::new();
        let mut open = None;
        let mut end = 1;
        for (column, (at, letter)) in text.char_indices().chain([(text.len(), ' ')]).enumerate() {
            if (letter.is_whitespace() || letter == '|')
                && let Some((from, first)) = open.take()
            {
                words.push(word(&text[from..at], first));
            }
            if letter == '#' && open.is_none() {
                break;
            }
            if letter == '|' {
                words.push(word("|", column + 1));
            } else if !letter.is_whitespace() && open.is_none() {
                open = Some((at, column + 1));
            }
            if !letter.is_whitespace() {
                end = column + 2;
            }
        }
        Line {
            words,
            end: word("", end),
        }
    }

    /// The word at this place, or the end of the line.
    fn word(&self, at: usize) -> Word<'a> {
        self.words.get(at).copied().unwrap_or(self.end)
    }

    /// Nothing may stand from this place on.
    fn over(&self, at: usize) -> Result<(), Mistake> {
        match self.words.get(at) {
            Some(word) => word.wrong(format!(
                "expected the end of the line, not {}",
                word.shown()
            )),
            None => Ok(()),
        }
    }
}

/// Reads a tune, or names the first mistake.
pub fn read(text: &str) -> Result<Tune, Mistake> {
    let mut tempo = None;
    let mut tracks: Vec<Track> = Vec::new();
    let mut scenes: Vec<Scene> = Vec::new();
    // The word that begins each scene, for what is only seen at the end.
    let mut heads = Vec::new();
    let mut order = None;
    // Some editors begin a file with a mark that nobody sees.
    let text = text.strip_prefix('\u{feff}').unwrap_or(text);
    for (at, line) in text.lines().enumerate() {
        let line = Line::new(at + 1, line);
        let first = line.word(0);
        match first.text {
            "" => {}
            "tempo" if tempo.is_some() => return first.wrong("a tune has one tempo"),
            "tempo" => tempo = Some(read_tempo(&line)?),
            "track" => tracks.push(read_track(&line, &tracks)?),
            "scene" => {
                scenes.push(read_scene(&line, &scenes)?);
                heads.push(first);
            }
            "order" if order.is_some() => return first.wrong("a tune has one order"),
            "order" => order = Some(line),
            name => {
                let shown = first.shown();
                let Some(track) = tracks.iter().position(|track| track.name == name) else {
                    let names = WORDS.into_iter();
                    let names = names.chain(tracks.iter().map(|track| track.name.as_str()));
                    let names = names.collect::<Vec<_>>().join(", ");
                    return first.wrong(format!(
                        "expected a line that begins with {names}, not {shown}"
                    ));
                };
                let Some(scene) = scenes.last_mut() else {
                    return first.wrong("the notes of a track stand below a scene");
                };
                if scene.parts.iter().any(|part| part.track == track) {
                    return first.wrong(format!("{name} has a line in {} already", scene.name));
                }
                let part = read_part(&line, track, tracks[track].sound, scene.bars)?;
                scene.parts.push(part);
            }
        }
    }

    let end = Word {
        text: "",
        line: text.lines().count().max(1),
        column: 1,
    };
    let Some(tempo) = tempo else {
        return end.wrong("the tune has no tempo; write a line such as: tempo 110");
    };
    if scenes.is_empty() {
        return end.wrong("the tune has no scene; write a line such as: scene Verse 4 bars");
    }
    for (scene, head) in scenes.iter().zip(&heads) {
        if scene.parts.iter().all(|part| part.notes.is_empty()) {
            return head.wrong(format!("{} has no notes", scene.name));
        }
    }
    let bars: i64 = scenes.iter().map(|scene| scene.bars).sum();
    if bars * 4 > MOST_MINUTES * i64::from(tempo) {
        return end.wrong(format!(
            "the scenes together are longer than {MOST_MINUTES} minutes"
        ));
    }
    let Some(order) = order else {
        return end.wrong("the tune has no order; write a line such as: order Verse Chorus Verse");
    };
    let order = read_order(&order, &scenes)?;
    for (at, head) in heads.iter().enumerate() {
        if !order.contains(&at) {
            return head.wrong(format!("{} is not in the order", scenes[at].name));
        }
    }
    Ok(Tune {
        tempo,
        tracks,
        scenes,
        order,
    })
}

fn read_tempo(line: &Line<'_>) -> Result<u16, Mistake> {
    let tempo = line.word(1).text.parse().ok();
    let Some(tempo) = tempo.filter(|t| (TEMPOS.0..=TEMPOS.1).contains(t)) else {
        return line.word(1).wrong(format!(
            "expected a tempo, a whole number from {} to {}",
            TEMPOS.0, TEMPOS.1
        ));
    };
    line.over(2)?;
    Ok(tempo)
}

/// A name for a track or a scene.
fn read_name(word: Word<'_>, what: &str) -> Result<String, Mistake> {
    let good = (1..=MOST_LETTERS).contains(&word.text.chars().count())
        && (word.text.chars()).all(|c| c.is_alphanumeric() || c == '-' || c == '_');
    if !good {
        return word.wrong(format!(
            "expected a name for the {what}: up to {MOST_LETTERS} letters, digits, - and _"
        ));
    }
    Ok(word.text.to_owned())
}

fn read_track(line: &Line<'_>, tracks: &[Track]) -> Result<Track, Mistake> {
    let word = |at| line.word(at);
    if tracks.len() == MOST_TRACKS {
        return word(0).wrong(format!("a tune has at most {MOST_TRACKS} tracks"));
    }
    let name = read_name(word(1), "track")?;
    if WORDS.contains(&name.as_str()) {
        return word(1).wrong(format!("a track cannot be called {name}"));
    }
    if tracks.iter().any(|track| track.name == name) {
        return word(1).wrong(format!("there is a track {name} already"));
    }
    let Some(&(_, sound)) = SOUNDS.iter().find(|(name, _)| *name == word(2).text) else {
        let names = SOUNDS.map(|(name, _)| name).join(", ");
        return word(2).wrong(format!("expected a sound: {names}"));
    };
    let mut level = 0.0;
    if !word(3).text.is_empty() {
        let given = word(3).text.parse().ok();
        let Some(given) = given.filter(|l| (LEVELS.0..=LEVELS.1).contains(l)) else {
            return word(3).wrong(format!(
                "expected a level in decibels, from {} to {}",
                LEVELS.0, LEVELS.1
            ));
        };
        level = given;
    }
    line.over(4)?;
    Ok(Track { name, sound, level })
}

fn read_scene(line: &Line<'_>, scenes: &[Scene]) -> Result<Scene, Mistake> {
    let word = |at| line.word(at);
    if scenes.len() == runepact_writer::MOST_SCENES {
        return word(0).wrong(format!(
            "a song has at most {} scenes",
            runepact_writer::MOST_SCENES
        ));
    }
    let name = read_name(word(1), "scene")?;
    if scenes.iter().any(|scene| scene.name == name) {
        return word(1).wrong(format!("there is a scene {name} already"));
    }
    let bars = word(2).text.parse().ok();
    let Some(bars) = bars.filter(|bars| (1..=MOST_BARS).contains(bars)) else {
        return word(2).wrong(format!("expected how many bars, from 1 to {MOST_BARS}"));
    };
    if !["bar", "bars"].contains(&word(3).text) {
        return word(3).wrong("expected the word bars");
    }
    line.over(4)?;
    Ok(Scene {
        name,
        bars,
        line: line.end.line,
        parts: Vec::new(),
    })
}

fn read_order(line: &Line<'_>, scenes: &[Scene]) -> Result<Vec<usize>, Mistake> {
    let mut order = Vec::new();
    for word in &line.words[1..] {
        let Some(at) = scenes.iter().position(|scene| scene.name == word.text) else {
            let names: Vec<&str> = scenes.iter().map(|s| s.name.as_str()).collect();
            return word.wrong(format!(
                "expected a scene: {}, not {}",
                names.join(", "),
                word.shown()
            ));
        };
        if order.last() == Some(&at) {
            return word.wrong(format!(
                "{0} cannot follow itself: give {0} more bars, or make a second scene like it",
                word.text
            ));
        }
        if order.len() == MOST_PLACES {
            return word.wrong(format!("an order has at most {MOST_PLACES} places"));
        }
        order.push(at);
    }
    match order.is_empty() {
        true => (line.end).wrong("expected the scenes in the order they are played"),
        false => Ok(order),
    }
}

/// The notes of a line, for a scene of `most` bars.
fn read_part(line: &Line<'_>, track: usize, sound: Sound, most: i64) -> Result<Part, Mistake> {
    let mut notes: Vec<Note> = Vec::new();
    let mut all = Vec::new();
    // How many of the last notes a `-` holds: those of the step before.
    let mut held = 0;
    let mut bar = 0;
    let mut from = 1;
    loop {
        let rest = &line.words[from.min(line.words.len())..];
        let count = (rest.iter().position(|word| word.text == "|")).unwrap_or(rest.len());
        let steps = &rest[..count];
        if steps.is_empty() {
            return line
                .word(from)
                .wrong("expected a note, `.` or `-` in this bar");
        }
        if bar == most {
            return steps[0].wrong(format!("the scene has no bar {}", bar + 1));
        }
        if let Some(word) = steps.get(MOST_STEPS) {
            return word.wrong(format!("a bar has at most {MOST_STEPS} steps"));
        }
        // The steps share the bar evenly, whatever their number, to the tick.
        let tick = |step: usize| bar * BAR + step as i64 * BAR / count as i64;
        for (step, word) in steps.iter().enumerate() {
            let (start, length) = (tick(step), tick(step + 1) - tick(step));
            all.push(Step {
                start,
                column: word.column,
                letters: word.letters(),
            });
            match word.text {
                "." => held = 0,
                "-" if held == 0 => return word.wrong("`-` holds a note, and none sounds here"),
                "-" => {
                    let first = notes.len() - held;
                    for note in &mut notes[first..] {
                        note.length += length;
                    }
                }
                _ => {
                    let keys = read_keys(*word, sound)?;
                    held = keys.len();
                    notes.extend(keys.into_iter().map(|key| Note { start, length, key }));
                }
            }
        }
        bar += 1;
        from += count + 1;
        if from > line.words.len() {
            return Ok(Part {
                track,
                notes,
                length: bar * BAR,
                line: line.end.line,
                steps: all,
            });
        }
    }
}

/// The keys of one step: one name, or several with `+` between them.
fn read_keys(word: Word<'_>, sound: Sound) -> Result<Vec<u8>, Mistake> {
    let mut keys = Vec::new();
    let mut column = word.column;
    for name in word.text.split('+') {
        let here = Word {
            text: name,
            column,
            ..word
        };
        let found = match sound {
            Sound::Kit => DRUMS.iter().find(|(letter, ..)| *letter == name),
            _ => None,
        };
        let key = match sound {
            Sound::Kit => found.map(|(_, key, _)| *key),
            _ => key(name),
        };
        let Some(key) = key else {
            let wanted = match sound {
                Sound::Kit => {
                    let drums = DRUMS.map(|(letter, _, drum)| format!("{letter} ({drum})"));
                    format!("a drum: {}", drums.join(", "))
                }
                _ => "a note such as c2, eb3 or f#4".into(),
            };
            let shown = Word { text: name, ..here }.shown();
            return here.wrong(format!(
                "expected {wanted}, `.` for a rest or `-` to hold, not {shown}"
            ));
        };
        if keys.contains(&key) {
            return here.wrong(format!("{name} is in this step already"));
        }
        if keys.len() == MOST_NOTES {
            return here.wrong(format!("a step has at most {MOST_NOTES} notes"));
        }
        keys.push(key);
        column += name.chars().count() + 1;
    }
    Ok(keys)
}

/// The MIDI key of a note's name: a letter, perhaps `#` or `b`, and an octave from 0 to 8.
fn key(name: &str) -> Option<u8> {
    let (letter, rest) = name.split_at_checked(1)?;
    let step = match letter.to_ascii_lowercase().as_str() {
        "c" => 0,
        "d" => 2,
        "e" => 4,
        "f" => 5,
        "g" => 7,
        "a" => 9,
        "b" => 11,
        _ => return None,
    };
    let (bend, octave) = match rest.as_bytes() {
        [octave] => (0, *octave),
        [b'#', octave] => (1, *octave),
        [b'b', octave] => (-1, *octave),
        _ => return None,
    };
    let octave = octave.checked_sub(b'0').filter(|octave| *octave <= 8)?;
    u8::try_from(12 * (i32::from(octave) + 1) + step + bend).ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    const TUNE: &str = "tempo 120\ntrack bass saw -6\ntrack drums kit\nscene A 2 bars\n";

    /// Start and length in eighths of a beat, and the key.
    fn notes(line: &str) -> Vec<(i64, i64, u8)> {
        let tune = read(&format!("{TUNE}{line}\norder A")).unwrap();
        let notes = tune.scenes[0].parts[0].notes.iter();
        let eighths = |ticks: i64| ticks * 8 / PPQ;
        notes
            .map(|n| (eighths(n.start), eighths(n.length), n.key))
            .collect()
    }

    #[test]
    fn the_steps_of_a_bar_share_it_evenly() {
        assert_eq!(notes("bass c2 . g2 ."), [(0, 8, 36), (16, 8, 43)]);
        assert_eq!(notes("bass c2 - . f#3"), [(0, 16, 36), (24, 8, 54)]);
        assert_eq!(notes("bass c2|-"), [(0, 64, 36)]);
        assert_eq!(notes("bass c4+eb4"), [(0, 32, 60), (0, 32, 63)]);
        assert_eq!(
            notes("drums k+h # a remark | . ."),
            [(0, 32, 36), (0, 32, 42)]
        );
        // Eleven do not divide a bar: no tick is lost and no two notes overlap.
        let tune = read(&format!("{TUNE}drums k k k k k k k k k k k\norder A"));
        let notes = &tune.unwrap().scenes[0].parts[0].notes;
        assert!(
            notes
                .windows(2)
                .all(|p| p[0].start + p[0].length == p[1].start)
        );
        assert_eq!(notes[10].start + notes[10].length, BAR);
    }

    #[test]
    fn names_are_keys() {
        let keys = ["c4", "C4", "a4", "bb3", "b#3", "cb4", "g8", "c0"].map(key);
        let want = [60, 60, 69, 58, 60, 59, 115, 12].map(Some);
        assert_eq!(keys, want);
        for no in ["", "c", "h2", "c9", "c-1", "c44", "cc4", "é4", "4"] {
            assert_eq!(key(no), None, "{no}");
        }
    }
}
