//! A performance that is written down: which pads, which sound, and when Record, Undo and Stop are pressed. The demo is one,
//! and the self-test has others.
//!
//! Playing one with no device gives the WAV file. It is the same engine, so the file is what you would hear.

use aethergate::Offline;
pub use scriptorium_codec::SampleFormat;
use scriptorium_codec::WavStream;

use crate::clock::STEPS;
use crate::engine::{self, Act, Control};
use crate::looper::Report;
use crate::voice::{PADS, Sound};

/// The sample rate that everything is heard at if nobody asks for another one.
pub const RATE: u32 = 48_000;
/// The block that a file is rendered in.
const BLOCK: u32 = 256;

/// Something that is done. The bars are counted from the first one, from 1.
#[derive(Clone, Copy, Debug)]
pub enum Do<'a> {
    /// In the middle of the bar before `bar`: whatever waits for a bar then happens on `bar`. For the first bar it is before
    /// everything.
    Press(u64, Act),
    /// From `bar` on, these pads. A bar has 16 letters: a digit is a pad that goes down, `-` holds it, `.` lets go.
    Notes(u64, Sound, &'a str),
}

/// The demo. The first bar counts in.
pub const DEMO: &[Do<'static>] = &[
    Do::Press(1, Act::Record(2)),
    Do::Notes(2, Sound::Bass, "1--.1.4-..3-..2. 1--.1.4-6-5-3-2."),
    Do::Press(4, Act::Record(2)),
    Do::Notes(4, Sound::Keys, "..6...5...6..7.. ..6...5...4..3.."),
    Do::Press(6, Act::Record(4)),
    Do::Notes(
        6,
        Sound::Strings,
        "3--------------- 4--------------- 2--------------- 1--------------.",
    ),
    Do::Press(10, Act::Record(1)),
    Do::Notes(10, Sound::Drums, "..8..8....8.5.33"),
    Do::Press(13, Act::Undo),
    Do::Press(15, Act::Redo),
    Do::Press(19, Act::Stop),
];

/// One pad of a phrase: when it goes down and when it goes up, in sixteenths.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Pad {
    pad: usize,
    down: u64,
    up: u64,
}

/// Read the pads of a phrase.
fn pads(phrase: &str) -> Result<Vec<Pad>, String> {
    let mut all: Vec<Pad> = Vec::new();
    let mut holds = false;
    for (at, letter) in phrase.chars().filter(|c| !c.is_whitespace()).enumerate() {
        let at = at as u64;
        match letter {
            '.' => holds = false,
            '-' if holds => {
                if let Some(pad) = all.last_mut() {
                    pad.up = at + 1;
                }
            }
            '1'..='8' => {
                holds = true;
                let pad = letter as usize - '1' as usize;
                all.push(Pad {
                    pad,
                    down: at,
                    up: at + 1,
                });
            }
            _ => return Err(format!("{letter} in {phrase} is no pad from 1 to {PADS}")),
        }
    }
    Ok(all)
}

/// Whether a phrase can be read.
pub fn check(phrase: &str) -> Result<(), String> {
    pads(phrase).map(|_| ())
}

/// Plays a performance: call [`Player::tend`] a few times in every bar.
#[derive(Debug)]
pub struct Player<'a> {
    todo: &'a [Do<'a>],
}

impl<'a> Player<'a> {
    /// The performance must be in the order in which things are done.
    pub fn new(todo: &'a [Do<'a>]) -> Player<'a> {
        Player { todo }
    }

    /// The output frame on which the next thing has to be done, or 0 for at once. `None` when everything is done.
    pub fn next(&self, control: &Control) -> Option<u64> {
        let before = match self.todo.first()? {
            Do::Press(bar, _) | Do::Notes(bar, ..) => bar.saturating_sub(1) * STEPS,
        };
        if before == 0 {
            return Some(0);
        }
        Some(control.sixteenth(before - STEPS / 2).unwrap_or(u64::MAX))
    }

    /// Do what is due.
    pub fn tend(&mut self, control: &mut Control) -> Result<(), String> {
        while self
            .next(control)
            .is_some_and(|frame| frame <= control.now())
        {
            self.one(control)?;
        }
        Ok(())
    }

    /// Do everything now. Notes wait for their frames.
    pub fn now(&mut self, control: &mut Control) -> Result<(), String> {
        while !self.todo.is_empty() {
            self.one(control)?;
        }
        Ok(())
    }

    fn one(&mut self, control: &mut Control) -> Result<(), String> {
        let Some((first, rest)) = self.todo.split_first() else {
            return Ok(());
        };
        self.todo = rest;
        match *first {
            Do::Press(_, act) => control.act(act)?,
            Do::Notes(bar, sound, phrase) => {
                let first = bar.saturating_sub(1) * STEPS;
                for pad in pads(phrase)? {
                    let at = |step| control.sixteenth(first + step).ok_or("nothing runs");
                    let (down, up) = (at(pad.down)?, at(pad.up)?);
                    // A number that no other pad has.
                    let id = down * PADS as u64 + pad.pad as u64;
                    control.pad_down(sound, id, pad.pad, 0.8, down)?;
                    // A little before the next step, so that the same pad can go down again.
                    control.pad_up(sound, id, up - 200)?;
                }
            }
        }
        Ok(())
    }
}

/// An engine with no device, and what it has rendered.
#[derive(Debug)]
pub struct Take {
    renderer: Offline,
    /// The control side.
    pub control: Control,
    /// Everything that was heard, stereo and interleaved.
    pub heard: Vec<f32>,
    /// Everything that was reported.
    pub told: Vec<Report>,
}

impl Take {
    /// An engine that renders blocks of `block` frames.
    pub fn new(rate: u32, block: u32, tempo: f64) -> Result<Take, String> {
        let (renderer, mut control) = engine::offline(rate, block)?;
        control.tempo(tempo)?;
        let (heard, told) = (Vec::new(), Vec::new());
        Ok(Take {
            renderer,
            control,
            heard,
            told,
        })
    }

    /// Render up to an output frame.
    pub fn to(&mut self, frame: u64) {
        while self.control.now() < frame {
            // At most a tenth of a second at once, so that no report finds the queue full.
            let count = (frame - self.control.now()).min(4_800) as usize;
            let begin = self.heard.len();
            self.heard.resize(begin + 2 * count, 0.0);
            self.renderer.render(&mut self.heard[begin..]);
            while let Some(report) = self.control.report() {
                self.told.push(report);
            }
        }
    }

    /// Play a performance to its end, and half a second more for what still rings.
    pub fn play(&mut self, todo: &[Do<'_>]) -> Result<(), String> {
        let mut player = Player::new(todo);
        while let Some(frame) = player.next(&self.control) {
            if frame == u64::MAX {
                // Play was pressed. The first block says when the first bar is.
                self.to(self.control.now() + 1);
            } else {
                self.to(frame);
                player.tend(&mut self.control)?;
            }
        }
        self.to(self.control.now() + u64::from(self.control.clock().rate()) / 2);
        Ok(())
    }
}

/// The demo as a WAV file.
pub fn wav(tempo: f64, format: SampleFormat) -> Result<Vec<u8>, String> {
    let mut take = Take::new(RATE, BLOCK, tempo)?;
    take.play(DEMO)?;
    let side = |n: usize| {
        take.heard
            .iter()
            .skip(n)
            .step_by(2)
            .copied()
            .collect::<Vec<f32>>()
    };
    let (left, right) = (side(0), side(1));
    let words = |e| format!("{e:?}");
    let mut stream = WavStream::new(2, RATE, format).map_err(words)?;
    let mut bytes = stream.header_for(left.len() as u64).as_bytes().to_vec();
    let begin = bytes.len();
    bytes.resize(begin + left.len() * stream.bytes_per_frame(), 0);
    stream
        .encode(&[&left[..], &right[..]], &mut bytes[begin..])
        .map_err(words)?;
    let (_, closing) = stream.finish();
    bytes.extend_from_slice(closing);
    Ok(bytes)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_phrase_is_read_and_nonsense_is_refused() {
        let pad = |pad, down, up| Pad { pad, down, up };
        assert_eq!(
            pads("1--.2.33 ....8---").unwrap(),
            [
                pad(0, 0, 3),
                pad(1, 4, 5),
                pad(2, 6, 7),
                pad(2, 7, 8),
                pad(7, 12, 16)
            ]
        );
        for phrase in ["9", "0", "a", "1,"] {
            assert!(pads(phrase).is_err(), "{phrase}");
        }
    }

    #[test]
    fn the_phrases_of_the_demo_fill_whole_bars() {
        for one in DEMO {
            if let Do::Notes(_, _, phrase) = one {
                let steps = phrase.chars().filter(|c| !c.is_whitespace()).count();
                assert_eq!(steps % STEPS as usize, 0, "{phrase}");
            }
        }
    }
}
