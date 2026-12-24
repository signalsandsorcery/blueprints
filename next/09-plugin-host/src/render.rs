//! The plug-in without a sound card: the notes in, the sound out, as fast as the plug-in can. Every block is waited for,
//! so the result does not depend on how busy the computer is.

use std::sync::Arc;
use std::time::Duration;

use summoner::offline::{OfflineCancel, OfflinePass, OfflineSpec};
use summoner::supervisor::SlotState;
use summoner_rt::render::RenderBlock;
use summoner_rt::rt::{Tempo, Transport};

use crate::host::Setup;
use crate::phrase::Cue;
use crate::player::Plucks;

/// The notes through the plug-in: `frames` frames, left and right. An effect gets the plucked sound. With `sound`, the
/// plug-in gets that saved sound first.
pub fn render(
    setup: &Setup,
    effect: bool,
    cues: &[Cue],
    frames: usize,
    sound: Option<Arc<[u8]>>,
) -> Result<[Vec<f32>; 2], String> {
    let words = |e| format!("The plug-in gave no sound: {e}.");
    let mut spec = OfflineSpec::new(vec![setup.plugin.clone()], frames);
    spec.finish_within = Duration::from_secs(120);
    spec.states = sound.map(|s| SlotState::new(0, 1, s)).into_iter().collect();
    let block_frames = spec.block_frames as usize;
    let mut pass =
        OfflinePass::prepare(setup.config(), spec, &OfflineCancel::new()).map_err(words)?;
    let (mut plucks, mut input) = (Plucks::default(), vec![0.0; block_frames]);
    let mut cues = cues;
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
        pass.render_block(&RenderBlock::new(
            n,
            [input, input],
            &midi,
            &[],
            transport,
            false,
        ))
        .map_err(words)?;
    }
    let sound = pass.finish().map_err(words)?;
    Ok([sound.left, sound.right])
}
