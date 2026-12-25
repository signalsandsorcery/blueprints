//! Playing without anybody watching.
//!
//! An app with a window can say "no sound card" and leave the rest to its user. The box has nobody to tell. When it is
//! switched on, the sound card may not be there yet. A cable can come loose and be put back. So [`Machine`] keeps what
//! should be playing ([`State`]) apart from what plays it, and whenever the sound is gone it opens the device again and
//! goes on.
//!
//! Everything happens in [`Machine::turn`], which the program calls a hundred times a second with the time. The self-test
//! calls it with a time of its own, so that days pass in a minute.

use std::sync::mpsc::Receiver;
use std::time::Duration;

use aethergate::{Direction, Host, OpenRequest, Stream};
use drum_machine::engine::{self, Control, Settings};

use crate::beats::{Key, State};

/// How often to call [`Machine::turn`]. The engine sends its notes 100 ms ahead, so a late turn does no harm.
pub const TURN: Duration = Duration::from_millis(10);
/// How long to wait before the device is tried again.
const TRY_AGAIN: Duration = Duration::from_secs(1);
/// A device that has asked for no sound for this long has stopped, whatever it says.
const STUCK: Duration = Duration::from_secs(3);
/// After this much sound a trouble is over, and the same one is news again.
const WELL: Duration = Duration::from_secs(60);
/// The most lines about one trouble.
const LINES: usize = 8;

/// An open device and the engine that plays on it.
struct Sound {
    control: Control,
    /// A new engine arrives here if the device changes its rate.
    ready: Receiver<Result<Control, String>>,
    stream: Stream,
    since: Duration,
    /// The last count of frames, and when it last grew.
    frames: u64,
    grew: Duration,
}

/// The box: what it should play, and the sound if there is any.
pub struct Machine<H> {
    host: H,
    settings: Settings,
    state: State,
    sound: Option<Sound>,
    try_at: Duration,
    /// What the log has been told since the sound was last well.
    said: Vec<String>,
}

impl<H> std::fmt::Debug for Machine<H> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Machine")
            .field("state", &self.state)
            .field("sounds", &self.sound.is_some())
            .finish_non_exhaustive()
    }
}

impl<H: Host> Machine<H> {
    /// A box that goes on from `state`. It opens the device at its first [`Machine::turn`].
    pub fn new(host: H, settings: Settings, state: State) -> Machine<H> {
        Machine {
            host,
            settings,
            state,
            sound: None,
            try_at: Duration::ZERO,
            said: Vec::new(),
        }
    }

    /// What it plays, or would play if there were a device.
    pub fn state(&self) -> State {
        self.state
    }

    /// The engine, while a device is open.
    pub fn control(&mut self) -> Option<&mut Control> {
        self.sound.as_mut().map(|sound| &mut sound.control)
    }

    /// A key was pressed. It counts without a device too.
    pub fn press(&mut self, key: Key) -> State {
        self.state = self.state.after(key);
        if let Some(sound) = &mut self.sound
            && obey(&mut sound.control, key, &self.state).is_err()
        {
            // The next turn opens the device again and begins from the state, which has the key in it.
            self.sound = None;
        }
        self.state
    }

    /// Do what is due at `now`, a time that only grows. Returns a line for the log when something changed, and never the
    /// same trouble twice: a box that waits a week for its sound card must not fill its memory card with it.
    pub fn turn(&mut self, now: Duration) -> Option<String> {
        if let Some(sound) = &mut self.sound {
            let Err(error) = sound.feed(now, &self.state) else {
                if now.saturating_sub(sound.since) >= WELL {
                    self.said.clear();
                }
                return None;
            };
            self.sound = None;
            self.try_at = now + TRY_AGAIN;
            return self.news(format!("no sound: {error}"));
        }
        if now < self.try_at {
            return None;
        }
        self.try_at = now + TRY_AGAIN;
        let line = match self.open(now) {
            Ok((sound, name)) => {
                self.sound = Some(sound);
                format!("sound on {name}")
            }
            Err(error) => format!("no sound: {error}"),
        };
        self.news(line)
    }

    /// The line, if the log does not have it yet.
    fn news(&mut self, line: String) -> Option<String> {
        if self.said.contains(&line) || self.said.len() == LINES {
            return None;
        }
        self.said.push(line.clone());
        Some(line)
    }

    fn open(&self, now: Duration) -> Result<(Sound, String), String> {
        let (process, ready) = engine::deferred(self.settings);
        let stream = self
            .host
            .open(&OpenRequest::new(Direction::Output), process)
            .map_err(|e| e.to_string())?;
        let mut control = ready
            .recv_timeout(Duration::from_secs(5))
            .map_err(|_| "the device opened but asked for no engine".to_string())??;
        begin(&mut control, &self.state)?;
        let granted = stream.granted();
        let name = format!("{} at {} Hz", granted.device.0, granted.rate);
        let sound = Sound {
            control,
            ready,
            stream,
            since: now,
            frames: 0,
            grew: now,
        };
        Ok((sound, name))
    }
}

impl Sound {
    /// Send the engine its next notes. An error means that this device is done.
    fn feed(&mut self, now: Duration, state: &State) -> Result<(), String> {
        if self.stream.is_stopped() || self.stream.is_poisoned() {
            return Err(match self.stream.ended_by() {
                Some(event) => format!("the device stopped ({event:?})"),
                None => "the device stopped".into(),
            });
        }
        if let Ok(fresh) = self.ready.try_recv() {
            self.control = fresh?;
            begin(&mut self.control, state)?;
            (self.frames, self.grew) = (0, now);
        }
        let frames = self.control.now();
        if frames != self.frames {
            (self.frames, self.grew) = (frames, now);
        } else if now.saturating_sub(self.grew) >= STUCK {
            return Err("the device asks for no more sound".into());
        }
        self.control.pump()
    }
}

/// Bring a new engine to where the box is.
fn begin(control: &mut Control, state: &State) -> Result<(), String> {
    choose(control, state)?;
    control.apply(&state.pattern())?;
    if state.playing {
        control.play()?;
    }
    Ok(())
}

/// Do in the engine what a key did to the state.
fn obey(control: &mut Control, key: Key, state: &State) -> Result<(), String> {
    match key {
        Key::StartStop if state.playing => control.play().map(drop),
        Key::StartStop => control.stop().map(drop),
        Key::Next | Key::Back | Key::Beat(_) => control.apply(&state.pattern()).map(drop),
        Key::Drums => choose(control, state),
    }
}

fn choose(control: &mut Control, state: &State) -> Result<(), String> {
    match control.choose(state.sounds()) {
        true => Ok(()),
        false => Err("the engine takes no more".into()),
    }
}
