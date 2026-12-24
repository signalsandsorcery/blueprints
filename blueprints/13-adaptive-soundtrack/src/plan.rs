//! What the mixer is made of for one song: its nodes, their numbers, and how they are joined.
//!
//! The two mixers, [`crate::graph`] and [`crate::plain`], are built from the same plan.

use std::sync::Arc;

use crate::mix::{AirPlan, LayerPlan};
use crate::song::{MOST_LAYERS, Song, Sound};

/// The numbers of the nodes. A layer has its place's number and its own; the others are counted from these.
const BRIDGES: u32 = 1_000;
const AIRS: u32 = 2_000;
/// The way out.
pub const OUT: u32 = 3_000;

/// The number of a layer's node.
pub fn layer(place: usize, layer: usize) -> u32 {
    (place * MOST_LAYERS + layer) as u32
}

/// The number of a bridge's node.
pub fn bridge(bridge: usize) -> u32 {
    BRIDGES + bridge as u32
}

/// The number of the node with a place's filter and echo.
pub fn air(place: usize) -> u32 {
    AIRS + place as u32
}

/// A node that plays a sound, and the air it goes through.
#[derive(Clone, Debug)]
pub struct Voice {
    /// Its number.
    pub node: u32,
    /// The number of the place whose air it goes through.
    pub place: usize,
    /// What it plays.
    pub plan: LayerPlan,
}

/// The mixer for one song.
#[derive(Clone, Debug)]
pub struct Plan {
    /// Everything that plays a sound.
    pub voices: Vec<Voice>,
    /// The air of each place, in order.
    pub airs: Vec<AirPlan>,
}

impl Plan {
    /// The plan for a song. `sounds` are its files, in the order of [`Song::files`].
    pub fn new(song: &Song, sounds: &[Arc<Sound>], rate: u32) -> Result<Plan, String> {
        let sound = |file: usize| {
            let missing = || format!("{} is missing", song.files[file]);
            sounds.get(file).map(Arc::clone).ok_or_else(missing)
        };
        let mut voices = Vec::new();
        for (at, place) in song.places.iter().enumerate() {
            for (number, one) in place.layers.iter().enumerate() {
                voices.push(Voice {
                    node: layer(at, number),
                    place: at,
                    plan: LayerPlan {
                        sound: sound(one.file)?,
                        tail: place.tail,
                        gain: if one.warns() { 0.0 } else { 1.0 },
                    },
                });
            }
        }
        for (number, one) in song.bridges.iter().enumerate() {
            voices.push(Voice {
                node: bridge(number),
                place: one.to,
                plan: LayerPlan {
                    sound: sound(one.file)?,
                    tail: crate::song::BRIDGE_TAIL,
                    gain: 1.0,
                },
            });
        }
        let airs = (0..song.places.len()).map(|at| {
            // An echo after three eighths: it falls between the beats.
            let echo = song.tempo(at, rate)?.frame_at(3 * orrery_time::PPQ / 2);
            Ok(AirPlan {
                echo: (echo as usize).min(rate as usize),
            })
        });
        let airs = airs.collect::<Result<_, String>>()?;
        Ok(Plan { voices, airs })
    }
}
