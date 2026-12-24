//! Tap along: the offset, found by a hand.
//!
//! [`crate::hand`] finds the frame that was heard at the moment a press is stamped with. Two things it cannot know:
//! how long the keyboard and its driver took to stamp it, and a wait that the output does not report, as some
//! wireless headphones have. Both make every note lie late by the same amount. So the player taps along to the beat,
//! and the app looks how far after the beat it finds the taps. The middle one of [`TAPS`] taps is the offset.
//!
//! It measures the hand and the machine together and cannot tell them apart. A person who taps along to a click is
//! not on it either: typically some tens of milliseconds early (B. H. Repp, "Sensorimotor synchronization: A review
//! of the tapping literature", Psychonomic Bulletin & Review 12(6), 2005, pages 969 to 992,
//! <https://doi.org/10.3758/BF03206433>). So an offset found this way puts the notes where this player means them,
//! which is not the machine's wait alone.

use orrery_time::PPQ;

use crate::phrase::Ticks;

/// How many taps make an answer.
pub const TAPS: usize = 8;
/// How far the taps of the middle half may lie apart, in milliseconds. Wider than this, and they say nothing.
pub const EVEN_MS: f64 = 60.0;

/// How far a tick lies after the nearest beat, in milliseconds at a tempo. Before the beat it is less than nothing.
pub fn after_the_beat(tick: Ticks, tempo: u32) -> f64 {
    let beat = (tick + PPQ / 2).div_euclid(PPQ) * PPQ;
    (tick - beat) as f64 * 60_000.0 / (PPQ as f64 * f64::from(tempo.max(1)))
}

/// What the taps say: how many milliseconds after the beat they lie, as the middle of them. `Err` says why they say
/// nothing: too few, or too uneven.
pub fn offset(taps_ms: &[f64]) -> Result<f64, String> {
    if taps_ms.len() < TAPS || taps_ms.iter().any(|tap| !tap.is_finite()) {
        return Err(format!("{TAPS} taps are needed"));
    }
    let mut sorted = taps_ms.to_vec();
    sorted.sort_by(f64::total_cmp);
    let n = sorted.len();
    // The middle half, so that one tap that went wrong does not count.
    let spread = sorted[n - 1 - n / 4] - sorted[n / 4];
    if spread > EVEN_MS {
        return Err(format!(
            "the taps lie {spread:.0} ms apart, which is too uneven to go by"
        ));
    }
    Ok((sorted[(n - 1) / 2] + sorted[n / 2]) / 2.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_tick_after_and_before_a_beat() {
        // At 120 beats a minute a beat is 500 ms.
        assert_eq!(after_the_beat(0, 120), 0.0);
        assert_eq!(after_the_beat(PPQ / 10, 120), 50.0);
        assert_eq!(after_the_beat(3 * PPQ - PPQ / 10, 120), -50.0);
        // The round's last tick is just before the first beat of the next round.
        assert!(after_the_beat(16 * PPQ - 1, 120) < 0.0);
        // At half the tempo the same ticks are twice the time.
        assert_eq!(after_the_beat(PPQ / 10, 60), 100.0);
        // Half way between two beats belongs to the later one.
        assert_eq!(after_the_beat(PPQ / 2, 120), -250.0);
        assert!(after_the_beat(PPQ / 2 - 1, 120) > 249.0);
    }

    #[test]
    fn the_middle_of_the_taps_is_the_offset() {
        let taps = [31.0, 28.0, 35.0, 30.0, 26.0, 33.0, 29.0, 32.0];
        assert_eq!(offset(&taps), Ok(30.5));
        // One tap that went wrong does not move it far, and does not make them uneven.
        let one_wrong = [31.0, 28.0, 35.0, 30.0, 26.0, 33.0, 29.0, 240.0];
        assert_eq!(offset(&one_wrong), Ok(30.5));
        // Early taps give an offset below nothing.
        let early: Vec<f64> = taps.iter().map(|tap| tap - 50.0).collect();
        assert_eq!(offset(&early), Ok(-19.5));
    }

    #[test]
    fn taps_that_say_nothing_are_refused() {
        assert!(offset(&[30.0; TAPS - 1]).is_err());
        assert!(offset(&[]).is_err());
        let mut taps = [30.0; TAPS];
        taps[3] = f64::NAN;
        assert!(offset(&taps).is_err());
        // Half of them 100 ms from the others: no one answer.
        let uneven = [0.0, 100.0, 0.0, 100.0, 0.0, 100.0, 0.0, 100.0];
        assert!(offset(&uneven).unwrap_err().contains("uneven"));
        // Just even enough.
        let even = [0.0, 0.0, 0.0, 0.0, EVEN_MS, EVEN_MS, EVEN_MS, EVEN_MS];
        assert_eq!(offset(&even), Ok(EVEN_MS / 2.0));
    }
}
