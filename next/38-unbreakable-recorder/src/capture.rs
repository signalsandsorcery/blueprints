//! The audio callback: what comes in goes into the take.
//!
//! The take can only be made when the device has said its rate and its channels, and by then the callback is running. So the
//! callback begins with no take, and gets it over a queue. Until then it listens and keeps nothing.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};

use aethergate::{Granted, Io, Process};
use runecraft_core::handoff::{Consumer, Producer, ring};
use scriptorium_record::{Ended, Tap};

/// The most channels a take has here: the input's first two.
pub const MOST_CHANNELS: usize = 2;

#[derive(Default)]
struct Shared {
    stop: AtomicBool,
    /// The bits of the highest level since it was last looked at. Levels are not negative, and such floats lie in the same
    /// order as their bits.
    peak: AtomicU32,
}

/// The control side's hold on the callback.
pub struct Deck {
    taps: Producer<Tap>,
    shared: Arc<Shared>,
}

impl Deck {
    /// From the next call on, what comes in goes into this take. It is refused while an earlier one still waits.
    pub fn record(&mut self, tap: Tap) -> Result<(), String> {
        self.shared.stop.store(false, Ordering::Release);
        self.taps
            .push(tap)
            .map_err(|_| "a take is waiting already".to_string())
    }

    /// The take ends with the next call.
    pub fn stop(&self) {
        self.shared.stop.store(true, Ordering::Release);
    }

    /// The highest level since the last look, 1 being full scale.
    pub fn peak(&self) -> f32 {
        f32::from_bits(self.shared.peak.swap(0, Ordering::Relaxed))
    }
}

/// The callback. See [`capture`].
struct Capture {
    taps: Consumer<Tap>,
    tap: Option<Tap>,
    shared: Arc<Shared>,
    /// One channel after the other. The device hands them over mixed frame by frame.
    channels: Vec<Vec<f32>>,
}

/// A callback for an input, and the hold on it.
pub fn capture() -> (Box<dyn Process>, Deck) {
    let (taps, arriving) = ring(1);
    let shared = Arc::new(Shared::default());
    let capture = Capture {
        taps: arriving,
        tap: None,
        shared: shared.clone(),
        channels: Vec::new(),
    };
    (Box::new(capture), Deck { taps, shared })
}

/// How many channels a take from this device has.
pub fn channels(granted: &Granted) -> usize {
    usize::from(granted.channels).clamp(1, MOST_CHANNELS)
}

impl Process for Capture {
    fn prepare(&mut self, granted: &Granted) {
        let most = granted.max_frames_per_call as usize;
        self.channels = vec![vec![0.0; most]; channels(granted)];
    }

    fn process(&mut self, io: &mut Io<'_>) {
        let wide = io.channels.max(1);
        let frames = io.input.len() / wide;
        for (n, channel) in self.channels.iter_mut().enumerate() {
            for (to, frame) in channel.iter_mut().zip(io.input.chunks_exact(wide)) {
                *to = frame[n.min(wide - 1)];
            }
            let heard = &channel[..frames.min(channel.len())];
            let (peak, _) = cantrips::meter::peak_and_mean_square(heard);
            self.shared
                .peak
                .fetch_max(peak.to_bits(), Ordering::Relaxed);
        }

        if self.tap.is_none() {
            self.tap = self.taps.pop();
        } else if io.time.lost_frames > 0
            && let Some(tap) = &mut self.tap
        {
            // The device has lost some. The take gets as much silence, and what follows stays in time.
            tap.lost(io.time.lost_frames);
        }
        if self.shared.stop.load(Ordering::Acquire)
            && let Some(mut tap) = self.tap.take()
        {
            tap.end(Ended::Normal);
        }
        if let Some(tap) = &mut self.tap {
            let mut heard: [&[f32]; MOST_CHANNELS] = [&[]; MOST_CHANNELS];
            for (heard, channel) in heard.iter_mut().zip(&self.channels) {
                *heard = &channel[..frames.min(channel.len())];
            }
            // What does not fit is counted by the take, and is silence in it.
            let _ = tap.push(&heard[..self.channels.len()]);
        }
    }
}
