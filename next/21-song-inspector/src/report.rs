//! A song, or why it is refused, in lines for a terminal.

use std::fmt::Write;

use crate::{Edge, RATE, Refusal, Song, level, missing, plays_for, transitions};

/// So many missing transitions are named one by one.
const NAMED: usize = 8;

/// What `name` holds, or why it will not play.
pub fn text(name: &str, opened: &Result<Song, Refusal>) -> String {
    match opened {
        Ok(song) => self::song(name, song),
        Err(refusal) => self::refusal(name, refusal),
    }
}

/// A word of the song's own, for a line on a terminal: only its beginning if it is long, and with nothing in it that moves
/// the cursor, changes colours or turns the direction of the line. A song may come from a stranger.
fn plain(word: &str) -> String {
    const LETTERS: usize = 60;
    let turns = |c: char| matches!(c, '\u{200e}' | '\u{200f}' | '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}');
    let start: String = word.chars().take(LETTERS).collect();
    let more = if start.len() < word.len() { "…" } else { "" };
    let start = start.replace(|c: char| c.is_control() || turns(c), "\u{fffd}");
    format!("{start}{more}")
}

/// Minutes, seconds and tenths.
fn time(frames: usize) -> String {
    let tenths = (frames as f64 / f64::from(RATE) * 10.0).round() as u64;
    format!("{}:{:02}.{}", tenths / 600, tenths / 10 % 60, tenths % 10)
}

/// A length that is mostly short: milliseconds below a second.
fn short(frames: usize) -> String {
    let seconds = frames as f64 / f64::from(RATE);
    match frames < RATE as usize {
        true => format!("{:.0} ms", seconds * 1_000.0),
        false => format!("{seconds:.1} s"),
    }
}

/// A level in decibels below full level.
fn decibels(linear: f64) -> String {
    match linear < 1e-5 {
        true => "silent".into(),
        false => format!("{:.1} dB", 20.0 * linear.log10()),
    }
}

fn song(name: &str, song: &Song) -> String {
    let names: Vec<String> = song.scenes.iter().map(|scene| plain(&scene.name)).collect();
    let scene = |place: Option<usize>| place.map_or("silence", |place| names[place].as_str());
    let order: Vec<&str> = song.order.iter().map(|place| scene(Some(*place))).collect();
    let mut out = format!("{name}: a whole song\n\n");
    let _ = writeln!(out, "version   {}", song.format_version);
    let _ = writeln!(out, "id        {}", plain(&song.id));
    let _ = writeln!(
        out,
        "length    {} when it plays by itself",
        time(plays_for(song))
    );
    let _ = writeln!(out, "order     {}", order.join(", "));
    if let Some(stay) = &song.stay {
        let (from, to) = (time(stay.frames.start), time(stay.frames.end));
        let place = scene(song.order.get(stay.place).copied());
        let _ = writeln!(
            out,
            "stay      a listener can stay in {place} from {from} to {to}"
        );
    }

    let wide = names.iter().map(|name| name.chars().count());
    let wide = wide.max().unwrap_or(0).max(5);
    let _ = writeln!(
        out,
        "\n{:wide$}  LENGTH   TEMPO      LOUDEST    AVERAGE",
        "SCENE"
    );
    for (scene, name) in song.scenes.iter().zip(&names) {
        let level = level(scene.clip.samples());
        let bpm = scene
            .bpm
            .map_or("-".into(), |bpm| plain(&format!("{bpm} bpm")));
        let length = time(scene.clip.frames());
        let (peak, rms) = (decibels(level.peak), decibels(level.rms));
        let _ = writeln!(out, "{name:wide$}  {length:<7}  {bpm:<9}  {peak:<9}  {rms}");
    }

    let rows: Vec<[String; 4]> = transitions(song)
        .iter()
        .map(|transition| {
            let ends = format!("{} to {}", scene(transition.from), scene(transition.to));
            let length = short(transition.join.clip.frames());
            // Only a scene that meets itself can do without a sound of its own: it goes round as it is.
            let peak = match transition.join.clip.frames() {
                0 if transition.from == transition.to => "none needed".into(),
                _ => decibels(level(transition.join.clip.samples()).peak),
            };
            let heard = if transition.heard { "  heard" } else { "" };
            [ends, length, peak, heard.into()]
        })
        .collect();
    let wide = rows.iter().map(|row| row[0].chars().count());
    let wide = wide.max().unwrap_or(0).max(10);
    let _ = writeln!(out, "\n{:wide$}  LENGTH   LOUDEST", "TRANSITION");
    for [ends, length, peak, heard] in rows {
        let line = format!("{ends:wide$}  {length:<7}  {peak:<9}{heard}");
        let _ = writeln!(out, "{}", line.trim_end());
    }
    out.push_str(&ways(&missing(song), scene));
    let _ = writeln!(
        out,
        "\nheard: when the song plays by itself. The others are for a listener who chooses."
    );
    out
}

/// The ways a listener cannot go. A large song that lacks many names the first few.
fn ways<'a>(missing: &[(Edge, Edge)], name: impl Fn(Edge) -> &'a str) -> String {
    let mut out = String::new();
    for (from, to) in missing.iter().take(NAMED) {
        let (from, to) = (name(*from), name(*to));
        let _ = write!(
            out,
            "\nmissing: {from} to {to}. A listener cannot go that way."
        );
    }
    if missing.len() > NAMED {
        let _ = write!(out, "\nmissing: {} more", missing.len() - NAMED);
    }
    match missing {
        [] => out,
        _ => out + "\n",
    }
}

fn refusal(name: &str, refusal: &Refusal) -> String {
    match refusal.code {
        Some(code) => format!(
            "{name} will not play: {}\n{}\n",
            code.as_str(),
            refusal.message
        ),
        None => format!("{name} will not play: it is damaged\n{}\n", refusal.message),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// With names of 65 536 letters and more the columns were wider than a line can be written, and the program ended.
    #[test]
    fn names_from_a_stranger_stay_in_their_line() {
        let opened = crate::open(crate::selftest::EXAMPLE).unwrap();
        for (name, shown) in [
            ("n".repeat(100_000), "n".repeat(60) + "…"),
            (
                "\x1b[2J\x07\r\nfake".into(),
                "\u{fffd}[2J\u{fffd}\u{fffd}\u{fffd}fake".into(),
            ),
            ("\u{202e}gnp.exe".into(), "\u{fffd}gnp.exe".into()),
            ("Größe 日本".into(), "Größe 日本".to_owned()),
        ] {
            let mut song = opened.clone();
            (song.id, song.scenes[0].name, song.scenes[0].bpm) = (name.clone(), name, Some(1e308));
            let out = text("a.sasplay", &Ok(song));
            assert!(out.contains(&format!("id        {shown}\n")), "{out}");
            assert!(
                out.contains(&format!("\n{shown}  0:08.0   1000000")),
                "{out}"
            );
            assert!(out.lines().all(|line| line.chars().count() < 200), "{out}");
            assert!(!out.contains(['\x1b', '\r', '\x07', '\u{202e}']), "{out}");
        }
    }

    #[test]
    fn a_missing_way_is_said_and_many_are_counted() {
        let name = |edge: Edge| edge.map_or("silence", |place| ["A", "B"][place]);
        assert_eq!(ways(&[], name), "");
        let one = "\nmissing: B to A. A listener cannot go that way.\n";
        assert_eq!(ways(&[(Some(1), Some(0))], name), one);
        let many = ways(&[(Some(1), None); 11], name);
        assert_eq!(many.lines().count(), 10, "{many}");
        assert!(many.ends_with("\nmissing: 3 more\n"), "{many}");
    }

    #[test]
    fn lengths_and_levels_are_written_as_the_page_writes_them() {
        assert_eq!(time(0), "0:00.0");
        assert_eq!(time(384_000), "0:08.0");
        assert_eq!(time(48_000 * 754 + 24_000), "12:34.5");
        // 59.96 s is a minute to the tenth, not 0:60.0.
        assert_eq!(time(2_878_080), "1:00.0");
        assert_eq!(
            (short(2_400), short(47_999), short(48_000)),
            ("50 ms".into(), "1000 ms".into(), "1.0 s".into())
        );
        assert_eq!(
            (decibels(1.0), decibels(0.5), decibels(0.0)),
            ("0.0 dB".into(), "-6.0 dB".into(), "silent".into())
        );
    }
}
