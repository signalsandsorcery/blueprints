//! A song, or why it is refused, in lines for a terminal.

use std::fmt::Write;

use crate::{RATE, Refusal, Song, level, plays_for, transitions};

/// What `name` holds, or why it will not play.
pub fn text(name: &str, opened: &Result<Song, Refusal>) -> String {
    match opened {
        Ok(song) => self::song(name, song),
        Err(refusal) => self::refusal(name, refusal),
    }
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
    let scene =
        |place: Option<usize>| place.map_or("silence", |place| song.scenes[place].name.as_str());
    let order: Vec<&str> = song.order.iter().map(|place| scene(Some(*place))).collect();
    let mut out = format!("{name}: a whole song\n\n");
    let _ = writeln!(out, "version   {}", song.format_version);
    let _ = writeln!(out, "id        {}", song.id);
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

    let wide = song.scenes.iter().map(|scene| scene.name.chars().count());
    let wide = wide.max().unwrap_or(0).max(5);
    let _ = writeln!(
        out,
        "\n{:wide$}  LENGTH   TEMPO      LOUDEST    AVERAGE",
        "SCENE"
    );
    for scene in &song.scenes {
        let level = level(scene.clip.samples());
        let bpm = scene.bpm.map_or("-".into(), |bpm| format!("{bpm} bpm"));
        let length = time(scene.clip.frames());
        let (peak, rms) = (decibels(level.peak), decibels(level.rms));
        let _ = writeln!(
            out,
            "{:wide$}  {length:<7}  {bpm:<9}  {peak:<9}  {rms}",
            scene.name
        );
    }

    let rows: Vec<[String; 4]> = transitions(song)
        .iter()
        .map(|transition| {
            let ends = format!("{} to {}", scene(transition.from), scene(transition.to));
            let length = short(transition.join.clip.frames());
            let peak = decibels(level(transition.join.clip.samples()).peak);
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
    let _ = writeln!(
        out,
        "\nheard: when the song plays by itself. The others are for a listener who chooses."
    );
    out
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
