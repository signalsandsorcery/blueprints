//! Before and after: a table for the terminal, and a web page in which each song can be seen and heard.

use std::fmt::Write;

use crate::master::{Held, Mastered, Measure};
use crate::target::Target;

/// Points across the picture of a song.
const POINTS: usize = 600;

/// The lowest and the highest sample of each stretch of a song, for drawing it.
#[derive(Clone, Debug)]
pub struct Outline {
    points: Vec<[f32; 2]>,
    frames: usize,
    seen: usize,
}

impl Outline {
    /// The outline of a song of this length.
    pub fn new(frames: usize) -> Outline {
        Outline {
            points: vec![[0.0; 2]; POINTS],
            frames: frames.max(1),
            seen: 0,
        }
    }

    /// Add a block of the song, of all channels together.
    pub fn add(&mut self, block: &[&[f32]]) {
        for channel in block {
            for (n, x) in channel.iter().enumerate() {
                let at = (self.seen + n) as u64 * POINTS as u64 / self.frames as u64;
                if let Some([low, high]) = self.points.get_mut(at as usize) {
                    (*low, *high) = (low.min(*x), high.max(*x));
                }
            }
        }
        self.seen += block.first().map_or(0, |c| c.len());
    }

    /// The outline as the path of an SVG picture that is [`POINTS`] wide and 200 high.
    fn path(&self) -> String {
        let y = |x: f32| 100.0 - 100.0 * x.clamp(-1.0, 1.0);
        let mut path = String::new();
        for (n, [low, high]) in self.points.iter().enumerate() {
            // A line of no length is not drawn, and silence is to be seen as well.
            let _ = write!(path, "M{n}.5 {:.1}V{:.1}", y(*high) - 0.3, y(*low) + 0.3);
        }
        path
    }
}

/// One song in the report.
#[derive(Clone, Debug)]
pub struct Song {
    /// The file's name.
    pub name: String,
    /// Where the page finds the song as it came, relative to the page.
    pub from: String,
    /// Where it finds the mastered song.
    pub to: String,
    /// The length in seconds.
    pub seconds: f64,
    /// What was asked for.
    pub target: Target,
    /// What was done.
    pub done: Mastered,
    /// The song before and after, for the eye.
    pub outlines: [Outline; 2],
}

/// What is said about a song, if anything.
fn remark(song: &Song) -> &'static str {
    match song.done.held {
        Held::No => "",
        Held::ByLimiter => "held back by the limiter",
        Held::TooShortOrQuiet => "too short or too quiet to measure, left as it is",
    }
}

fn number(x: f32) -> String {
    match x.is_finite() {
        // No "-0.0".
        true => format!("{:.1}", (x * 10.0).round() / 10.0 + 0.0),
        false => "none".into(),
    }
}

/// The table for the terminal.
pub fn table(songs: &[Song]) -> String {
    let width = songs.iter().map(|s| s.name.chars().count()).max();
    let width = width.unwrap_or(0).max(4);
    let mut out = format!(
        "{:width$}   loudness (LUFS)     range (LU)      true peak (dBTP)    gain   limited\n",
        "song"
    );
    let pair = |[before, after]: [f32; 2]| format!("{:>5} -> {:<5}", number(before), number(after));
    for song in songs {
        let Mastered { before, after, .. } = song.done;
        let both = |of: fn(&Measure) -> f32| pair([of(&before), of(&after)]);
        let line = format!(
            "{:width$}   {}      {}  {}       {:>5}   {:>5}   {}",
            song.name,
            both(|m| m.loudness),
            both(|m| m.range),
            both(|m| m.peak),
            number(song.done.chain.gain),
            number(after.limited),
            remark(song)
        );
        out += line.trim_end();
        out.push('\n');
    }
    out
}

/// Text as it is written in HTML.
fn escaped(text: &str) -> String {
    text.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('"', "&quot;")
}

/// A path as an address: every byte that could mean something else in one is written as a number.
pub fn address(path: &str) -> String {
    let mut out = String::new();
    for byte in path.bytes() {
        match byte {
            b'a'..=b'z' | b'A'..=b'Z' | b'0'..=b'9' | b'/' | b'.' | b'-' | b'_' => {
                out.push(char::from(byte));
            }
            _ => {
                let _ = write!(out, "%{byte:02X}");
            }
        }
    }
    out
}

/// The web page, complete in itself but for the songs.
pub fn page(songs: &[Song]) -> String {
    let mut list = String::new();
    for song in songs {
        let Mastered { before, after, .. } = song.done;
        let row = |name: &str, unit: &str, of: fn(&Measure) -> f32| {
            let [was, is] = [of(&before), of(&after)].map(number);
            format!("<tr><th>{name}<td>{was}<td>{is}<td>{unit}</tr>")
        };
        // Both are heard at the loudness of the softer one, or the louder one always seems the better one.
        let louder = match (after.loudness - before.loudness).is_finite() {
            true => after.loudness - before.loudness,
            false => 0.0,
        };
        let line = |dbtp: f32| {
            let level = 100.0 * cantrips::gain::db_to_gain(dbtp);
            format!(
                "M0 {:.1}H{POINTS}M0 {:.1}H{POINTS}",
                100.0 - level,
                100.0 + level
            )
        };
        let _ = writeln!(
            list,
            r#"<article data-louder="{louder:.2}">
<h2>{name}</h2><p>{length} {remark}</p>
<div class="wave"><svg viewBox="0 0 {POINTS} 200" preserveAspectRatio="none" aria-hidden="true"><path class="peak" d="{line}"/><path class="before" d="{was}"/><path class="after" d="{is}"/></svg><i></i></div>
<div class="row"><button data-play="before">Before</button><button data-play="after">After</button>
<table><tr><td><th>before<th>after<td></tr>{loudness}{range}{peak}</table>
<p>gain {gain} dB<br>limiter at most {limited} dB</p></div>
<audio preload="none" src="{from}"></audio><audio preload="none" src="{to}"></audio>
</article>"#,
            name = escaped(&song.name),
            length = format_args!(
                "{}:{:02}",
                song.seconds as u64 / 60,
                song.seconds as u64 % 60
            ),
            remark = remark(song),
            line = line(song.target.peak),
            was = song.outlines[0].path(),
            is = song.outlines[1].path(),
            loudness = row("loudness", "LUFS", |m| m.loudness),
            range = row("range", "LU", |m| m.range),
            peak = row("true peak", "dBTP", |m| m.peak),
            gain = number(song.done.chain.gain),
            limited = number(after.limited),
            from = address(&song.from),
            to = address(&song.to),
        );
    }
    include_str!("report.html").replace("<!-- songs -->", &list)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_outline_has_every_sample_in_its_place() {
        let mut outline = Outline::new(1_200);
        outline.add(&[&[0.5; 600], &[-0.25; 600]]);
        outline.add(&[&[0.0; 600], &[1.0; 600]]);
        assert_eq!(outline.points[299], [-0.25, 0.5]);
        assert_eq!(outline.points[300], [0.0, 1.0]);
        assert_eq!(outline.points[599], [0.0, 1.0]);
    }

    #[test]
    fn a_name_cannot_break_the_page() {
        assert_eq!(escaped("a<b> & \"c\""), "a&lt;b> &amp; &quot;c&quot;");
        assert_eq!(address("../in/a b#1.wav"), "../in/a%20b%231.wav");
        assert_eq!(number(-0.04), "0.0");
    }
}
