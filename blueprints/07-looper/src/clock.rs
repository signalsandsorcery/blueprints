//! On which frame a bar begins.
//!
//! A bar seldom lasts a whole number of frames: at 97 beats a minute and 48 000 Hz it is 118 762.887 of them. Orrery's
//! [`TempoMap`] rounds every beat by itself, from the beginning, so the rounding never adds up. One bar has 118 762 frames
//! and another 118 763, and a loop has to live with both: see [`crate::looper`].

use orrery_time::{Frame, MeterChange, PPQ, TempoChange, TempoMap};

/// The beats of a bar.
pub const BEATS: u64 = 4;
/// The sixteenths of a bar.
pub const STEPS: u64 = 4 * BEATS;
/// The slowest and the fastest tempo, in beats a minute.
pub const TEMPOS: std::ops::RangeInclusive<f64> = 60.0..=200.0;
/// How long the end of a round and the beginning of the next one are joined for.
pub const JOIN_MS: u32 = 10;

/// The tempo and the sample rate.
#[derive(Clone, Debug)]
pub struct Clock {
    map: TempoMap,
}

impl Clock {
    /// A clock for this many beats a minute. Orrery counts in thousandths of them.
    pub fn new(rate: u32, tempo: f64) -> Result<Clock, String> {
        if !TEMPOS.contains(&tempo) {
            let (least, most) = (TEMPOS.start(), TEMPOS.end());
            return Err(format!("the tempo can be from {least} to {most}"));
        }
        let tempo = TempoChange::from_bpm(0, tempo);
        let map = TempoMap::new(rate, &[tempo], &[MeterChange::new(0, BEATS as u16, 4)])
            .map_err(|e| format!("no clock at {rate} Hz: {e:?}"))?;
        Ok(Clock { map })
    }

    /// Frames a second.
    pub fn rate(&self) -> u32 {
        self.map.sample_rate()
    }

    /// Beats a minute.
    pub fn tempo(&self) -> f64 {
        f64::from(self.map.milli_bpm_at(0)) / 1_000.0
    }

    /// The frame that a sixteenth begins on, both counted from 0.
    pub fn sixteenth(&self, step: u64) -> Frame {
        self.map.frame_at(step as i64 * PPQ / 4)
    }

    /// The frame that a bar begins on, both counted from 0.
    pub fn bar(&self, bar: u64) -> Frame {
        self.sixteenth(bar * STEPS)
    }
}

/// The frames of a join at a sample rate.
pub fn join(rate: u32) -> usize {
    (rate * JOIN_MS / 1_000).max(1) as usize
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_rounding_of_a_bar_never_adds_up() {
        let clock = Clock::new(48_000, 97.0).unwrap();
        let bar = 48_000.0 * 240.0 / 97.0;
        let lengths: Vec<_> = (0..9).map(|n| clock.bar(n + 1) - clock.bar(n)).collect();
        assert!(lengths.contains(&118_762) && lengths.contains(&118_763));
        for n in [1, 1_000, 100_000] {
            let off = clock.bar(n) as f64 - n as f64 * bar;
            assert!((0.0..1.0).contains(&off), "{off}");
        }
    }

    #[test]
    fn nonsense_is_refused() {
        for (rate, tempo) in [
            (0, 97.0),
            (48_000, 0.0),
            (48_000, f64::NAN),
            (48_000, 201.0),
        ] {
            assert!(Clock::new(rate, tempo).is_err(), "{rate} Hz, {tempo}");
        }
    }
}
