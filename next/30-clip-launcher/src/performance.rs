//! What you pressed, and when: enough to hear it once more, or to save it.
//!
//! A performance is a short list: this many frames after the first clip, that was pressed. Saving gives the list to a
//! second engine with no device. It is the same engine, so the file is what was heard, sample for sample.

use std::sync::Arc;

use aethergate::Offline;
pub use scriptorium_codec::SampleFormat;
use scriptorium_codec::WavStream;

use crate::engine::{self, Act, Control, Report, What};
use crate::set::{BEATS, Clock, SCENES, Set, TRACKS};

/// Frames in one piece of the file.
const PIECE: usize = 4_096;
/// The longest file, in seconds.
pub const LONGEST: u64 = 20 * 60;
/// The demo, as [`Performance::read`] takes it.
pub const DEMO: &str = "1:1 5:2 9:c3 11:3 15:a5 17:4 21:3 25:e4 27:5 31:-";

/// One press.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Step {
    /// Frames after the first clip began.
    pub frame: u64,
    /// What was pressed.
    pub act: Act,
}

/// Everything since the first clip began.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Performance {
    steps: Vec<Step>,
    /// The output frame that the first clip began on.
    origin: u64,
    /// How long it was, once it is over.
    frames: Option<u64>,
}

impl Performance {
    /// Write down what the engine reports. A clip that begins after a rest begins a new performance.
    pub fn hear(&mut self, report: &Report) {
        match report.what {
            What::Took(act) => {
                if self.steps.is_empty() || self.frames.is_some() {
                    self.steps.clear();
                    (self.origin, self.frames) = (report.frame, None);
                }
                let frame = report.frame - self.origin;
                self.steps.push(Step { frame, act });
            }
            What::Rest if !self.steps.is_empty() => {
                self.frames.get_or_insert(report.frame - self.origin);
            }
            _ => {}
        }
    }

    /// The presses, in order.
    pub fn steps(&self) -> &[Step] {
        &self.steps
    }

    /// How long it is: to its end, or if it still goes on, to the output frame `now`.
    pub fn frames(&self, now: u64) -> u64 {
        self.frames.unwrap_or(now.saturating_sub(self.origin))
    }

    /// Read a performance from text: `1:1 5:c2 9:c- 13:-` starts scene 1 on bar 1, the clip of track C and scene 2 on
    /// bar 5, ends track C on bar 9 and everything on bar 13. Without an end it goes on for eight bars.
    pub fn read(text: &str, clock: &Clock) -> Result<Performance, String> {
        let mut steps = Vec::new();
        let mut last = 0;
        for word in text.split_whitespace() {
            let what = || format!("{word} is not a bar and a press, for example 5:c2");
            let (bar, pressed) = word.split_once(':').ok_or_else(what)?;
            let bar: u64 = bar.parse().map_err(|_| what())?;
            let act = press(pressed).ok_or_else(what)?;
            if bar > 10_000 {
                return Err(format!("{word}: there are 10000 bars"));
            }
            if steps.is_empty() && bar != 1 || bar < last {
                return Err(format!("{word}: begin on bar 1 and go forward"));
            }
            last = bar;
            // Half a beat before, as a hand would. Then it happens on the bar.
            let frame = match bar - 1 {
                0 => 0,
                before => clock.sixteenth(before * 4 * BEATS - 2),
            };
            steps.push(Step { frame, act });
        }
        if steps.is_empty() {
            return Err("there is nothing to play".into());
        }
        if !matches!(steps.last(), Some(step) if matches!(step.act, Act::StopAll | Act::Halt)) {
            last += 8;
            let frame = clock.sixteenth((last - 1) * 4 * BEATS - 2);
            let act = Act::StopAll;
            steps.push(Step { frame, act });
        }
        Ok(Performance {
            steps,
            origin: 0,
            frames: Some(clock.bar(last - 1)),
        })
    }
}

/// Read one press: `2` a scene, `c2` a clip, `c-` ends a track, `c.` leaves it as it is, `-` ends everything, `.` halts.
pub fn press(text: &str) -> Option<Act> {
    let scene = |c: char| {
        (c.to_digit(10)? as usize)
            .checked_sub(1)
            .filter(|n| *n < SCENES)
    };
    let mut letters = text.chars();
    let first = letters.next()?;
    let track = (first as usize).checked_sub('a' as usize);
    let act = match (track.filter(|n| *n < TRACKS), first) {
        (Some(track), _) => match letters.next()? {
            '-' => Act::Stop(track),
            '.' => Act::Leave(track),
            digit => Act::Clip {
                track,
                scene: scene(digit)?,
            },
        },
        (None, '-') => Act::StopAll,
        (None, '.') => Act::Halt,
        (None, digit) => Act::Scene(scene(digit)?),
    };
    letters.next().is_none().then_some(act)
}

/// The engine with no device, pressing what a performance says, each on its frame.
pub struct Replay {
    renderer: Offline,
    control: Control,
    steps: std::vec::IntoIter<Step>,
    next: Option<Step>,
    at: u64,
}

impl Replay {
    /// Begin at its beginning.
    pub fn new(set: Arc<Set>, performance: &Performance) -> Result<Replay, String> {
        let (renderer, mut control) = engine::offline(set.clock().rate(), PIECE as u32)?;
        control.use_set(set)?;
        let mut steps = performance.steps.clone().into_iter();
        Ok(Replay {
            renderer,
            control,
            next: steps.next(),
            steps,
            at: 0,
        })
    }

    /// The next frames, interleaved in stereo.
    pub fn render(&mut self, out: &mut [f32]) -> Result<(), String> {
        let mut done = 0;
        while done < out.len() / 2 {
            while let Some(step) = self.next.filter(|step| step.frame <= self.at) {
                self.control.press(step.act)?;
                self.next = self.steps.next();
            }
            let mut count = PIECE.min(out.len() / 2 - done);
            if let Some(step) = self.next {
                count = count.min((step.frame - self.at) as usize);
            }
            self.renderer.render(&mut out[2 * done..2 * (done + count)]);
            while self.control.report().is_some() {}
            self.at += count as u64;
            done += count;
        }
        Ok(())
    }
}

/// Writes a WAV file piece by piece, so that whoever calls it can do other work in between.
pub struct Saving {
    replay: Replay,
    stream: Option<WavStream>,
    left: u64,
    bytes: Vec<u8>,
}

impl Saving {
    /// Begin. `now` is the output frame that a performance that still goes on is saved up to.
    pub fn new(
        set: Arc<Set>,
        performance: &Performance,
        now: u64,
        format: SampleFormat,
    ) -> Result<Saving, String> {
        let rate = set.clock().rate();
        let left = performance.frames(now).min(LONGEST * u64::from(rate));
        if left == 0 {
            return Err("nothing was played yet".into());
        }
        let stream = WavStream::new(2, rate, format).map_err(|e| format!("{e:?}"))?;
        let bytes = stream.header_for(left).as_bytes().to_vec();
        let replay = Replay::new(set, performance)?;
        Ok(Saving {
            replay,
            stream: Some(stream),
            left,
            bytes,
        })
    }

    /// The bytes that are ready: the header first, then what [`Saving::step`] made.
    pub fn bytes(&self) -> &[u8] {
        &self.bytes
    }

    /// Make the next bytes. False when the file is complete.
    pub fn step(&mut self) -> Result<bool, String> {
        self.bytes.clear();
        let Some(mut stream) = self.stream.take() else {
            return Ok(false);
        };
        let count = self.left.min(PIECE as u64) as usize;
        if count == 0 {
            // A file with an odd number of bytes gets one more.
            let (_, closing) = stream.finish();
            self.bytes.extend_from_slice(closing);
            return Ok(!closing.is_empty());
        }
        let mut both = vec![0.0; 2 * count];
        self.replay.render(&mut both)?;
        let side = |n: usize| {
            both.iter()
                .skip(n)
                .step_by(2)
                .copied()
                .collect::<Vec<f32>>()
        };
        let (left, right) = (side(0), side(1));
        self.left -= count as u64;
        self.bytes.resize(count * stream.bytes_per_frame(), 0);
        stream
            .encode(&[&left[..], &right[..]], &mut self.bytes)
            .map_err(|e| format!("{e:?}"))?;
        self.stream = Some(stream);
        Ok(true)
    }
}

/// The whole file at once.
pub fn wav(
    set: &Arc<Set>,
    performance: &Performance,
    now: u64,
    format: SampleFormat,
) -> Result<Vec<u8>, String> {
    let mut saving = Saving::new(Arc::clone(set), performance, now, format)?;
    let mut out = saving.bytes().to_vec();
    while saving.step()? {
        out.extend_from_slice(saving.bytes());
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_press_is_read_and_nonsense_is_refused() {
        let clip = |track, scene| Act::Clip { track, scene };
        for (text, act) in [
            ("1", Act::Scene(0)),
            ("a1", clip(0, 0)),
            ("e5", clip(4, 4)),
            ("c-", Act::Stop(2)),
            ("c.", Act::Leave(2)),
            ("-", Act::StopAll),
            (".", Act::Halt),
        ] {
            assert_eq!(press(text), Some(act), "{text}");
        }
        for text in [
            "", "0", "6", "a", "a0", "a6", "f1", "a12", "12", "--", "é1", "A1",
        ] {
            assert_eq!(press(text), None, "{text}");
        }
    }

    #[test]
    fn a_performance_is_read_and_nonsense_is_refused() {
        let clock = Clock::new(48_000, 120.0).unwrap();
        let read = |text: &str| Performance::read(text, &clock);
        let steps = read("1:1 3:b2 5:-").unwrap();
        // Half a beat before bars 3 and 5, and it ends on bar 5.
        let frames: Vec<u64> = steps.steps().iter().map(|step| step.frame).collect();
        assert_eq!(frames, [0, 2 * 96_000 - 12_000, 4 * 96_000 - 12_000]);
        assert_eq!(steps.frames(0), 4 * 96_000);
        assert_eq!(read("1:1").unwrap().frames(0), 8 * 96_000);
        assert!(read(DEMO).is_ok());
        for text in [
            "",
            "2:1",
            "1:1 5:2 4:3",
            "1:9",
            "1",
            "x:1",
            "1:1 99999999999999999999:2",
        ] {
            assert!(read(text).is_err(), "{text}");
        }
    }
}
