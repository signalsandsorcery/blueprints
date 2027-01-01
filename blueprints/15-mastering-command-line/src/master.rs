//! Measuring a song, and bringing it to a target.
//!
//! The chain is a gain and a limiter. How loud a limited song comes out cannot be worked out beforehand, so the song is run
//! through and measured, the two settings are corrected, and so on until both numbers are right.

use cantrips::gain::{db_to_gain, gain_to_db};
use cantrips::limiter::{Limiter, LimiterConfig};
use cantrips::meter::{LoudnessMeter, TruePeakMeter};

use crate::sound::Sound;
use crate::target::Target;

/// Frames in one block.
pub const BLOCK: usize = 1_024;
/// The limiter sees a peak this long before it comes.
const LOOK_AHEAD_MS: f32 = 5.0;
/// After a peak the gain takes this long to come back by 10 dB.
const RELEASE_MS: f32 = 200.0;
/// A song counts as brought to its target when it is this near, in LU.
pub const NEAR: f32 = 0.05;
/// More rounds than any song in the self-test needs, five times over.
const ROUNDS: usize = 40;

/// What the meters say about a song.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Measure {
    /// Integrated loudness in LUFS. Negative infinity for a song that is too short or too quiet to measure.
    pub loudness: f32,
    /// Loudness range in LU: how far the quiet and the loud parts are apart.
    pub range: f32,
    /// True peak in dBTP.
    pub peak: f32,
    /// The most the limiter turned down, in dB.
    pub limited: f32,
}

/// The settings of the chain.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Chain {
    /// The gain before the limiter, in dB.
    pub gain: f32,
    /// The limiter's ceiling in dBFS. No limiter at all if `None`.
    pub ceiling: Option<f32>,
}

/// Why a song is not at the loudness that was asked for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Held {
    /// It is.
    No,
    /// The limiter would have had to turn down further than allowed.
    ByLimiter,
    /// It is shorter than 0.4 s or quieter than −70 LUFS, so it has no loudness. It is left as it is.
    TooShortOrQuiet,
}

/// A song brought to its target.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Mastered {
    /// The song as it came.
    pub before: Measure,
    /// The song as it goes.
    pub after: Measure,
    /// What does it.
    pub chain: Chain,
    /// Whether something held it back.
    pub held: Held,
    /// How often the song was run through.
    pub rounds: usize,
}

/// Run a song through the chain. Each block that comes out goes to `sink`, and all of them are measured.
///
/// The limiter gives everything a little late. That is taken out again, so frame n is still frame n.
pub fn run(
    sound: &Sound,
    chain: Chain,
    mut sink: impl FnMut(&[&[f32]]) -> Result<(), String>,
) -> Result<Measure, String> {
    let count = sound.channels.len();
    let mut loudness = LoudnessMeter::new(sound.rate, count).map_err(|e| e.to_string())?;
    let mut peaks = TruePeakMeter::new(sound.rate, count).map_err(|e| e.to_string())?;
    let mut limiter = match chain.ceiling {
        None => None,
        Some(ceiling_db) => {
            let config = LimiterConfig {
                ceiling_db,
                release_ms: RELEASE_MS,
                look_ahead_ms: LOOK_AHEAD_MS,
                ..LimiterConfig::SAFETY
            };
            Some(Limiter::new(sound.rate, count, config).map_err(|e| e.to_string())?)
        }
    };
    let late = limiter.as_ref().map_or(0, Limiter::latency_frames);
    let gain = db_to_gain(chain.gain);
    let mut limited = 0.0f32;
    let mut block = vec![vec![0.0f32; BLOCK]; count];

    // Silence follows the song until the limiter has given all of it.
    let all = sound.frames() + late;
    for from in (0..all).step_by(BLOCK) {
        let frames = BLOCK.min(all - from);
        for (out, song) in block.iter_mut().zip(&sound.channels) {
            let there = &song[from.min(song.len())..(from + frames).min(song.len())];
            out[..there.len()].copy_from_slice(there);
            out[there.len()..].fill(0.0);
            // At 0 dB the samples stay as they are, bit for bit.
            if chain.gain != 0.0 {
                out.iter_mut().for_each(|x| *x *= gain);
            }
        }
        if let Some(limiter) = &mut limiter {
            let mut channels: Vec<&mut [f32]> =
                block.iter_mut().map(|c| &mut c[..frames]).collect();
            limiter.process(&mut channels).map_err(|e| e.to_string())?;
            limited = limited.max(limiter.gain_reduction_db());
        }
        let ready: Vec<&[f32]> = block
            .iter()
            .map(|c| &c[late.saturating_sub(from).min(frames)..frames])
            .collect();
        loudness.process(&ready).map_err(|e| e.to_string())?;
        peaks.process(&ready).map_err(|e| e.to_string())?;
        sink(&ready)?;
    }
    // The meter sees a peak between two samples this many frames late.
    let silence = [0.0; TruePeakMeter::LATENCY_FRAMES];
    peaks
        .process(&vec![&silence[..]; count])
        .map_err(|e| e.to_string())?;
    Ok(Measure {
        loudness: loudness.integrated_lufs(),
        range: loudness.range_lu(),
        peak: (0..count).fold(f32::NEG_INFINITY, |most, c| most.max(peaks.max_peak_db(c))),
        limited,
    })
}

/// Measure a song as it is.
pub fn measure(sound: &Sound) -> Result<Measure, String> {
    let as_it_is = Chain {
        gain: 0.0,
        ceiling: None,
    };
    run(sound, as_it_is, |_| Ok(()))
}

/// The most gain a song can get if the limiter may turn down its largest sample, `largest`, by `most_limited` dB.
fn most_gain(largest: f32, ceiling: f32, most_limited: f32) -> f32 {
    ceiling + most_limited - gain_to_db(largest)
}

/// Find the chain that brings a song to the target. `before` is what [`measure`] said.
pub fn master(
    sound: &Sound,
    before: Measure,
    target: Target,
    most_limited: f32,
) -> Result<Mastered, String> {
    if !before.loudness.is_finite() {
        return Ok(Mastered {
            before,
            after: before,
            chain: Chain {
                gain: 0.0,
                ceiling: None,
            },
            held: Held::TooShortOrQuiet,
            rounds: 0,
        });
    }
    let largest = sound.peak();
    let mut ceiling = target.peak;
    let mut gain = target.loudness - before.loudness;
    for rounds in 1..=ROUNDS {
        let most = most_gain(largest, ceiling, most_limited);
        let held = gain >= most;
        gain = gain.min(most);
        let chain = Chain {
            gain,
            ceiling: Some(ceiling),
        };
        let after = run(sound, chain, |_| Ok(()))?;
        // The limiter holds the samples under the ceiling. The wave between them can go a little higher.
        let over = after.peak - target.peak;
        if over > 0.0 {
            ceiling -= over + 0.01;
            continue;
        }
        let missing = target.loudness - after.loudness;
        if missing.abs() <= NEAR || (held && missing > 0.0) {
            return Ok(Mastered {
                before,
                after,
                chain,
                held: if missing > NEAR {
                    Held::ByLimiter
                } else {
                    Held::No
                },
                rounds,
            });
        }
        gain += missing;
    }
    Err("no setting found that meets both numbers".into())
}

/// The targets of songs that belong together: the loudest one gets `target`, and the others stay as much quieter as they
/// were.
///
/// If the limiter holds one of them back, all are held back by as much. `songs` are what [`measure`] says about each, and
/// its [`Sound::peak`].
pub fn together(songs: &[(Measure, f32)], target: Target, most_limited: f32) -> Vec<Target> {
    let loudest = songs.iter().map(|(before, _)| before.loudness);
    let mut gain = target.loudness - loudest.fold(f32::NEG_INFINITY, f32::max);
    for (before, largest) in songs {
        if before.loudness.is_finite() {
            gain = gain.min(most_gain(*largest, target.peak, most_limited));
        }
    }
    songs
        .iter()
        .map(|(before, _)| Target {
            loudness: before.loudness + gain,
            ..target
        })
        .collect()
}
