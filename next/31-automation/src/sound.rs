//! The sound that goes on, and the four things the curves move.
//!
//! ```text
//!  notes ──► oscillator × envelope ──► low-pass ──► × level ──► pan ──┬──────────► + ──► out
//!                                      ▲ cutoff     ▲ level     ▲ pan │           ▲
//!                                                                     └─► × echo ─► echo
//! ```
//!
//! The sound is a row of notes on one small voice, not a recording. A recording has its length in frames and keeps
//! it whatever the tempo is. Notes are played where the tempo puts them, so the same curves fit at any tempo.
//!
//! [`Chain::tick`] makes one frame from four values. It is called for every frame with the values of that frame,
//! which is why a curve is heard exactly where it was drawn.

use cantrips::delay::{DelayConfig, StereoDelay};
use cantrips::gain::{Pan, PanConfig};
use cantrips_synth::{Envelope, Filter, Oscillator, Shape, hz};
use procession::{Note, NoteId, PPQ, Ticks};

use crate::curves::{BARS, PARAMETERS};

/// The lowest note of each bar: A, F, C and G.
const ROOTS: [u8; BARS as usize] = [45, 41, 48, 43];
/// The eight notes of a bar, in semitones above its lowest. `0` in the fifth place stands for the chord's third.
const FIGURE: [u8; 8] = [0, 12, 7, 12, 0, 12, 7, 19];
/// A note's place and length in ticks: eighth notes, each let go after three quarters of its time.
const STEP: Ticks = PPQ / 2;
const HELD: Ticks = STEP * 3 / 4;
/// How loud the voice is before the level: about −12 dB.
const VOICE: f32 = 0.25;
/// The filter's resonance: a small peak at the cutoff, so that a moving cutoff is heard.
const RESONANCE: f32 = 2.5;
/// The echo: how long it takes in seconds, and how much of it comes again.
const ECHO_SECONDS: f32 = 0.375;
const ECHO_AGAIN: f32 = 0.45;

/// The notes of the four bars. The numbers are new and have not been judged by ear yet.
pub fn pattern() -> Vec<Note> {
    let mut notes = Vec::new();
    for (bar, root) in ROOTS.iter().enumerate() {
        // A minor third over A, a major one over the other three.
        let third = if bar == 0 { 15 } else { 16 };
        for (place, above) in FIGURE.iter().enumerate() {
            let above = if place == 4 { third } else { *above };
            let number = (bar * FIGURE.len() + place) as u32;
            let start = Ticks::from(number) * STEP;
            notes.push(Note::new(
                NoteId(number),
                start,
                HELD,
                root + above,
                u16::MAX,
            ));
        }
    }
    notes
}

/// The voice and what the curves move. Nothing in it allocates, locks or waits once it is made.
#[derive(Debug)]
pub struct Chain {
    oscillator: Oscillator,
    envelope: Envelope,
    hz: f32,
    filter: Filter,
    pan: Pan,
    echo: StereoDelay,
}

impl Chain {
    /// Make it for a sample rate.
    pub fn new(rate: u32) -> Result<Chain, String> {
        let mut envelope = Envelope::new(rate);
        envelope.set(0.003, 0.25, 0.5, 0.08);
        // No glide: the pan is told its place for every frame, and must be there on that frame.
        let pan = PanConfig {
            position: 0.0,
            glide_ms: 0.0,
        };
        let frames = (ECHO_SECONDS * rate as f32) as usize;
        let echo = DelayConfig {
            delay_samples: frames,
            feedback: ECHO_AGAIN,
            damping: 0.4,
            // The echo alone: the sound itself goes round it.
            mix: 1.0,
        };
        Ok(Chain {
            oscillator: Oscillator::new(rate, Shape::Saw),
            envelope,
            hz: 0.0,
            filter: Filter::new(rate),
            pan: Pan::new(rate, pan).map_err(|error| format!("pan: {error:?}"))?,
            echo: StereoDelay::new(frames, echo),
        })
    }

    /// A note begins.
    pub fn note_on(&mut self, key: u8) {
        self.hz = hz(f32::from(key));
        self.envelope.gate(true);
    }

    /// The note is let go.
    pub fn note_off(&mut self) {
        self.envelope.gate(false);
    }

    /// One frame. The values are the level as a gain, the cutoff in Hz, the pan and the echo.
    #[inline]
    pub fn tick(&mut self, [gain, cutoff, pan, echo]: [f32; PARAMETERS]) -> (f32, f32) {
        let voice = if self.envelope.is_idle() {
            0.0
        } else {
            VOICE * self.oscillator.tick(self.hz) * self.envelope.tick()
        };
        self.filter.set(cutoff, RESONANCE);
        let level = gain * self.filter.tick(voice);
        let (mut left, mut right) = (0.0, 0.0);
        self.pan.set_position(pan);
        // The three slices are one frame long each, so this cannot fail.
        let _ = self.pan.process(
            &[level],
            std::slice::from_mut(&mut left),
            std::slice::from_mut(&mut right),
        );
        let (far_left, far_right) = self.echo.process_sample(echo * left, echo * right);
        (left + far_left, right + far_right)
    }
}
