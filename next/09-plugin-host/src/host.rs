//! The control side: open the plug-in, watch it, show its window, read and set its sound.
//!
//! Summoner's supervisor does the hard part. It starts the program that holds the plug-in, notices when that program
//! dies or hangs, starts it again and gives the plug-in the last sound it knows. What is left here is to pass the new
//! chain to the audio callback, and to say in plain words what happened.

use std::collections::VecDeque;
use std::fmt;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::mpsc::{Receiver, RecvTimeoutError, sync_channel};
use std::time::{Duration, Instant};

use runecraft_contracts::digest::NoStateHash;
use summoner::supervisor::{Bridge, ChainSpec, Command, Config, DownReason, Event, SlotState};
use summoner_proto::codec::Role;
use summoner_proto::layout::Geometry;
use summoner_proto::plugin::PluginRef;
use summoner_proto::state_blob;

use crate::phrase::Cue;
use crate::player::{Chain, Wires};
use crate::stand_in;

/// The one chain, and its one slot.
const KEY: u64 = 1;
const SLOT: u32 = 0;

/// Something the person at the terminal should hear about. Its text is a whole sentence.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum News {
    /// The plug-in can play.
    Ready {
        /// It has a window of its own.
        window: bool,
    },
    /// The plug-in could not be opened in the host program.
    NotOpened,
    /// The plug-in crashed.
    Crashed,
    /// The plug-in stopped answering and was ended.
    Hung,
    /// The host program failed in another way.
    Failed(String),
    /// The plug-in plays again after a crash.
    Back,
    /// It crashed several times in a row and is not started again by itself.
    GivenUp,
    /// It was found to be the cause and is passed over.
    PassedOver,
    /// Its window was closed.
    WindowClosed,
    /// It has no window that can be shown.
    NoWindow,
}

impl fmt::Display for News {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            News::Ready { .. } => "The plug-in is ready.",
            News::NotOpened => "The plug-in could not be opened.",
            News::Crashed => "The plug-in crashed. This program goes on. Starting the plug-in again...",
            News::Hung => {
                "The plug-in stopped answering, so it was ended. Starting it again..."
            }
            News::Failed(why) => {
                return write!(f, "Summoner's host program cannot be used: {why}.");
            }
            News::Back => "The plug-in plays again, with the last sound that was loaded or saved.",
            News::GivenUp => {
                "The plug-in crashed too often and is not started again by itself. Type \"again\" to try once more."
            }
            News::PassedOver => {
                "The plug-in crashed again and again, so it is left out. Type \"again\" to try once more."
            }
            News::WindowClosed => "The plug-in's window is closed.",
            News::NoWindow => "This plug-in has no window to show.",
        })
    }
}

/// How to open a plug-in.
#[derive(Clone, Debug)]
pub struct Setup {
    /// Summoner's host program.
    pub program: PathBuf,
    /// The plug-in.
    pub plugin: PluginRef,
    /// The sample rate.
    pub rate: u32,
    /// The most frames of one audio call.
    pub most_frames: u32,
    /// `program` is this app itself, and is to be Summoner's stand-in. For the self-test.
    pub stand_in: bool,
}

impl Setup {
    /// Summoner's settings for this program and rate.
    pub fn config(&self) -> Config {
        let mut config = Config::new(
            self.program.clone(),
            f64::from(self.rate),
            Arc::new(NoStateHash),
        );
        if self.stand_in {
            config.env.push((stand_in::ASK.into(), "1".into()));
        }
        config
    }
}

/// A knob of the plug-in.
#[derive(Clone, Debug, PartialEq)]
pub struct Knob {
    /// The plug-in's own number for it.
    pub id: u32,
    /// Its name.
    pub name: String,
    /// Where it stands, 0 to 1.
    pub value: f32,
    /// How many steps it has; 0 when it turns freely.
    pub steps: u32,
    /// A song may move it.
    pub automatable: bool,
}

/// An open plug-in.
pub struct Host {
    bridge: Bridge,
    events: Receiver<Event>,
    wires: Wires,
    setup: Setup,
    news: VecDeque<News>,
    /// The chain sounded once already, so the next time it is ready is a return.
    been_ready: bool,
    ready: bool,
    has_window: bool,
    window_open: bool,
    /// Counts the sounds sent, so an answer can be matched.
    generation: u64,
    /// The last sound read, until it is taken.
    read: Option<Arc<[u8]>>,
    /// The last sound applied: its number, and whether the plug-in took it.
    applied: Option<(u64, bool)>,
    /// The last knob set: whether the plug-in took it.
    knob: Option<bool>,
    /// The last list of knobs read, until it is taken.
    knobs: Option<Vec<Knob>>,
    /// The host program's process number.
    process: Option<u32>,
}

impl Host {
    /// Starts the host program and asks it for the plug-in. It returns at once; [`Host::turn`] tells when it is ready.
    pub fn open(setup: Setup, wires: Wires) -> Result<Host, String> {
        let config = setup.config();
        let (sender, events) = sync_channel(config.event_bound);
        let bridge = Bridge::start(config, sender)
            .map_err(|e| format!("Summoner's host program did not start: {e}"))?;
        // A region's block is a multiple of 32 frames.
        let geometry = Geometry::stereo(setup.most_frames.next_multiple_of(32));
        geometry
            .validate()
            .map_err(|e| format!("The sound card's block is too large: {e}"))?;
        let spec = ChainSpec::new(geometry, Role::Live, vec![Some(setup.plugin.clone())]);
        let host = Host {
            bridge,
            events,
            wires,
            setup,
            news: VecDeque::new(),
            been_ready: false,
            ready: false,
            has_window: false,
            window_open: false,
            generation: 0,
            read: None,
            applied: None,
            knob: None,
            knobs: None,
            process: None,
        };
        host.send(Command::Load {
            key: KEY,
            spec,
            states: Vec::new(),
        })?;
        Ok(host)
    }

    fn send(&self, command: Command) -> Result<(), String> {
        self.bridge
            .send(command)
            .map_err(|_| "The plug-in's program is busy. Try again.".to_string())
    }

    /// The control thread's regular work: takes in what happened, for at most `wait`. Returns the next piece of news.
    pub fn turn(&mut self, wait: Duration) -> Option<News> {
        // Chains the callback is done with are freed here.
        while self.wires.finished.pop().is_some() {}
        if self.news.is_empty() {
            match self.events.recv_timeout(wait) {
                Ok(event) => self.take(event),
                Err(RecvTimeoutError::Timeout) => {}
                Err(RecvTimeoutError::Disconnected) => std::thread::sleep(wait),
            }
            while self.news.is_empty()
                && let Ok(event) = self.events.try_recv()
            {
                self.take(event);
            }
        }
        self.news.pop_front()
    }

    fn play_through(&mut self, link: Arc<summoner_rt::rt::ChainLink>) {
        let chain = Chain::new(
            link,
            self.setup.most_frames.next_multiple_of(32),
            self.setup.rate,
        );
        // Four chains wait only when the sound card has stopped calling; then nothing is heard anyway.
        let _ = self.wires.chains.push(chain);
    }

    fn take(&mut self, event: Event) {
        match event {
            Event::ChildUp { pid, .. } => self.process = Some(pid),
            Event::ChainReady { link, slots, .. } => {
                let slot = slots.first();
                if slot.is_some_and(|s| s.quarantined) {
                    // The news of it came with `Quarantined`.
                    self.play_through(link);
                    return;
                }
                if !slot.is_some_and(|s| s.ok) {
                    self.news.push_back(News::NotOpened);
                    return;
                }
                self.has_window = slot.is_some_and(|s| s.has_editor);
                self.play_through(link);
                self.ready = true;
                self.news.push_back(if self.been_ready {
                    News::Back
                } else {
                    News::Ready {
                        window: self.has_window,
                    }
                });
                self.been_ready = true;
            }
            Event::DepthChange { link, .. } | Event::LatencyChanged { link, .. } => {
                self.play_through(link);
            }
            Event::ChainDown { reason, .. } => {
                self.ready = false;
                self.window_open = false;
                self.news.push_back(match reason {
                    DownReason::Crash => News::Crashed,
                    DownReason::Wedge | DownReason::Stall => News::Hung,
                    DownReason::Incompatible { .. } | DownReason::PairMismatch => {
                        News::Failed("it is of another version than this program".into())
                    }
                    other => News::Failed(other.wire_word().into()),
                });
            }
            Event::Exhausted => self.news.push_back(News::GivenUp),
            Event::Quarantined { .. } => {
                self.ready = false;
                self.news.push_back(News::PassedOver);
            }
            Event::StateRead {
                blob, incarnation, ..
            } => {
                // Summoner starts a crashed plug-in with the last sound it was *given*. A sound that was read has to be
                // given back to count. It is also read when the plug-in's window closes, so what was changed there stays.
                let _ = self.send(Command::KeepState {
                    key: KEY,
                    slot: SLOT,
                    incarnation,
                    blob: blob.clone(),
                    edits_through: None,
                });
                self.read = Some(blob);
            }
            Event::StateApplied { generation, ok, .. } => self.applied = Some((generation, ok)),
            Event::StateRefused { generation, .. } => self.applied = Some((generation, false)),
            Event::ParamSet { ok, .. } => self.knob = Some(ok),
            Event::ParamList { params, .. } => {
                let knobs = params.into_iter().map(|p| Knob {
                    id: p.plugin_id,
                    name: p.name,
                    value: p.value,
                    steps: p.step_count,
                    automatable: p.automatable,
                });
                self.knobs = Some(knobs.collect());
            }
            Event::EditorClosed { .. } | Event::EditorGone { .. } => {
                self.window_open = false;
                self.news.push_back(News::WindowClosed);
            }
            Event::EditorUnavailable { .. } => {
                self.window_open = false;
                self.has_window = false;
                self.news.push_back(News::NoWindow);
            }
            _ => {}
        }
    }

    /// Takes events in until `done` gives an answer. The news that came meanwhile is kept for [`Host::turn`].
    fn until<T>(
        &mut self,
        within: Duration,
        mut done: impl FnMut(&mut Host) -> Option<T>,
    ) -> Result<T, String> {
        let end = Instant::now() + within;
        loop {
            if let Some(answer) = done(self) {
                return Ok(answer);
            }
            if !self.ready {
                return Err("The plug-in is not running.".into());
            }
            let left = end.saturating_duration_since(Instant::now());
            if left.is_zero() {
                return Err("The plug-in did not answer.".into());
            }
            if let Ok(event) = self.events.recv_timeout(left) {
                self.take(event);
            }
        }
    }

    /// Whether the plug-in can play now.
    pub fn is_ready(&self) -> bool {
        self.ready
    }

    /// The number of the process the plug-in runs in, once it has started.
    pub fn process(&self) -> Option<u32> {
        self.process
    }

    /// What the callback counts.
    pub fn meter(&self) -> &crate::player::Meter {
        &self.wires.meter
    }

    /// Plays these notes, starting with the next block. `false`: there is no room for them, and none is played.
    pub fn play(&mut self, cues: &[Cue]) -> bool {
        self.wires.cues.push_all(cues)
    }

    /// The plug-in's sound: the bytes to put into a file.
    pub fn sound(&mut self, within: Duration) -> Result<Arc<[u8]>, String> {
        self.read = None;
        self.send(Command::GetState {
            key: KEY,
            slot: SLOT,
        })?;
        let blob = self.until(within, |host| host.read.take())?;
        state_blob::check(&blob).map_err(|e| format!("The plug-in gave no sound to save: {e}"))?;
        Ok(blob)
    }

    /// Gives the plug-in a sound that [`Host::sound`] read earlier. The bytes are checked before anything is sent.
    pub fn set_sound(&mut self, bytes: &[u8], within: Duration) -> Result<(), String> {
        state_blob::check(bytes).map_err(|_| "This file is not a sound saved here.".to_string())?;
        self.generation += 1;
        let sent = self.generation;
        self.applied = None;
        self.send(Command::SetState {
            key: KEY,
            state: SlotState::new(SLOT, sent, bytes.into()),
        })?;
        let took = self.until(within, |host| {
            host.applied.filter(|(of, _)| *of == sent).map(|(_, ok)| ok)
        })?;
        took.then_some(())
            .ok_or("The plug-in did not take this sound. Is it from another plug-in?".into())
    }

    /// The plug-in's first knobs, at most 64.
    pub fn knobs(&mut self, within: Duration) -> Result<Vec<Knob>, String> {
        self.knobs = None;
        self.send(Command::ParamList {
            key: KEY,
            slot: SLOT,
            offset: 0,
            count: 64,
        })?;
        self.until(within, |host| host.knobs.take())
    }

    /// Turns the knob with the plug-in's own number `id` to `value` (0 to 1).
    pub fn set_knob(&mut self, id: u32, value: f32, within: Duration) -> Result<(), String> {
        self.knob = None;
        self.send(Command::ParamSet {
            key: KEY,
            slot: SLOT,
            plugin_id: id,
            value,
        })?;
        self.until(within, |host| host.knob.take())?
            .then_some(())
            .ok_or("The plug-in has no such knob.".into())
    }

    /// Opens the plug-in's own window, or closes it when it is open. Returns whether it is open now.
    pub fn window(&mut self) -> Result<bool, String> {
        if !self.ready {
            return Err("The plug-in is not running.".into());
        }
        if !self.has_window {
            return Err(News::NoWindow.to_string());
        }
        if self.window_open {
            self.send(Command::EditorClose {
                key: KEY,
                slot: Some(SLOT),
            })?;
        } else {
            self.send(Command::EditorOpen {
                key: KEY,
                slot: SLOT,
                guard_reset: false,
            })?;
        }
        self.window_open = !self.window_open;
        Ok(self.window_open)
    }

    /// Starts the plug-in once more after it was given up.
    pub fn again(&self) -> Result<(), String> {
        self.send(Command::RestartHost)
    }

    /// Ends the plug-in's program and waits for its end.
    pub fn close(self) {
        self.bridge.shutdown();
    }
}
