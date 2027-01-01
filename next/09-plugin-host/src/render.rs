//! The plug-in without a sound card: the notes in, the sound out, as fast as the plug-in can. Every block is waited for,
//! so the result does not depend on how busy the computer is.

use std::sync::Arc;
use std::time::{Duration, Instant};

use summoner::offline::{OfflineCancel, OfflineError, OfflinePass, OfflineSpec};
use summoner::supervisor::{DownReason, SlotState};
use summoner_rt::render::{RenderBlock, RenderError};
use summoner_rt::rt::{Tempo, Transport};

use crate::host::Setup;
use crate::phrase::Cue;
use crate::player::Plucks;
use crate::trouble::Trouble;

/// The most frames of one block.
pub const BLOCK: u32 = 512;

/// What a plug-in played.
#[derive(Clone, Debug)]
pub struct Rendered {
    /// The left channel.
    pub left: Vec<f32>,
    /// The right channel.
    pub right: Vec<f32>,
    /// How long the plug-in took for a block of [`BLOCK`] frames, on average.
    pub block_time: Duration,
    /// Samples that were no numbers. They are zero here.
    pub not_numbers: u64,
}

/// The notes through the plug-in: `frames` frames, left and right. An effect gets the plucked sound. With `sound`, the
/// plug-in gets that saved sound first.
pub fn render(
    setup: &Setup,
    effect: bool,
    cues: &[Cue],
    frames: usize,
    sound: Option<Arc<[u8]>>,
) -> Result<Rendered, Trouble> {
    let mut spec = OfflineSpec::new(vec![setup.plugin.clone()], frames);
    spec.finish_within = Duration::from_secs(120);
    spec.block_frames = BLOCK;
    // A block is about ten milliseconds of sound. A plug-in that needs five seconds for it hangs.
    spec.render.block_budget = Duration::from_secs(5);
    spec.states = sound.map(|s| SlotState::new(0, 1, s)).into_iter().collect();
    let block_frames = spec.block_frames as usize;
    let mut pass =
        OfflinePass::prepare(setup.config(), spec, &OfflineCancel::new()).map_err(trouble)?;
    let (mut plucks, mut input) = (Plucks::default(), vec![0.0; block_frames]);
    let mut cues = cues;
    let mut playing = Duration::ZERO;
    while pass.rendered() < frames {
        let at = pass.rendered();
        let n = block_frames.min(frames - at);
        let due = cues.partition_point(|c| (c.wait as usize) < at + n);
        let midi: Vec<_> = cues[..due]
            .iter()
            .map(|c| (c.wait - at as u32, c.bytes))
            .collect();
        cues = &cues[due..];
        if effect {
            let events = midi.iter().map(|(at, bytes)| (*at as usize, *bytes));
            plucks.play(&mut input[..n], setup.rate, events);
        }
        let transport = Transport::at(at as u64, 0, f64::from(setup.rate), Tempo::default(), true);
        let input = &input[..n];
        let begun = Instant::now();
        pass.render_block(&RenderBlock::new(
            n,
            [input, input],
            &midi,
            &[],
            transport,
            false,
        ))
        .map_err(trouble)?;
        playing += begun.elapsed();
    }
    let sound = pass.finish().map_err(trouble)?;
    Ok(Rendered {
        block_time: playing.mul_f64(f64::from(BLOCK) / frames as f64),
        left: sound.left,
        right: sound.right,
        not_numbers: sound.non_finite,
    })
}

fn trouble(error: OfflineError) -> Trouble {
    match error {
        OfflineError::HostLost(DownReason::Crash) => Trouble::Crashed,
        OfflineError::HostLost(DownReason::Wedge | DownReason::Stall)
        | OfflineError::NotReady { .. }
        | OfflineError::TooSlow { .. }
        | OfflineError::Block(RenderError::TimedOut { .. }) => Trouble::Hung,
        other => Trouble::Other(other.to_string()),
    }
}
