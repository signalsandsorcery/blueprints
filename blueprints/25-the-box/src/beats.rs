//! The beats in the box, what it remembers, and what each key does.

use std::fmt;

use drum_machine::kit::{KITS, Sounds};
use drum_machine::pattern::{Meter, Pattern};

/// How many beats there are.
pub const BEATS: usize = 6;

/// A beat's name and its bar. `number` counts from 0 and goes round.
pub fn beat(number: usize) -> (&'static str, Pattern) {
    let bar = Pattern::empty();
    match number % BEATS {
        0 => ("rock", Pattern::demo()),
        1 => (
            "four on the floor",
            bar.with_tempo(124_000)
                .with_row("kick", "X...X...X...X...")
                .with_row("clap", "....x.......x...")
                .with_row("open", "..x...x...x...x."),
        ),
        2 => (
            "break",
            bar.with_tempo(168_000)
                .with_row("kick", "X.x.......xx....")
                .with_row("snare", "....X..x.x..X..x")
                .with_row("hat", "x.x.x.x.x.x.x.x."),
        ),
        3 => (
            "slow and late",
            bar.with_tempo(88_000)
                .with_swing(62)
                .with_row("kick", "X......x..X.....")
                .with_row("snare", "....X.......X...")
                .with_row("hat", "xxx.xxxxxxx.xxxx"),
        ),
        4 => (
            "toms",
            bar.with_tempo(104_500)
                .with_row("kick", "X.....x.X.....x.")
                .with_row("hitom", "..x..x....x..x..")
                .with_row("lotom", "...x...x...x...X")
                .with_row("rim", "....x.......x..."),
        ),
        _ => (
            "two and six",
            bar.with_tempo(133_700)
                .with_meter(Meter::SixEight)
                .with_row("kick", "X...x.......")
                .with_row("snare", "......X.....")
                .with_row("hat", "x.x.x.x.x.xx"),
        ),
    }
}

/// All that the box remembers.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct State {
    /// The beat, below [`BEATS`].
    pub beat: u8,
    /// The drums it is played on: a number in blueprint 05's list of kits.
    pub kit: u8,
    /// Whether it plays.
    pub playing: bool,
}

impl Default for State {
    /// A box out of the shop: the first beat, and it plays.
    fn default() -> State {
        State {
            beat: 0,
            kit: 0,
            playing: true,
        }
    }
}

impl State {
    /// The bar to play.
    pub fn pattern(&self) -> Pattern {
        beat(usize::from(self.beat)).1
    }

    /// The drums to play it on.
    pub fn sounds(&self) -> Sounds {
        KITS[usize::from(self.kit) % KITS.len()].1
    }

    /// What a key makes of it.
    pub fn after(mut self, key: Key) -> State {
        let turn = |n: u8, by: usize, of: usize| ((usize::from(n) + by) % of) as u8;
        match key {
            Key::StartStop => self.playing = !self.playing,
            Key::Next => self.beat = turn(self.beat, 1, BEATS),
            Key::Back => self.beat = turn(self.beat, BEATS - 1, BEATS),
            Key::Beat(n) => self.beat = turn(n, 0, BEATS),
            Key::Drums => self.kit = turn(self.kit, 1, KITS.len()),
        }
        self
    }
}

impl fmt::Display for State {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let does = if self.playing { "playing" } else { "stopped" };
        let (name, _) = beat(usize::from(self.beat));
        let (kit, _) = KITS[usize::from(self.kit) % KITS.len()];
        write!(f, "{does}: beat {}, {name}, {kit} drums", self.beat + 1)
    }
}

/// What the keys do.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Key {
    /// Stop if it plays, play if it does not.
    StartStop,
    /// The next beat. After the last comes the first.
    Next,
    /// The beat before.
    Back,
    /// This beat, counted from 0.
    Beat(u8),
    /// The same beat on other drums.
    Drums,
}

impl Key {
    /// Read a line. An empty one, which is Enter alone, starts and stops.
    pub fn read(line: &str) -> Option<Key> {
        match line.trim() {
            "" | "p" => Some(Key::StartStop),
            "n" | "+" => Some(Key::Next),
            "b" | "-" => Some(Key::Back),
            "d" | "*" => Some(Key::Drums),
            digit => match digit.parse::<usize>() {
                Ok(n) if (1..=BEATS).contains(&n) => Some(Key::Beat(n as u8 - 1)),
                _ => None,
            },
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keys_are_read_and_go_round() {
        let on = State::default();
        let press = |state: State, line| state.after(Key::read(line).unwrap());
        assert!(!press(on, "").playing);
        assert_eq!(press(press(on, "p"), "p"), on);
        assert_eq!(press(on, "n").beat, 1);
        assert_eq!(press(on, "b").beat, BEATS as u8 - 1);
        assert_eq!(press(press(on, "b"), "n"), on);
        assert_eq!(press(on, " 6 ").beat, 5);
        assert_eq!((0..KITS.len()).fold(on, |s, _| press(s, "d")), on);
        for unknown in ["0", "7", "x", "nn", "-1"] {
            assert_eq!(Key::read(unknown), None, "{unknown}");
        }
    }

    #[test]
    fn every_beat_starts_with_a_kick_and_no_two_are_the_same() {
        for n in 0..BEATS {
            let (name, bar) = beat(n);
            assert_eq!((bar.hits()[0].tick, bar.hits()[0].pad), (0, 0), "{name}");
            assert!((0..n).all(|m| beat(m).1 != bar && beat(m).0 != name));
        }
    }
}
