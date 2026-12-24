//! What was measured, and what it means. The terminal and the web page show the same text.
//!
//! Everything that a system may not tell is an [`Option`], and `None` is written as "not measured". Nothing is guessed.
//!
//! There is no limit of this app's own. A call is late by `aethergate`'s rule, more than two periods after the one
//! before, and the clock is behind by the same rule. A gap is what the system itself counted as one.

use std::fmt::Write;

/// What a check found out.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Measured {
    /// The browser, or the operating system.
    pub system: String,
    /// How long it ran, by the system's clock.
    pub seconds: f64,
    /// Whether it ran to its end.
    pub complete: bool,
    /// Frames each second.
    pub rate: Option<u32>,
    /// Frames each call asks for.
    pub block: Option<u32>,
    /// Frames the device takes at a time.
    pub period: Option<u32>,
    /// From the engine to the loudspeaker, in milliseconds, as the system says.
    pub delay_ms: Option<f64>,
    /// What the figure for the delay leaves out, if that is known.
    pub delay_without: Option<String>,
    /// Calls of the engine.
    pub calls: Option<u64>,
    /// Calls that started more than two periods after the one before.
    pub late: Option<u64>,
    /// Gaps the system counted: the device had nothing to play.
    pub gaps: Option<u64>,
    /// How far the sound's clock fell behind the system's, in milliseconds. Negative if it ran ahead.
    pub behind_ms: Option<f64>,
    /// Whether the audio thread runs before others, in words.
    pub thread: Option<String>,
    /// How long the page was hidden behind another one, in seconds. `None` where there is no page.
    pub hidden: Option<f64>,
}

/// What it comes to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Verdict {
    /// It ended before its time.
    Stopped,
    /// Gaps were counted.
    Gaps,
    /// No gap was counted, but calls came late.
    Late,
    /// Gaps cannot be counted here, and the sound's clock fell behind by more than two periods.
    Behind,
    /// Gaps and late calls were counted, and there were none.
    Steady,
    /// Nothing was wrong in what could be measured, and something could not be.
    NothingSeen,
}

impl Measured {
    /// Two periods of the device, in milliseconds.
    fn two_periods(&self) -> Option<f64> {
        Some(2_000.0 * f64::from(self.period?) / f64::from(self.rate?))
    }

    /// The verdict.
    pub fn verdict(&self) -> Verdict {
        let behind = self.behind_ms.zip(self.two_periods());
        match (self.gaps, self.late) {
            _ if !self.complete => Verdict::Stopped,
            (Some(1..), _) => Verdict::Gaps,
            (None, _) if behind.is_some_and(|(by, most)| by > most) => Verdict::Behind,
            (_, Some(1..)) => Verdict::Late,
            (Some(0), Some(0)) => Verdict::Steady,
            _ => Verdict::NothingSeen,
        }
    }

    /// The verdict as a sentence.
    pub fn sentence(&self) -> String {
        match self.verdict() {
            Verdict::Stopped => format!("The sound stopped after {:.0} seconds.", self.seconds),
            Verdict::Gaps => format!("Not steady: {} in the sound.", gaps(self.gaps)),
            Verdict::Behind => format!(
                "Not steady: the sound fell {:.0} ms behind.",
                self.behind_ms.unwrap_or_default()
            ),
            Verdict::Late => match self.gaps {
                Some(_) => "No gap in the sound, but the audio thread was sometimes late.".into(),
                None => "The audio thread was sometimes late. Whether that made a gap cannot be measured here.".into(),
            },
            Verdict::Steady => "Steady: no gap, and never late.".into(),
            Verdict::NothingSeen => {
                "Nothing went wrong in what can be measured here.".into()
            }
        }
    }

    /// Each figure with its name. The first is the one a listener would ask for.
    pub fn lines(&self) -> Vec<(&'static str, String)> {
        let ms = |frames: u32| {
            let rate = self.rate.map(f64::from);
            rate.map_or(String::new(), |r| {
                format!(" ({:.1} ms)", 1_000.0 * f64::from(frames) / r)
            })
        };
        let frames = |count: Option<u32>| told(count.map(|n| format!("{n} frames{}", ms(n))));
        let delay = self.delay_ms.map(|delay| match &self.delay_without {
            Some(what) => format!("at least {delay:.1} ms, without {what}"),
            None => format!("{delay:.1} ms"),
        });
        let behind = self.behind_ms.map(|by| match by {
            _ if by.abs() < 0.05 => "kept time".into(),
            _ if by > 0.0 => format!("{by:.1} ms behind"),
            _ => format!("{:.1} ms ahead", -by),
        });
        let mut lines = vec![
            ("Gaps", told(self.gaps.map(|n| n.to_string()))),
            (
                "Late calls",
                told(self.late.map(|late| match self.calls {
                    Some(calls) => format!("{late} of {calls}"),
                    None => late.to_string(),
                })),
            ),
            ("Sound's clock", told(behind)),
            ("Delay", told(delay)),
            (
                "Sample rate",
                told(self.rate.map(|rate| format!("{rate} Hz"))),
            ),
            ("Device's block", frames(self.period)),
            ("Engine's block", frames(self.block)),
            ("Audio thread", told(self.thread.clone())),
        ];
        if let Some(hidden) = self.hidden {
            lines.push((
                "Page hidden",
                match hidden {
                    0.0 => "never".into(),
                    seconds => format!("for {seconds:.0} s"),
                },
            ));
        }
        lines
    }

    /// The whole result as a text to copy.
    pub fn text(&self) -> String {
        let mut text = format!(
            "Sound check: {}\n{:.0} seconds on {}\n",
            self.sentence(),
            self.seconds,
            self.system
        );
        for (name, value) in self.lines() {
            // Writing to a string cannot fail.
            let _ = writeln!(text, "{:<16}{value}", format!("{name}:"));
        }
        text
    }
}

fn told(value: Option<String>) -> String {
    value.unwrap_or_else(|| "not measured".into())
}

fn gaps(count: Option<u64>) -> String {
    match count {
        Some(1) => "one gap".into(),
        count => format!("{} gaps", count.unwrap_or_default()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn steady() -> Measured {
        Measured {
            system: "a test".into(),
            seconds: 30.0,
            complete: true,
            rate: Some(48_000),
            block: Some(128),
            period: Some(480),
            calls: Some(3_000),
            late: Some(0),
            gaps: Some(0),
            behind_ms: Some(1.0),
            ..Measured::default()
        }
    }

    #[test]
    fn each_verdict_has_its_reason() {
        let with = |change: fn(&mut Measured)| {
            let mut measured = steady();
            change(&mut measured);
            measured.verdict()
        };
        assert_eq!(with(|_| {}), Verdict::Steady);
        assert_eq!(with(|m| m.complete = false), Verdict::Stopped);
        assert_eq!(with(|m| m.gaps = Some(1)), Verdict::Gaps);
        assert_eq!(with(|m| m.late = Some(1)), Verdict::Late);
        assert_eq!(with(|m| m.gaps = None), Verdict::NothingSeen);
        assert_eq!(with(|m| m.late = None), Verdict::NothingSeen);
        // Two periods of 480 frames are 20 ms.
        let behind = |by| Measured {
            gaps: None,
            behind_ms: Some(by),
            ..steady()
        };
        assert_eq!(behind(20.0).verdict(), Verdict::NothingSeen);
        assert_eq!(behind(20.1).verdict(), Verdict::Behind);
        // Where gaps are counted, the clock alone is no gap.
        assert_eq!(with(|m| m.behind_ms = Some(99.0)), Verdict::Steady);
    }

    #[test]
    fn what_is_not_known_is_said_so() {
        let text = Measured::default().text();
        assert_eq!(text.matches("not measured").count(), 8, "{text}");
        assert!(!text.contains("Page hidden"), "{text}");
    }

    #[test]
    fn a_part_of_the_delay_is_called_a_part() {
        let measured = Measured {
            delay_ms: Some(21.3),
            delay_without: Some("the device's own".into()),
            hidden: Some(0.0),
            ..steady()
        };
        let text = measured.text();
        assert!(
            text.contains("at least 21.3 ms, without the device's own"),
            "{text}"
        );
        assert!(text.contains("Page hidden:    never"), "{text}");
        assert!(text.contains("480 frames (10.0 ms)"), "{text}");
    }
}
