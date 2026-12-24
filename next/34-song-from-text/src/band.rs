//! The band: every track an instrument, all of them in one graph, and the clock that says when they play.
//!
//! ```text
//!  a scene ─► Procession ─► cues, each on its frame ─► Leyline ─┬─► bass  ─┐
//!               ▲                                               ├─► keys  ─┼─► left and right
//!  tempo ───► Orrery                                            └─► drums ─┘
//! ```

use std::sync::Arc;

use cantrips_synth::{Instrument, NoteId, Param, Unit, ratio};
use leyline::{
    Config, Description, Env, EventPorts, Incoming, Io, Node, NodeId, Offline, ParamIndex, Ports,
    Process, Time, When,
};
use orrery_time::{MeterChange, TempoChange, TempoMap};
use procession::{
    Body, Caps, Lane, LaneId, LaneKind, Plan, Region, RegionId, Sequencer, Source, Timeline, Window,
};

use crate::song::Problem;
use crate::text::{BAR, Note, Scene, Track, Tune};
use crate::voice::Player;

/// Frames of sound in a second, as every song has.
pub const RATE: u32 = runepact_writer::RATE;
/// Frames made at a time. It does not change the sound.
const BLOCK: usize = 128;
/// The most notes of one track at once.
const VOICES: usize = 16;
/// An instrument of the synth kit ends in a limiter, and this app must not use it: a song that is too loud is refused,
/// not turned down in silence. So each voice is made this much quieter, sixteen of them stay far below the limiter, and
/// the track makes their sum louder again. It is a power of two, so the sound loses nothing.
const ROOM: f32 = 1.0 / 32.0;
/// An instrument has a table of controls. The voice multiplies with this one.
const TABLE: [Param; 1] = [Param::linear("room", "Room", 0.0, 1.0, ROOM, Unit::None)];
/// Decibels as semitones, for [`ratio`]: a factor of two is 12 semitones, and it is 6.0206 dB.
const SEMITONES_PER_DB: f32 = 12.0 / 6.020_6;

/// What a track is told to do.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum What {
    /// A key goes down.
    On(NoteId, u8),
    /// A key goes up.
    Off(NoteId),
}

/// Something a track does on a frame.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Cue {
    /// The frame, from the start of the scene.
    pub frame: usize,
    /// The track, by its place in the tune.
    pub track: usize,
    /// What it does.
    pub what: What,
}

/// A track in the graph.
struct Desk(Track);

impl Node for Desk {
    type State = Instrument<Player>;
    type Event = What;

    fn ports(&self) -> Ports<'_> {
        Ports::new(&[], &[2])
    }

    fn event_ports(&self) -> EventPorts {
        EventPorts::new(1, 0)
    }

    fn param_count(&self) -> u16 {
        1
    }

    fn param_default(&self, _: ParamIndex) -> f64 {
        f64::from(ratio(self.0.level * SEMITONES_PER_DB) / ROOM)
    }

    fn compatible_with(&self, _: &Self) -> bool {
        false
    }

    fn make_state(&self, env: &Env) -> Self::State {
        let (rate, sound) = (env.sample_rate, self.0.sound);
        Instrument::new(rate, &TABLE, VOICES, |_| Player::new(rate, sound))
    }

    fn process(&self, instrument: &mut Self::State, cx: &mut Process<'_, What>) {
        for event in cx.events_in().port(0) {
            let frame = event.frame as usize;
            match event.kind {
                Incoming::Event(What::On(id, key)) => {
                    instrument.note_on(id, f32::from(key), 1.0, frame);
                }
                Incoming::Event(What::Off(id)) => {
                    instrument.note_off(id, frame);
                }
                Incoming::Reset(_) => {}
            }
        }
        let level = cx.param(0) as f32;
        let mut outputs = cx.outputs();
        let mut port = outputs.port(0);
        let mut sides = port.iter_mut();
        let (Some(left), Some(right)) = (sides.next(), sides.next()) else {
            return;
        };
        instrument.process(left, right);
        for sample in left.iter_mut().chain(right) {
            *sample *= level;
        }
    }
}

/// Left and right.
pub type Sides = [Vec<f32>; 2];

/// The band of a tune.
pub struct Band<'a> {
    tune: &'a Tune,
    clock: Arc<TempoMap>,
}

impl<'a> Band<'a> {
    /// The band, and its clock at the tune's tempo.
    pub fn new(tune: &'a Tune) -> Result<Band<'a>, Problem> {
        let clock = TempoMap::new(
            RATE,
            &[TempoChange::new(0, u32::from(tune.tempo) * 1_000)],
            &[MeterChange::new(0, 4, 4)],
        )
        .map_err(why)?;
        let clock = Arc::new(clock);
        Ok(Band { tune, clock })
    }

    /// The tune it plays.
    pub fn tune(&self) -> &'a Tune {
        self.tune
    }

    /// The frame on which a tick is heard.
    pub fn frame(&self, tick: i64) -> usize {
        self.clock.frame_at(tick) as usize
    }

    /// The first tick that is not before a frame.
    pub fn tick(&self, frame: usize) -> i64 {
        self.clock.tick_at_or_after(frame as _)
    }

    /// Everything that happens in a scene, in order. Every key is up at its end.
    pub fn cues(&self, scene: &Scene) -> Result<Vec<Cue>, Problem> {
        let whole = scene.bars * BAR;
        let note = |(id, note): (usize, &Note)| {
            let id = procession::NoteId(id as u32);
            procession::Note::new(id, note.start, note.length, note.key, u16::MAX)
        };
        let lanes = scene.parts.iter().map(|part| {
            let track = part.track as u32;
            // The line begins again until the scene is full. What does not fit is cut there.
            let source = Source::Notes {
                notes: part.notes.iter().enumerate().map(note).collect(),
                len: part.length,
                window: Window::looped(0, 0, part.length),
            };
            let region = Region::new(RegionId(track as _), 0, whole, source);
            Lane::new(LaneId(track as _), LaneKind::Notes).with_region(region)
        });
        let timeline = Timeline {
            lanes: lanes.collect(),
            ..Timeline::default()
        };
        let config = procession::Config::defaults(RATE, BLOCK as u32, Caps::fitting(&timeline));
        let mut sequencer = Sequencer::new(config, Arc::clone(&self.clock)).map_err(why)?;
        sequencer.set_timeline(&timeline, 0).map_err(why)?;
        sequencer.play(0).map_err(why)?;

        // One frame past the end, where the last keys go up.
        let until = self.clock.frame_at(whole) + 1;
        let mut plan = Plan::with_capacity(1_024);
        let mut cues = Vec::new();
        loop {
            let compiled = sequencer.compile(until, &mut plan).map_err(why)?;
            for event in plan.events() {
                let (lane, what) = match event.body {
                    Body::NoteOn {
                        lane, note, key, ..
                    } => (lane, What::On(NoteId(note.0.into()), key)),
                    Body::NoteOff { lane, note, .. } => (lane, What::Off(NoteId(note.0.into()))),
                    _ => continue,
                };
                cues.push(Cue {
                    frame: event.frame as usize,
                    track: lane.0 as usize,
                    what,
                });
            }
            plan.clear();
            if compiled.complete {
                return Ok(cues);
            }
        }
    }

    /// Plays cues, which are in the order of their frames, for `frames` frames and on until the last note has died away.
    pub fn play(&self, cues: &[Cue], frames: usize) -> Result<Sides, Problem> {
        let mut config = Config::new(RATE, BLOCK as u32);
        config.input_channels = 0;
        // A graph that is heard live fades a new part in. Here the first note of a scene has to begin as it is.
        config.fade_frames = 0;
        let mut graph = Offline::<Desk>::new(config).map_err(why)?;
        let mut desks = Description::new();
        for (at, track) in self.tune.tracks.iter().enumerate() {
            let id = NodeId(at as u128);
            desks.add(id, Desk(track.clone()));
            desks.connect_output(id.port(0), 0);
            desks.connect_sends(id.port(0));
        }
        graph.control.publish(desks, When::Asap).map_err(why)?;

        let mut sound: Sides = [Vec::new(), Vec::new()];
        let mut waiting = cues.iter().peekable();
        loop {
            let at = sound[0].len();
            while let Some(cue) = waiting.next_if(|cue| cue.frame < at + BLOCK) {
                let when = Time::Heard(cue.frame as u64);
                let desk = NodeId(cue.track as u128);
                graph.control.send(desk, 0, cue.what, when).map_err(why)?;
            }
            for side in &mut sound {
                side.resize(at + BLOCK, 0.0);
            }
            let [left, right] = &mut sound;
            graph.render(Io::new(
                BLOCK,
                &[],
                &mut [&mut left[at..], &mut right[at..]],
            ));
            // A release ends at exactly 0, so a whole block of zeros after the last cue is the end.
            let still = |side: &Vec<f32>| side[at..].iter().all(|sample| *sample == 0.0);
            if at >= frames && waiting.peek().is_none() && sound.iter().all(still) {
                return Ok(sound);
            }
        }
    }
}

fn why(error: impl std::fmt::Display) -> Problem {
    Problem::Song(error.to_string())
}
