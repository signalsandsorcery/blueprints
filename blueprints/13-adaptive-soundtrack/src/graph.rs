//! The mixer as a graph.
//!
//! ```text
//!  layers of a place ─┐
//!                     ├─► air of that place ─┐
//!  bridge to it ──────┘                      ├─► out ─► device
//!                         the other places ──┘
//! ```
//!
//! `leyline-audio-graph` runs the parts in the right order. It also knows that the way out makes everything late by five
//! milliseconds: a cue that should be **heard** on a frame reaches its layer that much earlier. The app never counts
//! with it.

use leyline::{
    Config, Description, Env, EventPorts, Incoming, Node, NodeId, ParamIndex, Ports, Process,
};

use crate::mix::{Air, AirPlan, Cue, Layer, LayerPlan, Out, Turn};
use crate::plan::{self, Plan};
use crate::song::{MOST_LAYERS, MOST_PLACES};

/// A node of the graph.
pub enum Part {
    /// Plays one sound.
    Layer(LayerPlan),
    /// The filter and the echo of a place.
    Air(AirPlan),
    /// The way out, and by how many frames it is late.
    Out(u32),
}

/// What a node keeps between two blocks.
#[allow(clippy::large_enum_variant)]
pub enum Memory {
    /// Of a layer.
    Layer(Layer),
    /// Of a place's air.
    Air(Air),
    /// Of the way out.
    Out(Out),
}

impl Node for Part {
    type State = Memory;
    type Event = Cue;

    fn ports(&self) -> Ports<'_> {
        match self {
            Part::Layer(_) => Ports::new(&[], &[2]),
            _ => Ports::new(&[2], &[2]),
        }
    }

    fn event_ports(&self) -> EventPorts {
        match self {
            Part::Layer(_) => EventPorts::new(1, 0),
            _ => EventPorts::NONE,
        }
    }

    fn latency(&self) -> u32 {
        match self {
            Part::Out(late) => *late,
            _ => 0,
        }
    }

    fn param_count(&self) -> u16 {
        match self {
            Part::Out(_) => 0,
            _ => 1,
        }
    }

    fn param_default(&self, _: ParamIndex) -> f64 {
        match self {
            Part::Layer(plan) => f64::from(plan.gain),
            _ => 0.0,
        }
    }

    // A new song is a new set of nodes: nothing of the old one is kept.
    fn compatible_with(&self, _: &Self) -> bool {
        false
    }

    fn make_state(&self, env: &Env) -> Memory {
        match self {
            Part::Layer(plan) => Memory::Layer(Layer::new(env.sample_rate, plan)),
            Part::Air(plan) => Memory::Air(Air::new(env.sample_rate, plan)),
            Part::Out(_) => Memory::Out(Out::new(env.sample_rate)),
        }
    }

    fn process(&self, memory: &mut Memory, cx: &mut Process<'_, Cue>) {
        if let (Part::Layer(plan), Memory::Layer(layer)) = (self, &mut *memory) {
            for event in cx.events_in().port(0) {
                if let Incoming::Event(cue) = event.kind {
                    layer.cue(plan, cue, event.frame as usize);
                }
            }
        }
        for event in cx.param_events() {
            let turn = Turn {
                frame: event.frame as usize,
                to: event.change.target() as f32,
                over: event.change.frames(),
            };
            match memory {
                Memory::Layer(layer) => layer.gain.turn(turn),
                Memory::Air(air) => air.open.turn(turn),
                Memory::Out(_) => {}
            }
        }
        let (inputs, mut outputs) = cx.split();
        let mut port = outputs.port(0);
        let mut sides = port.iter_mut();
        let (Some(left), Some(right)) = (sides.next(), sides.next()) else {
            return;
        };
        if !matches!(self, Part::Layer(_)) {
            let input = inputs.port(0);
            left.copy_from_slice(input.channel(0));
            right.copy_from_slice(input.channel(1));
        }
        match memory {
            Memory::Layer(layer) => layer.play(left, right),
            Memory::Air(air) => air.pass(left, right),
            Memory::Out(out) => out.pass(left, right),
        }
    }
}

/// The graph of a song.
pub fn describe(plan: Plan, late: u32) -> Description<Part> {
    let id = |node: u32| NodeId(u128::from(node));
    let mut graph = Description::new();
    graph.add(id(plan::OUT), Part::Out(late));
    graph.connect_output(id(plan::OUT).port(0), 0);
    for (place, air) in plan.airs.into_iter().enumerate() {
        let node = id(plan::air(place));
        graph.add(node, Part::Air(air));
        graph.connect(node.port(0), id(plan::OUT).port(0));
    }
    for voice in plan.voices {
        let node = id(voice.node);
        graph.add(node, Part::Layer(voice.plan));
        graph.connect(node.port(0), id(plan::air(voice.place)).port(0));
        graph.connect_sends(node.port(0));
    }
    graph
}

/// Both halves of the graph engine, with room for the largest song this app plays and not much more.
pub fn new(
    rate: u32,
    block: u32,
) -> Result<(leyline::Control<Part>, leyline::Audio<Part>), String> {
    let nodes = (MOST_PLACES * (MOST_LAYERS + MOST_PLACES + 1) + 1) as u32;
    let mut config = Config::new(rate, block);
    config.input_channels = 0;
    config.max_nodes = nodes;
    config.max_connections = 2 * nodes;
    config.max_fading_nodes = nodes;
    config.max_fading_connections = 2 * nodes;
    config.max_delay_lines = 4 * nodes;
    config.max_event_connections = nodes;
    config.max_events_per_input = 64;
    config.timed_send_capacity = 1_024;
    leyline::new(config).map_err(|e| e.to_string())
}
