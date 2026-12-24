//! Twenty loops from plain arithmetic, written down as text.
//!
//! Every loop is lines of sixteenths, sixteen of them to a bar:
//!
//! ```text
//!  x o     a drum, loud and soft
//!  0 to 9  a note: a step on a scale of five notes
//!  -       the note before goes on
//!  .       nothing
//! ```
//!
//! **All loops use the same five notes** (A C D E G). So every clip fits every other one, whichever you start, and
//! however many bars later. Change a line and run the app: it is how you make a set of your own.
//!
//! Only `+ − × ÷` and `floor` are used (no system `sin`), so the samples are meant to be the same numbers on every
//! platform.

use crate::set::{Clock, FADE_MS, Loop, SCENES, Set, TRACKS};

/// The sample rate that the demo is saved at.
pub const RATE: u32 = 48_000;
/// The tempo that the loops are written for. They can be made for any other.
pub const TEMPO: f64 = 112.0;
/// The names of the tracks.
pub const TRACK_NAMES: [&str; TRACKS] = ["Drums", "Bass", "Chords", "Melody", "Sparks"];
/// The names of the scenes.
pub const SCENE_NAMES: [&str; SCENES] = ["Dawn", "Walk", "Run", "Air", "Night"];
/// The largest sample of a clip on each track. One clip on every track stays below full level.
pub const PEAKS: [f64; TRACKS] = [0.36, 0.2, 0.15, 0.14, 0.1];

/// Half steps above the track's lowest note: A C D E G.
const SCALE: [u8; 5] = [0, 3, 5, 7, 10];

/// What plays a line.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Voice {
    Kick,
    Snare,
    Hat,
    Shaker,
    Bass,
    Keys,
    Pad,
    Lead,
    Bell,
}
use Voice::{Bass, Bell, Hat, Keys, Kick, Lead, Pad, Shaker, Snare};

/// A name, and lines that sound together.
type Pattern = (&'static str, &'static [(Voice, &'static str)]);

#[rustfmt::skip]
const PATTERNS: [[Option<Pattern>; SCENES]; TRACKS] = [
    [
        None,
        Some(("Heartbeat", &[
            (Kick,  "x...x...x...x..."),
            (Hat,   "..o...o...o...x."),
        ])),
        Some(("Full beat", &[
            (Kick,  "x..x..x...x.....  x..x..x...x..x.."),
            (Snare, "....x.......x...  ....x.......x..o"),
            (Hat,   "x.o.x.o.x.o.x.o.  x.o.x.o.x.o.x.oo"),
        ])),
        Some(("Hats", &[
            (Hat,   "x.oox.oox.oox.oo"),
        ])),
        Some(("Half time", &[
            (Kick,  "x.........x.....  x.....x...x....."),
            (Snare, "........x.......  ........x.....o."),
            (Hat,   "o...o...o...o...  o...o...o...o.o."),
        ])),
    ],
    [
        Some(("Deep", &[(Bass, "0---------------  0-----------2---")])),
        Some(("Steps", &[(Bass, "0-..0-..3-..2-..  0-..0-..4-..3-..")])),
        Some(("Runner", &[(Bass, "0.0.5.0.3.0.5.4.")])),
        None,
        Some(("Slow walk", &[(Bass, "0-------3-------  4-------2-------")])),
    ],
    [
        Some(("Open", &[
            (Pad,   "0---------------  0---------------  1---------------  0---------------"),
            (Pad,   "3---------------  2---------------  3---------------  2---------------"),
            (Pad,   "6---------------  5---------------  4---------------  5---------------"),
        ])),
        Some(("Offbeats", &[
            (Keys,  "..5-..5-..5-..5-  ..5-..5-..5-..4-"),
            (Keys,  "..6-..6-..7-..7-  ..6-..6-..7-..7-"),
        ])),
        Some(("Stabs", &[
            (Keys,  "5..5..5...5.5...  4..4..4...4.4..."),
            (Keys,  "6..6..6...6.6...  6..6..6...6.6..."),
            (Keys,  "8..8..8...8.8...  7..7..7...7.7..."),
        ])),
        Some(("Wide", &[
            (Pad,   "0-------1-------  2-------1-------"),
            (Pad,   "5-------5-------  4-------4-------"),
            (Pad,   "8-------7-------  7-------6-------"),
        ])),
        Some(("Warm", &[
            (Pad,   "0---------------  2---------------"),
            (Pad,   "3---------------  4---------------"),
            (Pad,   "5---------------  5---------------"),
        ])),
    ],
    [
        None,
        Some(("Question", &[(Lead, "5--.3-..2-..3---  5--.3-..6-..5---")])),
        Some(("Hook", &[(Lead, "5.5.6-5.3.5.2-..  5.5.6-8.7-6.5-..")])),
        Some(("Answer", &[
            (Lead,  "8-------7---6---  5-------........  6-------5---3---  5-------........"),
        ])),
        Some(("Lullaby", &[
            (Lead,  "5---3---2---0---  2-------........  3---2---0---2---  0-------........"),
        ])),
    ],
    [
        Some(("Drops", &[
            (Bell,  "5...........8...  ......7.........  6...........5...  ..........9....."),
        ])),
        None,
        Some(("Shaker", &[(Shaker, "xoxoxoxoxoxoxoxo")])),
        Some(("Chimes", &[(Bell, "5.7.8.7.5.7.9.7.  4.6.8.6.4.6.7.6.")])),
        None,
    ],
];

/// The set, made for a sample rate and a tempo.
pub fn set(rate: u32, tempo: f64) -> Result<Set, String> {
    let clock = Clock::new(rate, tempo)?;
    let mut cells = [const { [const { None }; SCENES] }; TRACKS];
    for (track, patterns) in PATTERNS.iter().enumerate() {
        for (scene, pattern) in patterns.iter().enumerate() {
            cells[track][scene] = pattern.map(|pattern| make(&clock, pattern, PEAKS[track]));
        }
    }
    Set::new(clock, cells)
}

fn make(clock: &Clock, (name, lines): Pattern, peak: f64) -> Loop {
    let steps = lines.iter().map(|(_, text)| symbols(text).count()).max();
    let bars = steps.unwrap_or(0).div_ceil(16) as u32;
    let frames = clock.bar(u64::from(bars)) as usize;
    let mut tape = Tape {
        clock,
        sides: [vec![0.0; frames], vec![0.0; frames]],
    };
    for (number, (voice, text)) in lines.iter().enumerate() {
        line(&mut tape, *voice, text, number);
    }
    Loop {
        name: name.into(),
        bars,
        sides: tape.finish(peak),
    }
}

fn symbols(text: &str) -> impl Iterator<Item = char> {
    text.chars().filter(|c| *c != ' ')
}

/// Play one line of text.
fn line(tape: &mut Tape, voice: Voice, text: &str, number: usize) {
    let steps: Vec<char> = symbols(text).collect();
    for (at, symbol) in steps.iter().enumerate() {
        let held = steps[at + 1..].iter().take_while(|c| **c == '-').count();
        let (level, step) = match symbol {
            'x' => (1.0, 0),
            'o' => (0.45, 0),
            _ => match symbol.to_digit(10) {
                Some(step) => (1.0, step as usize),
                None => continue,
            },
        };
        let note = Note {
            at: at as u64,
            steps: 1 + held as u64,
            level,
            step,
            number,
        };
        tape.play(voice, note);
    }
}

/// One note of a line.
struct Note {
    /// The sixteenth it begins on, and how many it lasts.
    at: u64,
    steps: u64,
    level: f64,
    /// The step on the scale.
    step: usize,
    /// The line it is on.
    number: usize,
}

/// A loop being made.
struct Tape<'a> {
    clock: &'a Clock,
    sides: [Vec<f64>; 2],
}

impl Tape<'_> {
    fn play(&mut self, voice: Voice, note: Note) {
        let from = self.clock.sixteenth(note.at) as usize;
        let to = self.clock.sixteenth(note.at + note.steps) as usize;
        let rate = f64::from(self.clock.rate());
        let long = (to - from) as f64 / rate;
        // Above this a tone would come back as a wrong one.
        let highest = 0.45 * rate;
        let key = |lowest: u8| hz(lowest + SCALE[note.step % 5] + 12 * (note.step / 5) as u8);
        let mut noise = Noise(7 + 13 * note.at as u32);
        let mut before = 0.0;
        // How long it is heard, where from left (0) to right (1), and what is heard.
        match voice {
            Kick => self.add(from, note.level, 0.3, 0.5, |t| {
                // The pitch falls from 190 to 48 hertz: this is how far it has turned.
                sine(48.0 * t + 142.0 / 38.0 * (1.0 - fall(38.0 * t))) * fall(9.0 * t)
            }),
            Snare => self.add(from, 0.7 * note.level, 0.2, 0.55, |t| {
                let drum = sine(188.0 * t + 2.0 * (1.0 - fall(60.0 * t))) * fall(26.0 * t);
                0.6 * drum + 0.55 * noise.next() * fall(21.0 * t)
            }),
            Hat | Shaker => {
                let (speed, place) = if voice == Hat {
                    (52.0, 0.65)
                } else {
                    (34.0, 0.3)
                };
                self.add(from, 0.3 * note.level, 0.09, place, |t| {
                    let x = noise.next();
                    let high = x - before;
                    before = x;
                    high * fall(speed * t)
                });
            }
            Bass => {
                let hz = key(33);
                self.add(from, 1.0, long, 0.5, |t| {
                    let bright = 0.25 + 0.75 * fall(7.0 * t);
                    let high = 0.5 * sine(2.0 * hz * t) + 0.28 * sine(3.0 * hz * t);
                    (sine(hz * t) + bright * high) * (0.35 + 0.65 * fall(2.0 * t))
                });
            }
            Keys => {
                let hz = key(45);
                self.add(
                    from,
                    1.0,
                    long + 0.15,
                    0.35 + 0.15 * note.number as f64,
                    |t| {
                        let ring = if 7.0 * hz < highest {
                            0.18 * sine(7.0 * hz * t)
                        } else {
                            0.0
                        };
                        (sine(hz * t) + 0.4 * sine(2.0 * hz * t)) * fall(3.2 * t)
                            + ring * fall(24.0 * t)
                    },
                );
            }
            Pad => {
                for (tune, place) in [(0.9965, 0.2), (1.0035, 0.8)] {
                    let hz = key(57) * tune;
                    self.add(from, 1.0, long, place, |t| {
                        let loud = (t / 0.12).min((long - t) / 0.15).clamp(0.0, 1.0);
                        let tone = (1..=5)
                            .map(f64::from)
                            .filter(|n| n * hz < highest)
                            .map(|n| sine(n * (hz * t + 0.21)) / (n * n));
                        loud * tone.sum::<f64>()
                    });
                }
            }
            Lead => {
                let hz = key(57);
                self.add(from, 1.0, long, 0.45, |t| {
                    let loud = (t / 0.02).min((long - t) / 0.04).clamp(0.0, 1.0);
                    let late = ((t - 0.25) / 0.3).clamp(0.0, 1.0);
                    let turns = hz * t + 0.0012 * hz * late * sine(5.3 * t);
                    loud * (sine(turns) + 0.3 * sine(2.0 * turns) + 0.12 * sine(3.0 * turns))
                });
            }
            Bell => {
                let hz = key(69);
                let place = if note.at.is_multiple_of(4) {
                    0.25
                } else {
                    0.75
                };
                self.add(from, 1.0, 1.2, place, |t| {
                    let ring = if 2.76 * hz < highest {
                        0.35 * sine(2.76 * hz * t)
                    } else {
                        0.0
                    };
                    sine(hz * t) * fall(4.5 * t) + ring * fall(9.0 * t)
                });
            }
        }
    }

    /// Add a sound that lasts `seconds`. `sound` says how it is at a time after its start.
    fn add(
        &mut self,
        from: usize,
        level: f64,
        seconds: f64,
        place: f64,
        mut sound: impl FnMut(f64) -> f64,
    ) {
        let rate = f64::from(self.clock.rate());
        let count = (seconds * rate) as usize;
        for n in 0..count {
            // It never begins or ends with a jump: half a millisecond up, five down.
            let up = n as f64 / rate / 0.000_5;
            let down = (count - 1 - n) as f64 / rate / 0.005;
            let x = level * up.min(down).min(1.0) * sound(n as f64 / rate);
            for (side, gain) in self.sides.iter_mut().zip([1.0 - place, place]) {
                if let Some(sum) = side.get_mut(from + n) {
                    *sum += x * gain;
                }
            }
        }
    }

    fn finish(self, peak: f64) -> [Vec<f32>; 2] {
        let all = self.sides.iter().flatten();
        let most = all.fold(1e-9f64, |most, x| most.max(x.abs()));
        let fade = f64::from(self.clock.rate() * FADE_MS) / 1_000.0;
        self.sides.map(|side| {
            let last = side.len().saturating_sub(1);
            // What rings on past the end is faded out.
            let level = |n: usize| ((last - n) as f64 / fade).min(1.0) * peak / most;
            side.iter()
                .enumerate()
                .map(|(n, x)| (x * level(n)) as f32)
                .collect()
        })
    }
}

/// How a sound dies away: 1 at 0, and close to e⁻ˣ. From plain arithmetic, and never negative.
fn fall(x: f64) -> f64 {
    let y = 1.0 + x / 32.0;
    let square = |x: f64| x * x;
    1.0 / square(square(square(square(square(y)))))
}

/// A sine from plain arithmetic: `turns` counts whole turns. Within 0.1 % of the true sine.
fn sine(turns: f64) -> f64 {
    let turn = turns - turns.floor();
    let x = 2.0 * turn - 1.0;
    let y = 4.0 * x * (1.0 - x.abs());
    -(0.225 * (y * y.abs() - y) + y)
}

/// A key's frequency, numbered as in MIDI: key 69 is 440 Hz.
fn hz(key: u8) -> f64 {
    const HALF_STEP: f64 = 1.059_463_094_359_295_3;
    let up = (69..key).fold(440.0, |hz, _| hz * HALF_STEP);
    (key..69).fold(up, |hz, _| hz / HALF_STEP)
}

/// Noise that is the same every time.
struct Noise(u32);

impl Noise {
    /// The next number from −1 to 1.
    fn next(&mut self) -> f64 {
        self.0 = self.0.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        f64::from(self.0 >> 16) / 32_768.0 - 1.0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_line_is_whole_bars_and_says_only_what_can_be_played() {
        for (name, lines) in PATTERNS.iter().flatten().flatten() {
            let bars: Vec<usize> = lines.iter().map(|(_, t)| symbols(t).count()).collect();
            assert!(bars.iter().all(|n| *n == bars[0]), "{name}: {bars:?}");
            assert_eq!(bars[0] % 16, 0, "{name}");
            for (_, text) in *lines {
                assert!(
                    symbols(text).all(|c| "xo.-0123456789".contains(c)),
                    "{name}"
                );
            }
        }
    }

    #[test]
    fn every_loop_begins_and_ends_in_silence_and_stays_below_its_level() {
        let set = set(44_100, 97.3).unwrap();
        for (track, loudest) in PEAKS.iter().enumerate() {
            for cell in (0..SCENES).filter_map(|scene| set.cell(track, scene)) {
                for side in &cell.sides {
                    let most = side.iter().fold(0.0f32, |most, x| most.max(x.abs()));
                    assert!(most > 0.02 && f64::from(most) <= loudest + 1e-6);
                    assert_eq!((side.first(), side.last()), (Some(&0.0), Some(&0.0)));
                    assert_eq!(side.len() as u64, set.clock().bar(u64::from(cell.bars)));
                }
            }
        }
        assert!(PEAKS.iter().sum::<f64>() < 0.96);
    }
}
