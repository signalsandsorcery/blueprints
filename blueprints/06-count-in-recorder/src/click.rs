//! The click and the beat grid.
//!
//! The two clicks are short tones made with `+ − × ÷` and `floor` only, so a render is the same, bit for bit, on
//! every platform. Where each beat falls is the tempo map's answer (`orrery-time`); the app never multiplies a tempo
//! by a sample rate itself.

use orrery_time::{MeterChange, PPQ, TempoChange, TempoMap};

/// How long a click lasts.
pub const CLICK_MS: u32 = 25;
/// The accented click (the first beat of a bar): its pitch and level.
const ACCENT: (f64, f64) = (1_760.0, 0.5);
/// Every other beat.
const BEAT: (f64, f64) = (880.0, 0.35);

/// The sine of `turns` whole turns, with `+ − × ÷` and `floor` only. Within 1e-9 of the true value.
pub fn sine(turns: f64) -> f64 {
    // Into [-0.5, 0.5), then folded into [-0.25, 0.25], where the series below is accurate.
    let x = turns - (turns + 0.5).floor();
    let x = if x > 0.25 {
        0.5 - x
    } else if x < -0.25 {
        -0.5 - x
    } else {
        x
    };
    let a = x * std::f64::consts::TAU;
    let a2 = a * a;
    // The Taylor series to a^13, nested.
    a * (1.0
        - a2 / 6.0
            * (1.0
                - a2 / 20.0
                    * (1.0
                        - a2 / 42.0 * (1.0 - a2 / 72.0 * (1.0 - a2 / 110.0 * (1.0 - a2 / 156.0))))))
}

/// The two clicks at one sample rate.
#[derive(Clone, Debug)]
pub struct Clicks {
    /// The first beat of a bar.
    pub accent: Vec<f32>,
    /// Every other beat.
    pub beat: Vec<f32>,
}

impl Clicks {
    /// Both clicks at `rate` Hz.
    pub fn new(rate: u32) -> Clicks {
        Clicks {
            accent: tone(rate, ACCENT),
            beat: tone(rate, BEAT),
        }
    }

    /// The click of beat `k`.
    pub fn of(&self, accented: bool) -> &[f32] {
        if accented { &self.accent } else { &self.beat }
    }
}

/// A tone of `hz` at `gain`: a 1 ms rise, then a cubic fall to silence at [`CLICK_MS`].
fn tone(rate: u32, (hz, gain): (f64, f64)) -> Vec<f32> {
    let len = (u64::from(rate) * u64::from(CLICK_MS) / 1000) as usize;
    let rise = (rate / 1000).max(1) as usize;
    (0..len)
        .map(|i| {
            let t = i as f64;
            let rising = if i < rise { t / rise as f64 } else { 1.0 };
            let left = 1.0 - t / len as f64;
            (gain * rising * left * left * left * sine(hz * t / f64::from(rate))) as f32
        })
        .collect()
}

/// What to play and record, in musical terms.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Settings {
    /// The tempo, in thousandths of a beat per minute.
    pub milli_bpm: u32,
    /// Beats in a bar (each a quarter note).
    pub beats_per_bar: u32,
    /// Bars of count-in before the take.
    pub count_in_bars: u32,
    /// Bars recorded.
    pub record_bars: u32,
}

impl Default for Settings {
    fn default() -> Settings {
        Settings {
            milli_bpm: 120_000,
            beats_per_bar: 4,
            count_in_bars: 1,
            record_bars: 2,
        }
    }
}

impl Settings {
    /// Whether the values are in range: 30 to 300 bpm, 1 to 12 beats a bar, 0 to 4 bars of count-in, 1 to 64 bars
    /// recorded.
    pub fn check(&self) -> Result<(), String> {
        if !(30_000..=300_000).contains(&self.milli_bpm) {
            return Err(format!(
                "a tempo of {} bpm is outside 30 to 300",
                f64::from(self.milli_bpm) / 1000.0
            ));
        }
        if !(1..=12).contains(&self.beats_per_bar) {
            return Err(format!(
                "{} beats a bar is outside 1 to 12",
                self.beats_per_bar
            ));
        }
        if self.count_in_bars > 4 {
            return Err(format!("{} bars of count-in is over 4", self.count_in_bars));
        }
        if !(1..=64).contains(&self.record_bars) {
            return Err(format!(
                "{} bars to record is outside 1 to 64",
                self.record_bars
            ));
        }
        Ok(())
    }

    /// Beats of count-in: the index of the downbeat.
    pub fn count_in_beats(&self) -> usize {
        (self.count_in_bars * self.beats_per_bar) as usize
    }

    /// Every beat played: the count-in and the take.
    pub fn beats(&self) -> usize {
        ((self.count_in_bars + self.record_bars) * self.beats_per_bar) as usize
    }
}

/// Where each beat starts, in frames from the first beat.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Grid {
    beats_per_bar: usize,
    /// `frames[k]`: where beat `k` starts; the last entry is where the last bar ends.
    frames: Vec<u64>,
}

impl Grid {
    /// The grid of `settings` at `rate` Hz.
    pub fn new(settings: &Settings, rate: u32) -> Result<Grid, String> {
        settings.check()?;
        let map = TempoMap::new(
            rate,
            &[TempoChange::new(0, settings.milli_bpm)],
            &[MeterChange::new(0, settings.beats_per_bar as u16, 4)],
        )
        .map_err(|e| format!("the tempo map refused the settings: {e:?}"))?;
        let frames = (0..=settings.beats())
            .map(|k| map.frame_at(k as i64 * PPQ))
            .collect();
        Ok(Grid {
            beats_per_bar: settings.beats_per_bar as usize,
            frames,
        })
    }

    /// Beats in the grid.
    pub fn beats(&self) -> usize {
        self.frames.len() - 1
    }

    /// Where beat `k` starts (`k == beats()`: where the last bar ends).
    pub fn frame(&self, k: usize) -> u64 {
        self.frames[k]
    }

    /// Whether beat `k` starts a bar.
    pub fn accented(&self, k: usize) -> bool {
        k.is_multiple_of(self.beats_per_bar)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_sine_is_close_everywhere() {
        let mut worst = 0.0f64;
        for i in -4000..=4000 {
            let turns = f64::from(i) / 997.0;
            worst = worst.max((sine(turns) - (turns * std::f64::consts::TAU).sin()).abs());
        }
        assert!(worst < 1e-9, "{worst}");
        assert_eq!(sine(0.0), 0.0);
    }

    #[test]
    fn beats_fall_where_arithmetic_puts_them() {
        // 120 bpm at 48 kHz: a beat is 24 000 frames.
        let g = Grid::new(&Settings::default(), 48_000).unwrap();
        assert_eq!(g.beats(), 12);
        assert_eq!(g.frame(1), 24_000);
        assert_eq!(g.frame(12), 288_000);
        assert!(g.accented(0) && g.accented(4) && !g.accented(5));
        // 133.7 bpm: a beat is 21 540.763 frames; frames are rounded up.
        let s = Settings {
            milli_bpm: 133_700,
            ..Settings::default()
        };
        let g = Grid::new(&s, 48_000).unwrap();
        assert_eq!((g.frame(1), g.frame(3)), (21_541, 64_623));
    }

    #[test]
    fn settings_out_of_range_are_refused() {
        let ok = Settings::default();
        assert!(ok.check().is_ok());
        for bad in [
            Settings {
                milli_bpm: 29_999,
                ..ok
            },
            Settings {
                beats_per_bar: 0,
                ..ok
            },
            Settings {
                count_in_bars: 5,
                ..ok
            },
            Settings {
                record_bars: 0,
                ..ok
            },
        ] {
            assert!(bad.check().is_err(), "{bad:?}");
        }
    }

    #[test]
    fn a_click_rises_and_falls_to_silence() {
        let c = Clicks::new(48_000);
        assert_eq!(c.accent.len(), 1_200);
        assert_eq!(c.accent[0], 0.0);
        let peak = c.accent.iter().fold(0.0f32, |m, s| m.max(s.abs()));
        assert!(peak > 0.3 && peak <= 0.5, "{peak}");
        assert!(c.accent[1_199].abs() < 1e-6);
    }
}
