//! Counts the calls that come late, where the backend cannot.
//!
//! `aethergate` counts them in its `Runner`: a call is late if it starts more than two periods after the one before. For
//! that it needs the time of each call. On a computer the backend gives it. In a browser `aethergate-web` works the time
//! out from the number of frames, and by that clock nothing is ever late. So the page gives the time, and this runs a
//! second `Runner` beside the first: it plays nothing and only counts.

use std::sync::Arc;

use aethergate::runner::Runner;
use aethergate::{Counters, DeviceId, Direction, Granted, Io, IoTime, Process, SampleFormat};

struct Nothing;

impl Process for Nothing {
    fn prepare(&mut self, _: &Granted) {}
    fn process(&mut self, _: &mut Io<'_>) {}
}

/// The most calls in a row that [`Groups`] tells apart: 8,192 frames, if each is for 128.
pub const MOST: usize = 64;

/// Finds out how many frames a device takes at a time, from when a browser calls.
///
/// A browser makes 128 frames a call, and a device takes more at once. So the calls come in groups: a few in a row, then
/// a rest. Browsers have a figure of their own for this, but not all of them, and with a figure too small every rest would
/// count as late.
#[derive(Clone, Debug)]
pub struct Groups {
    /// How often a group had so many calls.
    sizes: [u32; MOST],
    size: usize,
    last: Option<u64>,
    /// Half the time that a call's frames last.
    rest: u64,
    frames: u32,
}

impl Groups {
    /// For calls of `frames` frames each.
    pub fn new(rate: u32, frames: u32) -> Groups {
        Groups {
            sizes: [0; MOST],
            size: 0,
            last: None,
            rest: u64::from(frames) * 500_000_000 / u64::from(rate.max(1)),
            frames,
        }
    }

    /// A call began at this time.
    pub fn call(&mut self, nanoseconds: u64) {
        let rested = self
            .last
            .is_some_and(|last| nanoseconds.saturating_sub(last) > self.rest);
        if rested {
            self.sizes[self.size.clamp(1, MOST) - 1] += 1;
            self.size = 0;
        }
        self.size += 1;
        self.last = Some(nanoseconds);
    }

    /// The frames that nine of ten groups do not exceed. `None` before the first group was over.
    pub fn period(&self) -> Option<u32> {
        let all: u32 = self.sizes.iter().sum();
        let mut left = (all * 9).div_ceil(10);
        for (size, count) in (1..).zip(self.sizes) {
            if count >= left && all > 0 {
                return Some(size * self.frames);
            }
            left -= count.min(left);
        }
        None
    }
}

/// The count of calls and of late ones.
pub struct Watch {
    runner: Runner,
    counters: Arc<Counters>,
    frame: u64,
}

impl Watch {
    /// Watch a device that asks for `period` frames at a time.
    pub fn new(rate: u32, period: u32) -> Watch {
        let granted = Granted::new(
            DeviceId("watched".into()),
            Direction::Output,
            rate.max(1),
            period.max(1),
            1,
            SampleFormat::F32,
        );
        let runner = Runner::new(Box::new(Nothing), &granted, None);
        let counters = runner.counters();
        Watch {
            runner,
            counters,
            frame: 0,
        }
    }

    /// A call for `frames` frames began at this time. A browser often calls several times in a row for one period of the
    /// device: those have the same time, or nearly, and are not late.
    pub fn call(&mut self, frames: u32, nanoseconds: u64) {
        let time = IoTime::new(self.frame, nanoseconds, 0);
        self.runner.run(frames as usize, &mut [], &[], time);
        self.frame += u64::from(frames);
    }

    /// Calls so far.
    pub fn calls(&self) -> u64 {
        self.counters.read().callbacks
    }

    /// Late ones among them.
    pub fn late(&self) -> u64 {
        self.counters.read().late
    }
}
