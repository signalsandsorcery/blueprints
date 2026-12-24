//! The bay: a patch that sounds.
//!
//! ```text
//!  control (your thread)                                      audio (the device's callback)
//!  ─────────────────────                                      ─────────────────────────────
//!  a line, a mouse ──► Patch ── turn() ──► a description ───►  the graph ──► device
//!                                          of all of it        (fades what comes and goes)
//! ```
//!
//! [`Bay::patch`] is what you want to hear. Change it as you like: it is plain data, and it refuses what cannot be.
//! [`Bay::turn`] compares it with what the graph was told last, and tells the graph what is new. Cables and modules go
//! as a whole new description, which the graph works out on this side and takes over between two blocks. It fades a cable
//! in or out in 5 ms, and every module that stays goes on where it was. A knob alone goes as a parameter.

use std::sync::mpsc;

use aethergate::{Granted, Io, Offline, Process};
use leyline::{
    Change, CompileError, Config, ConnectOptions, Control, Description, NodeId, SendError, Time,
    When,
};

use crate::module::Part;
use crate::patch::{Id, MOST_CABLES, MOST_MODULES, Module, OUT, Patch, way};

/// The smallest and largest block the graph sizes itself for. A larger callback is rendered in pieces.
const MIN_BLOCK: u32 = 64;
const MAX_BLOCK: u32 = 8192;

/// The graph's control side, as the device hands it over when it is opened.
pub type Engine = Control<Part>;

/// From a module to a module.
type Cable = (Id, Id);

/// A patch and the graph that plays it. Use it from one thread at a time.
#[derive(Debug)]
pub struct Bay {
    /// What you want to hear. It is heard from the next [`turn`](Self::turn) on.
    pub patch: Patch,
    /// What the graph was told.
    told: Option<Patch>,
    /// Cables that were taken away and may still be fading, each with the frame on which its fade had surely begun.
    leaving: Vec<(Cable, Option<u64>)>,
    engine: Engine,
}

fn node(id: Id) -> NodeId {
    NodeId(id.0.into())
}

/// The whole patch in the graph's own terms. `fade` says whether its new cables fade in.
fn describe(patch: &Patch, fade: bool) -> Description<Part> {
    let options = ConnectOptions::new().with_fade(fade);
    let mut graph = Description::new();
    for module in patch.modules() {
        graph.add(node(module.id), Part(module.kind));
        for (knob, value) in (0..).zip(&module.values) {
            graph.set_initial_param(node(module.id), knob, *value);
        }
    }
    for (from, to) in patch.cables() {
        graph.connect_with(node(*from).port(0), node(*to).port(0), options);
    }
    graph.connect_output_with(node(OUT).port(0), 0, options);
    graph
}

impl Bay {
    /// A bay that plays `patch` on this engine. When a device is opened again, at another rate perhaps, it has a new
    /// engine: give the same patch to that one.
    pub fn new(engine: Engine, patch: Patch) -> Bay {
        Bay {
            patch,
            told: None,
            leaving: Vec::new(),
            engine,
        }
    }

    /// Tells the graph what has changed since the last turn. Call it after a change, and about 50 times a second.
    ///
    /// It gives false when a part has to wait. Either a new cable waits for an old one that still fades, because the two
    /// would be a circle, as when an order is turned round. Or everything waits, because so much is fading that there is
    /// no room for more. Nothing is lost then. The next turn sends it, in the state the patch has by then.
    pub fn turn(&mut self) -> Result<bool, String> {
        // What the audio side has finished with is freed here, on this side.
        self.engine.collect();
        let held = self.held();
        let mut next = self.patch.clone();
        for (from, to) in &held {
            next.disconnect(*from, *to).map_err(|e| e.to_string())?;
        }
        let same = |told: &Patch| {
            told.cables() == next.cables()
                && told
                    .modules()
                    .iter()
                    .map(|m| m.id)
                    .eq(next.modules().iter().map(|m| m.id))
        };
        if !self.told.as_ref().is_some_and(same) {
            // The first patch meets silence, so it needs no fade: each oscillator begins softly by itself.
            let graph = describe(&next, self.told.is_some());
            match self.engine.publish(graph, When::Asap).map_err(|e| e.error) {
                Ok(_) => {}
                Err(CompileError::FadeCapacity { .. } | CompileError::PlanPoolExhausted) => {
                    return Ok(false);
                }
                Err(error) => return Err(error.to_string()),
            }
            let gone = |cable: &&Cable| !next.cables().contains(cable);
            let before = self.told.iter().flat_map(Patch::cables);
            self.leaving.retain(|(cable, _)| gone(&cable));
            self.leaving
                .extend(before.filter(gone).map(|cable| (*cable, None)));
            // A new module has its knobs from the description. One that stayed has kept them as they were.
            let mut now = next;
            if let Some(told) = &self.told {
                now.with_knobs_of(told);
            }
            self.told = Some(now);
        }
        let Some(told) = &mut self.told else {
            return Ok(false);
        };
        for module in self.patch.modules() {
            for (knob, value) in module.values.iter().enumerate() {
                if told.get(module.id).map(|m| m.values[knob]) == Some(*value) {
                    continue;
                }
                let change = Change::Step(*value);
                match self
                    .engine
                    .set_param(node(module.id), knob as u16, change, Time::NowPlus(0))
                {
                    Ok(()) => told
                        .set(module.id, knob, *value)
                        .map_err(|e| e.to_string())?,
                    Err(SendError::QueueFull | SendError::RoomFull) => return Ok(false),
                    Err(error) => return Err(error.to_string()),
                }
            }
        }
        Ok(held.is_empty())
    }

    /// The new cables that wait for one that still fades.
    ///
    /// Turn an order round, from `a > b` to `b > a`, and for 5 ms the sound would go in a circle: the old cable fades
    /// while the new one is in already. The graph allows no circle, so it would cut the old cable with a click. The bay
    /// puts such a cable in when the old one has faded.
    fn held(&mut self) -> Vec<Cable> {
        // A fade begins when the audio side takes the change over, and lasts `fade_frames`.
        let (status, fade) = (
            self.engine.status(),
            u64::from(self.engine.config().fade_frames),
        );
        for (_, begun) in &mut self.leaving {
            if begun.is_none() && status.pending.is_none() {
                *begun = Some(status.frame);
            }
        }
        self.leaving
            .retain(|(_, begun)| begun.is_none_or(|frame| status.frame < frame + fade));

        let told = self.told.iter().flat_map(Patch::cables);
        let wanted = self.patch.cables();
        // What sounds for the next 5 ms: every cable that is in or fades, and the new ones that are let in.
        let mut sounding: Vec<Cable> = told
            .copied()
            .chain(self.leaving.iter().map(|l| l.0))
            .collect();
        let mut held = Vec::new();
        for &(from, to) in wanted {
            if sounding.contains(&(from, to)) {
                continue;
            }
            if way(&sounding, to, from).is_some() {
                held.push((from, to));
            } else {
                sounding.push((from, to));
            }
        }
        held
    }
}

impl Patch {
    /// Sets every module that `other` has too to the knobs it has there.
    fn with_knobs_of(&mut self, other: &Patch) {
        for Module { id, values, .. } in other.modules() {
            for (knob, value) in values.iter().enumerate() {
                // A module that is gone has no knobs to set.
                let _ = self.set(*id, knob, *value);
            }
        }
    }
}

/// The audio side: everything the callback touches.
struct Audio {
    graph: leyline::Audio<Part>,
    left: Vec<f32>,
    right: Vec<f32>,
}

impl Audio {
    /// Render one block of at most `left.len()` frames into `out` (interleaved, `channels` wide).
    fn block(&mut self, out: &mut [f32], channels: usize) {
        let frames = (out.len() / channels).min(self.left.len());
        let (l, r) = (&mut self.left[..frames], &mut self.right[..frames]);
        self.graph
            .process(leyline::Io::new(frames, &[], &mut [&mut *l, &mut *r]));
        for (i, frame) in out.chunks_exact_mut(channels).enumerate() {
            match frame {
                [one] => *one = 0.5 * (l[i] + r[i]),
                [a, b, rest @ ..] => {
                    (*a, *b) = (l[i], r[i]);
                    rest.fill(0.0);
                }
                [] => {}
            }
        }
    }
}

/// The [`Process`] given to the device. It builds the engine when the grant is known.
struct Deferred {
    ready: mpsc::Sender<Result<Engine, String>>,
    audio: Option<Audio>,
}

impl Process for Deferred {
    fn prepare(&mut self, granted: &Granted) {
        // The opening thread, not the audio thread: allocating is fine here.
        let built = build(granted.rate, granted.max_frames_per_call);
        let engine = built.map(|(engine, audio)| {
            self.audio = Some(audio);
            engine
        });
        let _ = self.ready.send(engine);
    }

    fn process(&mut self, io: &mut Io<'_>) {
        let channels = io.channels.max(1);
        let Some(audio) = self.audio.as_mut() else {
            io.output.fill(0.0);
            return;
        };
        // A callback larger than the size the device promised is rendered in pieces.
        let most = audio.left.len() * channels;
        for piece in io.output.chunks_mut(most) {
            audio.block(piece, channels);
        }
    }
}

/// A process to open a device with, and the channel an [`Engine`] arrives on each time the device has granted a rate.
pub fn deferred() -> (Box<dyn Process>, mpsc::Receiver<Result<Engine, String>>) {
    let (ready, arrives) = mpsc::channel();
    (Box::new(Deferred { ready, audio: None }), arrives)
}

/// The engine with no device: `aethergate`'s offline renderer runs the same callback on the caller's thread.
///
/// The output of [`Offline::render`] is stereo, interleaved.
pub fn offline(rate: u32, max_frames: u32) -> Result<(Offline, Engine), String> {
    let (process, arrives) = deferred();
    let renderer = Offline::new(rate, 2, max_frames, process);
    let engine = arrives
        .try_recv()
        .map_err(|_| "the engine was not prepared".to_string())??;
    Ok((renderer, engine))
}

fn build(rate: u32, max_frames: u32) -> Result<(Engine, Audio), String> {
    let block = max_frames.clamp(MIN_BLOCK, MAX_BLOCK);
    let (modules, cables) = (MOST_MODULES as u32, MOST_CABLES as u32 + 1);
    let mut config = Config::new(rate, block);
    config.input_channels = 0;
    config.max_nodes = modules;
    config.max_connections = cables;
    // Room for a whole bay that goes while another comes.
    config.max_fading_nodes = 2 * modules;
    config.max_fading_connections = 2 * cables;
    let (engine, graph) = leyline::new(config).map_err(|e| e.to_string())?;
    let audio = Audio {
        graph,
        left: vec![0.0; block as usize],
        right: vec![0.0; block as usize],
    };
    Ok((engine, audio))
}
