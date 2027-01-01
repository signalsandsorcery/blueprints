//! The styles: a beat, its tempo and swing, and the kit that suits it.

use crate::kit::{PAD_INFO, PADS, Sounds, kit_named};
use crate::pattern::{Meter, Pattern};

/// A style by name. The web page has the same ones, and a test compares them.
#[derive(Clone, Copy, Debug)]
pub struct Style {
    /// Its name, as it is typed.
    pub name: &'static str,
    /// The name of its kit.
    pub kit: &'static str,
    meter: Meter,
    bpm: u32,
    swing: u8,
    /// A row for each pad: `X` an accent, `x` a hit, `.` off.
    rows: [&'static str; PADS],
}

/// Every style. They differ in where the kick and the hats fall, in tempo and in swing. The last two are in the other meters:
/// the waltz has its weight on the first of three beats, the ballad on both of two.
pub const STYLES: [Style; 6] = [
    Style {
        name: "rock",
        kit: "acoustic",
        meter: Meter::FourFour,
        bpm: 112,
        swing: 50,
        rows: [
            "X...x..x..x.x...",
            "....X.......X..x",
            "x.x.x.x.x.x.x...",
            "..............x.",
            "",
            "",
            "",
            "",
        ],
    },
    Style {
        name: "house",
        kit: "electronic",
        meter: Meter::FourFour,
        bpm: 124,
        swing: 54,
        rows: [
            "X...X...X...X...",
            "",
            "x..xx..xx..xx..x",
            "..X...X...X...X.",
            "....X.......X...",
            "",
            "",
            ".......x..x.....",
        ],
    },
    Style {
        name: "hiphop",
        kit: "trap",
        meter: Meter::FourFour,
        bpm: 82,
        swing: 62,
        rows: [
            "X.x....x..X..x..",
            "....X....x..X...",
            "xxx.x.x.xxx.x.x.",
            ".......x........",
            "....x.......x...",
            "",
            "",
            ".....x........x.",
        ],
    },
    Style {
        name: "swing",
        kit: "acoustic",
        meter: Meter::FourFour,
        bpm: 90,
        swing: 64,
        rows: [
            "X..x...x..X.....",
            "....X..x.x..X...",
            "x.xxx.x.x.xxx.x.",
            "......x.........",
            "",
            "",
            "",
            "...........x...x",
        ],
    },
    Style {
        name: "waltz",
        kit: "acoustic",
        meter: Meter::ThreeFour,
        bpm: 132,
        swing: 50,
        rows: [
            "X.........x.",
            "....x...x..x",
            "x...X.x.X.x.",
            "",
            "",
            "",
            "",
            "......x.....",
        ],
    },
    Style {
        name: "ballad",
        kit: "synth",
        meter: Meter::SixEight,
        bpm: 87,
        swing: 50,
        rows: [
            "X...x.....x.",
            "......X....x",
            "X.x.x.X.x.x.",
            "",
            "......x.....",
            "",
            "",
            "",
        ],
    },
];

impl Style {
    /// The beat, with its meter, tempo and swing.
    pub fn pattern(&self) -> Pattern {
        let empty = Pattern::empty()
            .with_meter(self.meter)
            .with_tempo(self.bpm * 1000)
            .with_swing(self.swing);
        let rows = PAD_INFO.iter().zip(self.rows);
        rows.fold(empty, |beat, (pad, row)| beat.with_row(pad.name, row))
    }

    /// The sounds of its kit.
    pub fn sounds(&self) -> Sounds {
        kit_named(self.kit).unwrap_or([1; PADS])
    }
}

/// The style with this name.
pub fn style_named(name: &str) -> Option<&'static Style> {
    STYLES.iter().find(|style| style.name == name)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::pattern::Step;

    #[test]
    fn no_two_styles_have_the_same_beat_and_each_has_a_kit() {
        for (n, style) in STYLES.iter().enumerate() {
            assert!(kit_named(style.kit).is_some(), "{}", style.name);
            let hits = style.pattern().steps.as_flattened().to_vec();
            assert!(hits.iter().filter(|s| **s != Step::Off).count() > 10);
            // A step behind the end of the bar would never be heard.
            assert!(
                style
                    .rows
                    .iter()
                    .all(|row| row.len() <= style.meter.steps())
            );
            for other in &STYLES[..n] {
                assert_ne!(style.pattern().steps, other.pattern().steps);
            }
        }
        assert!(style_named("polka").is_none());
        for meter in Meter::ALL {
            assert!(STYLES.iter().any(|style| style.meter == meter), "{meter}");
        }
    }

    /// 3/4 and 6/8 are equally long. What tells them apart by ear is where the accents are.
    #[test]
    fn the_accents_are_on_the_beats_of_the_meter() {
        for (name, wanted) in [("waltz", vec![0, 4, 8]), ("ballad", vec![0, 6])] {
            let style = style_named(name).unwrap();
            let steps = style.pattern().steps;
            let accent = |step: &usize| steps.iter().any(|row| row[*step] == Step::Accent);
            let accents: Vec<usize> = (0..12).filter(accent).collect();
            assert_eq!(accents, wanted, "{name}");
            assert_eq!(accents, style.meter.beats(), "{name}");
        }
    }

    #[test]
    fn the_web_page_has_the_same_styles() {
        let page = include_str!("../web/page/app.js").replace("\r\n", "\n");
        let from = page.find("const STYLES = {").unwrap();
        let mut text = &page[from..];
        for style in &STYLES {
            let start = text.find("{ kit: '").unwrap();
            let end = start + text[start..].find("]) },").unwrap();
            let name = text[..start].lines().last().unwrap();
            let name = name.trim_matches([' ', ':', '\'']);
            assert_eq!(name.to_lowercase().replace(' ', ""), style.name);
            let quoted: Vec<&str> = text[start..end].split('\'').skip(1).step_by(2).collect();
            assert_eq!(quoted[0].to_lowercase(), style.kit);
            assert_eq!(quoted[1], style.meter.to_string());
            let numbers = format!("'{}', {}, {}, [", quoted[1], style.bpm, style.swing);
            assert!(
                text[start..end].contains(&numbers),
                "{}: {numbers}",
                style.name
            );
            let rows = quoted[2..].iter().copied().chain(std::iter::repeat(""));
            assert!(rows.take(PADS).eq(style.rows), "{}", style.name);
            text = &text[end..];
        }
        assert!(!text[5..].trim_start().starts_with(|c: char| c != '}'));
    }
}
