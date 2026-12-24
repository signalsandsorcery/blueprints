//! The same mixer without a graph: every part is called by hand, in a fixed order.
//!
//! It is here for two reasons. The self-test holds the graph's sound against it. And it shows what the graph takes off
//! your hands: this file has to know the order, the sums, and by how much the way out is late.

use runecraft_core::handoff::{Consumer, Producer, ring};

use crate::mix::{Air, Cue, Layer, Out, Turn};
use crate::plan::{self, Plan};

/// Orders that can wait on their way, and at the audio side for their frame.
const ORDERS: usize = 512;

/// What a node is told.
#[derive(Clone, Copy, Debug)]
pub enum What {
    /// A layer or a bridge gets a cue.
    Cue(Cue),
    /// A dial goes to this value in so many frames.
    Turn(f32, u32),
}

enum Order {
    /// Use this mixer.
    Load(Box<Desk>),
    /// Something that is to be heard on frame `at`.
    Do { node: u32, at: u64, what: What },
}

/// Everything that makes sound.
struct Desk {
    layers: Vec<(plan::Voice, Layer)>,
    airs: Vec<Air>,
    out: Out,
    /// Room for one place and for all.
    one: [Vec<f32>; 2],
    layer: [Vec<f32>; 2],
}

/// The control side.
pub struct Control {
    rate: u32,
    block: usize,
    orders: Producer<Order>,
}

/// The audio side.
pub struct Audio {
    orders: Consumer<Order>,
    waiting: Vec<(u32, u64, What)>,
    desk: Option<Box<Desk>>,
    frame: u64,
}

/// Both sides, for blocks of up to `block` frames.
pub fn new(rate: u32, block: usize) -> (Control, Audio) {
    let (producer, consumer) = ring(ORDERS);
    let control = Control {
        rate,
        block,
        orders: producer,
    };
    let audio = Audio {
        orders: consumer,
        waiting: Vec::with_capacity(ORDERS),
        desk: None,
        frame: 0,
    };
    (control, audio)
}

impl Control {
    /// Build the mixer for a song. One song for each engine: a second one would free the first on the audio thread.
    pub fn load(&mut self, plan: Plan) -> bool {
        let room = || [vec![0.0; self.block], vec![0.0; self.block]];
        let make = |voice: plan::Voice| {
            let layer = Layer::new(self.rate, &voice.plan);
            (voice, layer)
        };
        let desk = Desk {
            layers: plan.voices.into_iter().map(make).collect(),
            airs: plan.airs.iter().map(|a| Air::new(self.rate, a)).collect(),
            out: Out::new(self.rate),
            one: room(),
            layer: room(),
        };
        self.orders.push(Order::Load(Box::new(desk))).is_ok()
    }

    /// Tell a node something that is to be heard on frame `at`.
    pub fn tell(&mut self, node: u32, at: u64, what: What) -> bool {
        self.orders.push(Order::Do { node, at, what }).is_ok()
    }
}

impl Audio {
    /// Frames rendered so far.
    pub fn frame(&self) -> u64 {
        self.frame
    }

    /// Render the next frames, at most one block.
    pub fn process(&mut self, left: &mut [f32], right: &mut [f32]) {
        left.fill(0.0);
        right.fill(0.0);
        while self.waiting.len() < ORDERS
            && let Some(order) = self.orders.pop()
        {
            match order {
                Order::Load(desk) => self.desk = Some(desk),
                Order::Do { node, at, what } => self.waiting.push((node, at, what)),
            }
        }
        let from = self.frame;
        let frames = left.len();
        self.frame += frames as u64;
        let Some(desk) = &mut self.desk else { return };

        // What is to be heard on a frame has to happen earlier, by as much as the way out is late.
        let end = self.frame + desk.out.latency() as u64;
        let start = from + desk.out.latency() as u64;
        self.waiting.retain(|(node, at, what)| {
            if *at < end {
                desk.tell(*node, at.saturating_sub(start) as usize, *what);
            }
            *at >= end
        });

        for (place, air) in desk.airs.iter_mut().enumerate() {
            let [l, r] = desk.one.each_mut().map(|side| &mut side[..frames]);
            l.fill(0.0);
            r.fill(0.0);
            for (_, layer) in desk.layers.iter_mut().filter(|(v, _)| v.place == place) {
                let [a, b] = desk.layer.each_mut().map(|side| &mut side[..frames]);
                layer.play(a, b);
                add(l, a);
                add(r, b);
            }
            air.pass(l, r);
            add(left, l);
            add(right, r);
        }
        desk.out.pass(left, right);
    }
}

fn add(to: &mut [f32], from: &[f32]) {
    for (x, y) in to.iter_mut().zip(from) {
        *x += y;
    }
}

impl Desk {
    fn tell(&mut self, node: u32, frame: usize, what: What) {
        let voice = self.layers.iter_mut().find(|(v, _)| v.node == node);
        match (what, voice) {
            (What::Cue(cue), Some((voice, layer))) => layer.cue(&voice.plan, cue, frame),
            (What::Turn(to, over), Some((_, layer))) => layer.gain.turn(Turn { frame, to, over }),
            (What::Turn(to, over), None) => {
                let mut airs = self.airs.iter_mut().enumerate();
                if let Some((_, air)) = airs.find(|(at, _)| plan::air(*at) == node) {
                    air.open.turn(Turn { frame, to, over });
                }
            }
            (What::Cue(_), None) => {}
        }
    }
}
