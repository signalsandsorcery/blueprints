//! The board as a graph: each pedal is a node, and the cables are its connections.
//!
//! ```text
//!  sound ──► Squeeze ──► Drive ──► Tone ──► Echo ──► way out ──► device
//! ```
//!
//! `leyline-audio-graph` runs the pedals in the order of the cables and keeps what each one has heard, however often the
//! cables change. New cables fade in and old ones fade out.
//!
//! **Why a pedal is lifted first.** While they fade, the old cables and the new ones are there together. If the echo goes
//! from behind the drive to before it, that would be a circle: drive to echo and echo to drive. A graph cannot run a
//! circle, so `leyline` cuts the old cable, with no fade. [`next`] avoids this as a hand would: it lifts the pedal off the
//! board, and puts it down in its new place once the cables have faded. In each of the two steps all cables point the same
//! way.

use cantrips::limiter::{Limiter, LimiterConfig};
use leyline::{Config, Description, Env, Node, NodeId, ParamIndex, Ports, Process};

use crate::pedal::{KNOBS, Kind, Pedal, Settings};

/// The node every sound leaves by.
const OUT: NodeId = NodeId(100);

/// The node of a pedal.
pub fn node(kind: Kind) -> NodeId {
    NodeId(kind as u128)
}

/// A node of the graph.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Part {
    /// A pedal, and how it is set at first.
    Pedal(Kind, Settings),
    /// The way out, which keeps the sound below full level.
    Out,
}

/// What a node keeps from block to block.
#[expect(missing_debug_implementations, reason = "a limiter has none")]
pub enum Memory {
    /// Of a pedal.
    Pedal(Box<Pedal>),
    /// Of the way out.
    Out(Box<Limiter>),
}

impl Node for Part {
    type State = Memory;
    type Event = ();

    fn ports(&self) -> Ports<'_> {
        Ports::new(&[2], &[2])
    }

    fn param_count(&self) -> u16 {
        match self {
            Part::Pedal(..) => KNOBS as u16 + 1,
            Part::Out => 0,
        }
    }

    fn param_default(&self, index: ParamIndex) -> f64 {
        match self {
            Part::Pedal(_, settings) => settings
                .get(usize::from(index))
                .copied()
                .unwrap_or(0.0)
                .into(),
            Part::Out => 0.0,
        }
    }

    // A pedal stays the same pedal wherever it stands.
    fn compatible_with(&self, older: &Self) -> bool {
        match (self, older) {
            (Part::Pedal(kind, _), Part::Pedal(old, _)) => kind == old,
            (Part::Out, Part::Out) => true,
            _ => false,
        }
    }

    fn make_state(&self, env: &Env) -> Memory {
        match self {
            Part::Pedal(kind, settings) => Memory::Pedal(Box::new(Pedal::new(
                *kind,
                settings,
                env.sample_rate,
                env.max_block as usize,
            ))),
            Part::Out => Memory::Out(Box::new(
                Limiter::new(env.sample_rate, 2, LimiterConfig::SAFETY).expect("a valid rate"),
            )),
        }
    }

    fn process(&self, memory: &mut Memory, cx: &mut Process<'_>) {
        // The knobs as this run begins, and then what is turned in it: a pedal glides, so the frame does not matter.
        let mut settings = [0.0; KNOBS + 1];
        for (value, param) in settings.iter_mut().zip(cx.params()) {
            *value = *param as f32;
        }
        for event in cx.param_events() {
            if let Some(value) = settings.get_mut(usize::from(event.index)) {
                *value = event.change.target() as f32;
            }
        }
        let (inputs, mut outputs) = cx.split();
        let input = inputs.port(0);
        let mut port = outputs.port(0);
        let mut sides = port.iter_mut();
        let (Some(left), Some(right)) = (sides.next(), sides.next()) else {
            return;
        };
        left.copy_from_slice(input.channel(0));
        right.copy_from_slice(input.channel(1));
        match memory {
            Memory::Pedal(pedal) => {
                pedal.set(&settings);
                pedal.pass(left, right);
            }
            Memory::Out(limiter) => {
                // On an error the limiter has silenced the buffers, which is the safe output.
                let _ = limiter.process(&mut [left, right]);
            }
        }
    }
}

/// The graph for the pedals on the board, in this order. A pedal that is not on it stays in the graph without a cable, so
/// that it keeps what it has heard.
pub fn describe(order: &[Kind], settings: &[Settings; 4]) -> Description<Part> {
    let mut graph = Description::new();
    for (kind, settings) in Kind::ALL.into_iter().zip(settings) {
        graph.add(node(kind), Part::Pedal(kind, *settings));
    }
    graph.add(OUT, Part::Out);
    let mut from: Option<NodeId> = None;
    for to in order.iter().map(|kind| node(*kind)).chain([OUT]) {
        match from {
            None => graph.connect_input(0, to.port(0)),
            Some(from) => graph.connect(from.port(0), to.port(0)),
        };
        from = Some(to);
    }
    graph.connect_output(OUT.port(0), 0);
    graph
}

/// Both halves of the graph engine, with room for this board and not much more.
pub fn new(
    rate: u32,
    block: u32,
) -> Result<(leyline::Control<Part>, leyline::Audio<Part>), String> {
    let mut config = Config::new(rate, block);
    config.fade_frames = rate / 100;
    config.max_nodes = 16;
    config.max_connections = 64;
    config.max_fading_nodes = 16;
    config.max_fading_connections = 64;
    config.max_delay_lines = 16;
    config.timed_send_capacity = 1_024;
    leyline::new(config).map_err(|e| e.to_string())
}

/// The next step from the board as it stands to the one that is wanted: first without the pedals that are in the way, and
/// then the wanted one.
pub fn next(now: &[Kind], wanted: &[Kind]) -> Vec<Kind> {
    let stays = |mask: u32| -> Vec<Kind> {
        let kept = now.iter().enumerate().filter(|(n, _)| mask >> n & 1 == 1);
        kept.map(|(_, kind)| *kind).collect()
    };
    // The most pedals that are in the same order on both. There are at most sixteen choices.
    let fits = |some: &Vec<Kind>| {
        let mut places = wanted.iter();
        some.iter().all(|kind| places.any(|w| w == kind))
    };
    let kept = (0..1 << now.len())
        .map(stays)
        .filter(fits)
        .max_by_key(Vec::len);
    match kept {
        Some(kept) if kept.len() < now.len() => kept,
        _ => wanted.to_vec(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use Kind::{Drive, Echo, Squeeze, Tone};

    #[test]
    fn a_pedal_is_lifted_before_it_is_put_down() {
        let all = Kind::ALL;
        // One goes from the end to the beginning: only that one is lifted.
        let wanted = [Echo, Squeeze, Drive, Tone];
        assert_eq!(next(&all, &wanted), [Squeeze, Drive, Tone]);
        assert_eq!(next(&[Squeeze, Drive, Tone], &wanted), wanted);
        // Taking one off, or putting one on, is a single step.
        assert_eq!(next(&all, &[Squeeze, Tone]), [Squeeze, Tone]);
        assert_eq!(next(&[], &all), all);
        assert!(next(&all, &[]).is_empty());
        // Turned round, one can stay.
        assert_eq!(next(&all, &[Echo, Tone, Drive, Squeeze]).len(), 1);
        assert_eq!(next(&all, &all), all);
    }
}
