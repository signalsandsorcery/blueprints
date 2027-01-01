//! A tune, or what is wrong with it, as one JSON text for a page. Written by hand, so that the app needs no other crate.
//!
//! A tune:
//!
//! ```text
//! {"song":true, "tempo":104, "barFrames":110769.23, "frames":2014760,
//!  "tracks":[{"name":"bass","sound":"saw"}],
//!  "scenes":[{"name":"Verse","line":9,"bars":4,"frames":443077,
//!             "parts":[{"track":0,"line":10,"bars":2,"steps":[[0,8,2],[0.125,11,1]]}]}],
//!  "order":[0,1,0]}
//! ```
//!
//! A step is where it starts, in bars from the start of its line's sound, then its column in the text and how many letters it
//! has. Lines and columns count from 1. `frames` on the outside is the length of the whole song, once it is made.
//!
//! What is wrong, with its place if it is about a place in the text:
//!
//! ```text
//! {"song":false, "line":5, "column":9, "letters":2, "what":"expected a note such as c2, …"}
//! {"song":false, "what":"the song is too loud by 2.3 dB, …"}
//! ```

use crate::band::{Band, RATE};
use crate::song::Problem;
use crate::text::{BAR, Part, SOUNDS, Scene, Tune};

/// The tune, and how many frames its song has if it is made.
pub fn tune(tune: &Tune, frames: Option<u64>) -> Result<String, Problem> {
    let band = Band::new(tune)?;
    let bar = 240.0 * f64::from(RATE) / f64::from(tune.tempo);
    let frames = frames.map_or(String::new(), |frames| format!("\"frames\":{frames},"));
    let tracks = list(&tune.tracks, |track| {
        let sound = SOUNDS.iter().find(|(_, sound)| *sound == track.sound);
        let sound = sound.map_or("", |(name, _)| name);
        format!(
            "{{\"name\":{},\"sound\":{}}}",
            quoted(&track.name),
            quoted(sound)
        )
    });
    let scene = |scene: &Scene| {
        format!(
            "{{\"name\":{},\"line\":{},\"bars\":{},\"frames\":{},\"parts\":{}}}",
            quoted(&scene.name),
            scene.line,
            scene.bars,
            band.frame(scene.bars * BAR),
            list(&scene.parts, part)
        )
    };
    Ok(format!(
        "{{\"song\":true,\"tempo\":{},\"barFrames\":{bar},{frames}\"tracks\":{tracks},\"scenes\":{},\"order\":{}}}",
        tune.tempo,
        list(&tune.scenes, scene),
        list(&tune.order, usize::to_string)
    ))
}

fn part(part: &Part) -> String {
    let bars = |ticks: i64| ticks as f64 / BAR as f64;
    let steps = list(&part.steps, |step| {
        format!("[{},{},{}]", bars(step.start), step.column, step.letters)
    });
    format!(
        "{{\"track\":{},\"line\":{},\"bars\":{},\"steps\":{steps}}}",
        part.track,
        part.line,
        part.length / BAR
    )
}

/// Why there is no song.
pub fn problem(problem: &Problem) -> String {
    match problem {
        Problem::Text(mistake) => format!(
            "{{\"song\":false,\"line\":{},\"column\":{},\"letters\":{},\"what\":{}}}",
            mistake.line,
            mistake.column,
            mistake.letters,
            quoted(&mistake.what)
        ),
        Problem::Song(what) => format!("{{\"song\":false,\"what\":{}}}", quoted(what)),
    }
}

fn list<T>(items: &[T], one: impl Fn(&T) -> String) -> String {
    let items: Vec<String> = items.iter().map(one).collect();
    format!("[{}]", items.join(","))
}

fn quoted(text: &str) -> String {
    let mut out = String::from("\"");
    for letter in text.chars() {
        match letter {
            '"' | '\\' => out.extend(['\\', letter]),
            '\0'..='\x1f' => out += &format!("\\u{:04x}", letter as u32),
            _ => out.push(letter),
        }
    }
    out + "\""
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::text::read;

    #[test]
    fn a_tune_says_where_each_step_stands() {
        let words = "tempo 120\ntrack bäß saw\nscene Höhe 2 bars\nbäß c2+e2 . | -\norder Höhe";
        let words = words.replace("| -", "| f#3");
        let json = tune(&read(&words).unwrap(), Some(7)).unwrap();
        assert_eq!(
            json,
            "{\"song\":true,\"tempo\":120,\"barFrames\":96000,\"frames\":7,\
             \"tracks\":[{\"name\":\"bäß\",\"sound\":\"saw\"}],\
             \"scenes\":[{\"name\":\"Höhe\",\"line\":3,\"bars\":2,\"frames\":192000,\
             \"parts\":[{\"track\":0,\"line\":4,\"bars\":2,\"steps\":[[0,5,5],[0.5,11,1],[1,15,3]]}]}],\
             \"order\":[0]}"
        );
    }

    #[test]
    fn a_mistake_is_marked_where_it_is() {
        let said = |words: &str| problem(&read(words).unwrap_err().into());
        let head = "tempo 120\ntrack a saw\nscene A 1 bar\n";
        // Of a chord only the note that is wrong.
        let chord = said(&format!("{head}a c2+\\h+e2"));
        assert!(
            chord.starts_with("{\"song\":false,\"line\":4,\"column\":6,\"letters\":2,\"what\":\""),
            "{chord}"
        );
        assert!(chord.ends_with("not \\\"\\\\\\\\h\\\"\"}"), "{chord}");
        // Something is missing at the end of the line.
        let missing = said("tempo");
        assert!(
            missing.starts_with("{\"song\":false,\"line\":1,\"column\":6,\"letters\":0,"),
            "{missing}"
        );
        assert_eq!(
            problem(&Problem::Song("a \"b\"\n".into())),
            "{\"song\":false,\"what\":\"a \\\"b\\\"\\u000a\"}"
        );
    }
}
