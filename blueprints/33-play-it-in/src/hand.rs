//! A hand against the clock: which frame the player heard as a key went down.
//!
//! A press comes from outside the audio clock, some milliseconds after it happened. And the player pressed to what
//! they heard, which left the loudspeaker later than the engine made it. So a press brings its own time, and the
//! question is: which frame of the engine was heard at that moment?
//!
//! Aethergate answers it ([`heard_at`]) from two things. The calls: each says "the block that begins with this frame
//! was asked for at this moment". And the facts of the output: how many frames lie between a call and the loudspeaker.
//! The first is counted. The second is what the device reports, and a device does not report everything: for the rest
//! there is an offset by hand, in milliseconds.

use aethergate::align::{Call, StreamFacts, heard_at};

/// The calls that are kept. A press is asked about within a second or two, and a call is a few milliseconds.
const CALLS: usize = 1024;
/// The offset by hand can be this many milliseconds, either way.
pub const MOST_OFFSET_MS: f64 = 1_000.0;

/// What is known about the output's time.
#[derive(Clone, Debug)]
pub struct Hand {
    facts: StreamFacts,
    offset_ns: i64,
    calls: Vec<Call>,
}

impl Hand {
    /// Nothing known yet about the output's wait: a press lies on the frame that was asked for at its moment.
    pub fn new(rate: u32) -> Hand {
        Hand {
            facts: StreamFacts::at_the_device(rate),
            offset_ns: 0,
            calls: Vec::with_capacity(CALLS),
        }
    }

    /// What the device says about its output, read from the running stream.
    pub fn facts(&mut self, facts: StreamFacts) {
        self.facts = facts;
    }

    /// From now on every call that is kept says when its frame was at the loudspeaker itself. The calls so far said
    /// when a callback began: they go, and so does the device's wait.
    pub fn told(&mut self, rate: u32) {
        self.facts = StreamFacts::at_the_device(rate);
        self.calls.clear();
    }

    /// How many milliseconds later the notes lie than they were played, by ear: every press is taken that much
    /// earlier. False if it is no number or more than [`MOST_OFFSET_MS`] either way.
    pub fn offset(&mut self, ms: f64) -> bool {
        let fine = ms.is_finite() && ms.abs() <= MOST_OFFSET_MS;
        if fine {
            self.offset_ns = (ms * 1e6).round() as i64;
        }
        fine
    }

    /// Keep a call. When the room is full the oldest quarter goes. It never allocates.
    pub fn call(&mut self, call: Call) {
        if self.calls.len() == CALLS {
            self.calls.copy_within(CALLS / 4.., 0);
            self.calls.truncate(CALLS - CALLS / 4);
        }
        self.calls.push(call);
    }

    /// The frame that was heard at a moment, in nanoseconds on the clock of the calls. `None` if no call is near it, or
    /// the moment lies before the first frame was heard.
    pub fn heard(&self, ns: u64) -> Option<u64> {
        let ns = ns.checked_add_signed(-self.offset_ns)?;
        let heard = heard_at(self.facts, &self.calls, ns).ok()?;
        Some(heard.output_frame)
    }
}
