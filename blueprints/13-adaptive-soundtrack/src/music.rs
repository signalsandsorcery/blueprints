//! The music: four places of eight bars with four layers each, and four bridges of one bar.
//!
//! The four are meant to be told apart with closed eyes, so they share nothing: not the tempo, the meter, the scale or the
//! instruments.
//!
//! | Place | Tempo | Meter | Scale | Played by |
//! | --- | --- | --- | --- | --- |
//! | Camp | 84 | 4/4 | D major | plucked strings, a low flute, a fire |
//! | Forest | 108 | 3/4 | E dorian | marimba, flute, birds |
//! | Ravine | 150 | 4/4 | D minor | drums, driving bass, short strings, brass |
//! | Keep | 120 | 7/8 | C phrygian | voices, big drums, iron, low brass |
//!
//! The layers are `bed`, `tune`, `pulse` and `danger`. The last one is silent until the wolf comes near.

use crate::sound::{
    RATE, Tape, air, anvil, bell, bird, bow, brass, choir, drum, fire, flute, frames, hiss, mallet,
    riser, snare, string,
};

/// The song's manifest. It names every file that [`part`] can make.
pub const MANIFEST: &str = include_str!("../soundtrack.json");

/// Bars in each place.
const BARS: usize = 8;

/// What rings on after the last bar, in seconds: as long as `postExitTailFrames` in the manifest.
fn tail(place: &str) -> usize {
    frames(match place {
        "camp" | "forest" => 1.5,
        "ravine" => 1.0,
        _ => 1.75,
    })
}

/// The samples of one of the manifest's files, by its name without `.wav`: one channel or two.
pub fn part(name: &str) -> Option<Vec<Vec<f32>>> {
    let (place, layer) = name.split_once('-')?;
    let tape = match (place, layer) {
        ("camp", _) => camp(layer)?,
        ("forest", _) => forest(layer)?,
        ("ravine", _) => ravine(layer)?,
        // Its voices, brass and drums would leave no room for its danger.
        ("keep", "danger") => keep(layer)?.louder(1.4),
        ("keep", _) => keep(layer)?.louder(0.6),
        ("to", _) => bridge(layer)?,
        _ => return None,
    };
    Some(tape.finish())
}

/// One of the files, as its bytes.
pub fn file(name: &str) -> Option<Vec<u8>> {
    let channels = part(name)?;
    // It fails only on a wrong number of channels or an impossible rate.
    scriptorium_codec::encode_wav(&channels, RATE, scriptorium_codec::SampleFormat::I24).ok()
}

/// A tape for all bars of a place. Wide sounds need two channels, and only the beds have them.
fn tape(place: &str, layer: &str, bpm: f64, bar: f64) -> Tape {
    let channels = if layer == "bed" { 2 } else { 1 };
    Tape::new(channels, bpm, BARS as f64 * bar, tail(place))
}

/// By a fire at night: slow broken chords.
fn camp(layer: &str) -> Option<Tape> {
    // D, G, D over F♯, A, B minor, G, E minor, A: the lowest string and four more.
    const CHORDS: [[i32; 5]; BARS] = [
        [38, 57, 62, 66, 69],
        [43, 55, 62, 67, 71],
        [42, 57, 62, 66, 69],
        [45, 57, 61, 64, 69],
        [47, 59, 62, 66, 71],
        [43, 55, 62, 67, 71],
        [40, 55, 59, 64, 67],
        [45, 55, 61, 64, 67],
    ];
    // When (in quarters), which key, how long.
    const TUNE: [(f64, i32, f64); 15] = [
        (1.0, 66, 0.9),
        (2.0, 69, 1.8),
        (4.5, 71, 0.5),
        (5.0, 69, 0.9),
        (6.0, 67, 1.7),
        (9.0, 66, 0.9),
        (10.0, 62, 1.7),
        (12.5, 64, 2.6),
        (17.0, 66, 0.9),
        (18.0, 71, 1.8),
        (20.5, 74, 0.5),
        (21.0, 71, 0.9),
        (22.0, 69, 1.7),
        (25.0, 67, 1.0),
        (26.0, 64, 2.4),
    ];
    let mut tape = tape("camp", layer, 84.0, 4.0);
    match layer {
        "bed" => {
            for (bar, chord) in CHORDS.iter().enumerate() {
                tape.add_wide(&air(&chord[1..], 3.6), bar as f64 * 4.0, 0.16);
            }
            for side in 0..2 {
                // The same fire on both sides, begun in another place.
                let burning = fire(24.0);
                tape.add_side(side, &burning[side * 30_000..], 0.0, 0.3);
            }
        }
        "tune" => {
            for (at, key, long) in TUNE {
                tape.add(&flute(key, long * 60.0 / 84.0), at, 0.26);
            }
        }
        "pulse" => {
            for (bar, chord) in CHORDS.iter().enumerate() {
                let at = bar as f64 * 4.0;
                tape.add(&string(chord[0], 2.8, 0.25), at, 0.5);
                for (eighth, one) in [1, 2, 3, 4, 3, 2, 3].into_iter().enumerate() {
                    // The hand is a little early here and late there, always the same.
                    let sway = [0.0, 0.02, -0.01, 0.015][eighth % 4];
                    let loud = [0.26, 0.2, 0.24, 0.3][eighth % 4];
                    let plucked = string(chord[one], 2.2, 0.45);
                    tape.add(&plucked, at + 0.5 + 0.5 * eighth as f64 + sway, loud);
                }
            }
        }
        "danger" => {
            // Something breathes in the dark, and a heart beats.
            for bar in 0..BARS {
                let at = bar as f64 * 4.0;
                tape.add(&bow(26, 2.7), at, 0.22);
                tape.add(&bow([38, 39, 38, 37][bar % 4], 2.7), at, 0.12);
                for beat in 0..4 {
                    let at = at + f64::from(beat);
                    tape.add(&drum(90.0, 44.0, 0.3), at, 0.55);
                    tape.add(&drum(90.0, 44.0, 0.26), at + 0.3, 0.4);
                }
            }
        }
        _ => return None,
    }
    Some(tape)
}

/// Between tall trees by day: a round dance on wood.
fn forest(layer: &str) -> Option<Tape> {
    // E minor, A, E minor, D, G, A, B minor, A: E dorian has a C♯, which makes its fourth chord bright.
    const CHORDS: [[i32; 4]; BARS] = [
        [52, 64, 67, 71],
        [57, 64, 69, 73],
        [52, 64, 67, 71],
        [50, 62, 66, 69],
        [55, 62, 67, 71],
        [57, 64, 69, 73],
        [59, 62, 66, 71],
        [57, 64, 69, 73],
    ];
    const TUNE: [(f64, i32, f64); 19] = [
        (0.0, 76, 1.4),
        (1.5, 78, 0.4),
        (2.0, 79, 0.9),
        (3.0, 81, 1.4),
        (4.5, 79, 0.4),
        (5.0, 78, 0.9),
        (6.0, 76, 0.9),
        (7.0, 71, 1.8),
        (9.5, 74, 0.4),
        (10.0, 78, 0.9),
        (11.0, 76, 0.9),
        (12.0, 79, 1.4),
        (13.5, 81, 0.4),
        (14.0, 83, 0.9),
        (15.0, 85, 1.8),
        (17.0, 81, 0.9),
        (18.0, 78, 1.4),
        (19.5, 76, 0.4),
        (20.0, 74, 0.9),
    ];
    let mut tape = tape("forest", layer, 108.0, 3.0);
    match layer {
        "bed" => {
            for (bar, chord) in CHORDS.iter().enumerate() {
                let high = chord.map(|key| key + 12);
                tape.add_wide(&air(&high[1..], 2.6), bar as f64 * 3.0, 0.1);
            }
            for (side, at, from, to, calls) in [
                (0, 1.2, 3_100.0, 4_000.0, 3),
                (1, 4.6, 4_300.0, 3_500.0, 2),
                (0, 10.3, 2_700.0, 3_300.0, 4),
                (1, 13.7, 3_900.0, 4_600.0, 3),
                (1, 16.4, 4_300.0, 3_500.0, 2),
                (0, 21.1, 3_100.0, 4_000.0, 3),
            ] {
                tape.add_side(side, &bird(from, to, calls), at, 0.09);
                tape.add_side(1 - side, &bird(from, to, calls), at + 0.1, 0.02);
            }
        }
        "tune" => {
            for (at, key, long) in TUNE {
                tape.add(&flute(key, long * 60.0 / 108.0), at, 0.24);
            }
        }
        "pulse" => {
            for (bar, chord) in CHORDS.iter().enumerate() {
                let at = bar as f64 * 3.0;
                tape.add(&mallet(chord[0]), at, 0.5);
                for (eighth, one) in [1, 2, 3, 2, 3, 1].into_iter().enumerate() {
                    let loud = [0.34, 0.2, 0.26, 0.2, 0.26, 0.2][eighth];
                    tape.add(&mallet(chord[one]), at + 0.5 * eighth as f64, loud);
                }
                for beat in 0..3 {
                    let shaken = hiss(0.06, true, 21);
                    tape.add(&shaken, at + 0.5 + f64::from(beat), 0.16);
                }
            }
        }
        "danger" => {
            // Twigs crack and low strings do not find their note.
            for bar in 0..BARS {
                let at = bar as f64 * 3.0;
                for eighth in 0..6 {
                    let key = [40, 41, 40, 43, 41, 40][eighth];
                    let when = at + 0.5 * eighth as f64;
                    tape.add(&bow(key, 0.2), when, 0.3);
                    if [0, 3, 4].contains(&eighth) {
                        tape.add(&drum(900.0, 600.0, 0.05), when, 0.35);
                    }
                }
                tape.add(&drum(110.0, 50.0, 0.4), at, 0.6);
            }
        }
        _ => return None,
    }
    Some(tape)
}

/// Rocks fall behind you: run.
fn ravine(layer: &str) -> Option<Tape> {
    // D minor, D minor, B♭, C, D minor, D minor, G minor, A.
    const CHORDS: [[i32; 4]; BARS] = [
        [38, 62, 65, 69],
        [38, 62, 65, 69],
        [34, 62, 65, 70],
        [36, 60, 64, 67],
        [38, 62, 65, 69],
        [38, 65, 69, 74],
        [31, 62, 67, 70],
        [33, 61, 64, 69],
    ];
    const TUNE: [(f64, i32, f64); 15] = [
        (0.0, 69, 0.4),
        (0.5, 69, 0.4),
        (1.5, 72, 0.9),
        (3.0, 69, 0.9),
        (5.5, 67, 0.4),
        (6.0, 69, 1.8),
        (8.0, 74, 1.4),
        (10.0, 72, 0.9),
        (12.0, 70, 0.9),
        (13.5, 72, 2.2),
        (16.0, 74, 0.4),
        (16.5, 74, 0.4),
        (17.5, 77, 2.2),
        (24.0, 74, 1.9),
        (28.0, 73, 3.4),
    ];
    let mut tape = tape("ravine", layer, 150.0, 4.0);
    match layer {
        "bed" => {
            // Short strings, thrown from one side to the other.
            for (bar, chord) in CHORDS.iter().enumerate() {
                for (n, eighth) in [1, 3, 4, 6, 7].into_iter().enumerate() {
                    let at = bar as f64 * 4.0 + 0.5 * f64::from(eighth);
                    for key in &chord[1..] {
                        let short = bow(*key, 0.13);
                        tape.add_side(n % 2, &short, at, 0.16);
                        tape.add_side(1 - n % 2, &short, at, 0.06);
                    }
                }
            }
        }
        "tune" => {
            for (at, key, long) in TUNE {
                tape.add(&brass(key, long * 0.4), at, 0.22);
                tape.add(&brass(key - 12, long * 0.4), at, 0.14);
            }
        }
        "pulse" => {
            let (kick, snare) = (drum(190.0, 48.0, 0.24), snare());
            for (bar, chord) in CHORDS.iter().enumerate() {
                for eighth in 0..8 {
                    let at = bar as f64 * 4.0 + 0.5 * f64::from(eighth);
                    let up = if eighth % 4 == 3 { 12 } else { 0 };
                    tape.add(&bow(chord[0] + up, 0.17), at, 0.42);
                    let loud = if eighth % 2 == 0 { 0.12 } else { 0.22 };
                    tape.add(&hiss(0.05, true, 5), at, loud);
                    if [0, 3, 4].contains(&eighth) {
                        tape.add(&kick, at, 0.6);
                    }
                    if [2, 6].contains(&eighth) {
                        tape.add(&snare, at, 0.42);
                    }
                }
            }
        }
        "danger" => {
            // Toms that never rest, and an alarm above them.
            for sixteenth in 0..BARS * 16 {
                let at = 0.25 * sixteenth as f64;
                let place = sixteenth % 16;
                let low = [150.0, 120.0, 95.0][(place / 3) % 3];
                let loud = if place % 3 == 0 { 0.5 } else { 0.22 };
                tape.add(&drum(low * 1.6, low, 0.16), at, loud);
                if place % 2 == 0 {
                    let key = if place % 4 == 0 { 86 } else { 87 };
                    tape.add(&bow(key, 0.09), at, 0.14);
                }
            }
        }
        _ => return None,
    }
    Some(tape)
}

/// The gate of the keep, and what is behind it. Seven eighths to the bar, counted 2 + 2 + 3.
fn keep(layer: &str) -> Option<Tape> {
    // C minor, D♭, C minor, B♭ minor, C minor, D♭, A♭, G.
    const CHORDS: [[i32; 4]; BARS] = [
        [36, 60, 63, 67],
        [37, 61, 65, 68],
        [36, 60, 63, 67],
        [34, 58, 61, 65],
        [36, 60, 67, 72],
        [37, 61, 68, 73],
        [32, 60, 63, 68],
        [31, 59, 62, 67],
    ];
    const BAR: f64 = 3.5;
    // By eighths: when, which key, how many eighths long.
    const TUNE: [(f64, i32, f64); 14] = [
        (0.0, 48, 3.8),
        (4.0, 51, 2.8),
        (7.0, 49, 6.6),
        (14.0, 48, 3.8),
        (18.0, 55, 2.8),
        (21.0, 53, 6.6),
        (28.0, 60, 3.8),
        (32.0, 58, 1.8),
        (34.0, 56, 0.9),
        (35.0, 55, 3.8),
        (39.0, 53, 2.8),
        (42.0, 51, 6.6),
        (49.0, 50, 3.8),
        (53.0, 47, 2.6),
    ];
    let mut tape = tape("keep", layer, 120.0, BAR);
    match layer {
        "bed" => {
            for (bar, chord) in CHORDS.iter().enumerate() {
                tape.add_wide(&choir(&chord[1..], 2.1), bar as f64 * BAR, 0.42);
            }
        }
        "tune" => {
            for (at, key, eighths) in TUNE {
                tape.add(&brass(key, eighths * 0.25), 0.5 * at, 0.34);
                tape.add(&brass(key - 12, eighths * 0.25), 0.5 * at, 0.26);
            }
        }
        "pulse" => {
            let (big, middle) = (drum(120.0, 38.0, 0.9), drum(170.0, 75.0, 0.4));
            for (bar, chord) in CHORDS.iter().enumerate() {
                let at = bar as f64 * BAR;
                tape.add(&big, at, 0.75);
                tape.add(&middle, at + 1.0, 0.5);
                tape.add(&big, at + 2.0, 0.55);
                tape.add(&middle, at + 3.0, 0.4);
                tape.add(&bow(chord[0], 1.6), at, 0.26);
                tape.add(&anvil(), at + 1.0, 0.14);
                if bar % 2 == 1 {
                    tape.add(&anvil(), at + 2.5, 0.1);
                    tape.add(&middle, at + 2.5, 0.34);
                }
            }
        }
        "danger" => {
            // Strings that climb three steps and fall back, and a roar in every second bar.
            for eighth in 0..BARS * 7 {
                let at = 0.5 * eighth as f64;
                let key = [72, 73, 72, 73, 78, 73, 72][eighth % 7];
                tape.add(&bow(key, 0.1), at, 0.26);
                tape.add(&bow(key - 12, 0.1), at + 0.25, 0.2);
                if eighth % 14 == 7 {
                    tape.add(&riser(1.7), at, 0.6);
                }
            }
        }
        _ => return None,
    }
    Some(tape)
}

/// One bar that leads into a place, in that place's tempo and scale. Its last beat leans on the first one that follows.
fn bridge(place: &str) -> Option<Tape> {
    let mut tape;
    match place {
        "camp" => {
            tape = Tape::new(2, 84.0, 4.0, frames(1.0));
            tape.add_wide(&air(&[57, 61, 64, 67], 2.9), 0.0, 0.2);
            for (n, key) in [81, 79, 76, 73, 69, 67, 64, 61].into_iter().enumerate() {
                let sound = string(key, 1.8, 0.4);
                let at = 0.5 * n as f64;
                tape.add_side(n % 2, &sound, at, 0.3);
                tape.add_side(1 - n % 2, &sound, at, 0.12);
            }
            tape.add(&string(45, 2.6, 0.3), 0.0, 0.5);
        }
        "forest" => {
            tape = Tape::new(2, 108.0, 3.0, frames(1.0));
            let run = [59, 62, 64, 66, 69, 71, 74, 76, 78, 81, 83, 86];
            for (n, key) in run.into_iter().enumerate() {
                let at = 0.25 * n as f64;
                let loud = 0.16 + 0.018 * n as f64;
                tape.add_side(0, &mallet(key), at, loud * (1.0 - n as f64 / 14.0));
                tape.add_side(1, &mallet(key), at, loud * (0.2 + n as f64 / 14.0));
            }
            tape.add_side(1, &bird(3_000.0, 4_400.0, 3), 1.4, 0.12);
            tape.add(&bell(83), 0.0, 0.16);
        }
        "ravine" => {
            tape = Tape::new(2, 150.0, 4.0, frames(1.0));
            for n in 0..16 {
                let loud = 0.1 + 0.03 * f64::from(n);
                tape.add_side(n as usize % 2, &snare(), 0.25 * f64::from(n), loud);
            }
            tape.add(&riser(1.6), 0.0, 0.5);
            tape.add(&bow(33, 1.5), 0.0, 0.4);
            for (at, key) in [(2.0, 61), (3.0, 64), (3.5, 67)] {
                tape.add(&brass(key, 0.35), at, 0.3);
            }
        }
        "keep" => {
            tape = Tape::new(2, 120.0, 3.5, frames(1.2));
            tape.add_wide(&choir(&[55, 59, 62, 65], 1.8), 0.0, 0.5);
            tape.add(&riser(1.75), 0.0, 0.4);
            for (at, loud) in [(0.0, 0.8), (1.0, 0.5), (2.0, 0.65), (3.0, 0.8)] {
                tape.add(&drum(130.0, 40.0, 0.7), at, loud);
            }
            tape.add(&anvil(), 0.0, 0.2);
        }
        _ => return None,
    }
    Some(tape)
}
