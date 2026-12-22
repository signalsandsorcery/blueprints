//! The control side: what the callbacks handed over, the take lined up with what was heard, gaps and levels.
//!
//! # Lining the input up with the output
//!
//! The take should start at the input frame that was captured at the moment the downbeat left the speaker. The two
//! streams count frames on two device clocks, so the only bridge between them is time, read from one clock by both
//! callbacks ([`crate::engine::TimeSource`]):
//!
//! 1. **When does output frame `f` sound?** A call that renders frames `f..f+n` begins about `n` frames before `f`
//!    reaches the device, and the device adds its own latency. So `heard(f) = line_out + f/rate + latency_out`, where
//!    `latency_out` is the call's buffer plus what the device reports, and `line_out` is the call start of frame 0.
//! 2. **When was input frame `g` captured?** A call that brings frames `g..g+m` begins once all of them are in, plus
//!    the device's reported input latency. So `captured(g) = line_in + g/rate − latency_in`, where `line_in` is the
//!    call start of frame 0 (the call that ends at frame 0). Where the backend gives each call's capture time, that
//!    time is used directly and no latency is subtracted.
//! 3. **The lines.** A callback is never called early, only late: so each line is the *earliest* call start seen,
//!    over the calls within a second of the downbeat. Late calls (a busy machine) do not move it; the spread of the
//!    others is reported as the timing noise.
//!
//! The take's first frame is `g` with `captured(g) = heard(downbeat)`, rounded to the nearest frame.
//!
//! # Gaps
//!
//! Input blocks are laid down by their device frame. A jump in the device frame (the device lost frames, or the
//! capture had no room in the ring) is filled with silence of the same length, so everything after it stays in
//! place, and is listed as a gap with its cause.

use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

use aethergate::Granted;
use runecraft_core::handoff::Consumer;

use crate::click::{Clicks, Grid, Settings};
use crate::engine::{Counters, InBlock, NO_ORIGIN, OutStamp, TAKE_CHANNELS, Wiring};

/// How far from the downbeat a call may be and still be used for a line, in seconds.
const WINDOW_S: f64 = 1.0;
/// The most gaps listed one by one; more are still counted.
const GAPS_LISTED: usize = 256;

/// One stream's timing facts, from its grant.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct StreamFacts {
    /// The sample rate.
    pub rate: u32,
    /// Frames from a call's start to the device, for output (buffer, device, safety), or from the device to a call's
    /// end, for input (device, safety). Whatever the backend does not report counts as 0.
    pub latency_frames: u32,
    /// Input only: each call's time is when its first frame was captured.
    pub capture_time: bool,
}

impl StreamFacts {
    /// The output facts of `g`.
    pub fn output(g: &Granted) -> StreamFacts {
        let l = &g.latency;
        StreamFacts {
            rate: g.rate,
            latency_frames: l.buffer_frames.unwrap_or(g.period_frames)
                + l.output_device_frames.unwrap_or(0)
                + l.output_safety_frames.unwrap_or(0),
            capture_time: false,
        }
    }

    /// The input facts of `g`. `own_clock`: the app reads its own clock at each call, so a capture time from the
    /// backend is not what the stamps hold.
    pub fn input(g: &Granted, own_clock: bool) -> StreamFacts {
        let l = &g.latency;
        StreamFacts {
            rate: g.rate,
            latency_frames: l.input_device_frames.unwrap_or(0) + l.input_safety_frames.unwrap_or(0),
            capture_time: g.capture_time && !own_clock,
        }
    }
}

/// Frames missing from the input, laid down as silence.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Gap {
    /// The input device frame where it starts.
    pub at: u64,
    /// How long it is.
    pub frames: u64,
    /// Of these, how many the device said it lost (the rest the capture had no room for).
    pub device_lost: u64,
}

/// How the take was lined up.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Alignment {
    /// The output device frame of the downbeat.
    pub downbeat: u64,
    /// The input device frame the take starts on.
    pub start: u64,
    /// The output latency used, in frames.
    pub out_latency: u32,
    /// The input latency used, in frames.
    pub in_latency: u32,
    /// Output calls used, and how much later than the earliest they began on average, in frames.
    pub out_calls: usize,
    /// See `out_calls`.
    pub out_spread: f64,
    /// Input calls used, and their spread, as for the output.
    pub in_calls: usize,
    /// See `in_calls`.
    pub in_spread: f64,
}

/// The recorded take: each channel from the downbeat, for the length of the recorded bars.
#[derive(Clone, Debug)]
pub struct Take {
    /// [`TAKE_CHANNELS`] channels.
    pub channels: Vec<Vec<f32>>,
    /// The input rate.
    pub rate: u32,
    /// Gaps inside the take: (offset in the take, frames).
    pub gaps: Vec<(u64, u64)>,
}

/// Where the session is, for the live display.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Phase {
    /// No output call yet.
    Starting,
    /// Counting in: the beat now sounding (from 1), of how many.
    CountIn(usize, usize),
    /// Recording: seconds in, of how many.
    Recording(f64, f64),
    /// The last bar has been played.
    Played,
}

/// The control side of one session.
pub struct Recorder {
    settings: Settings,
    grid: Grid,
    out: StreamFacts,
    inp: StreamFacts,
    out_stamps: Consumer<OutStamp>,
    in_blocks: Consumer<InBlock>,
    origin: Arc<AtomicU64>,
    counters: Arc<Counters>,
    /// Output stamps kept (a capacity set at the start; more are counted, not kept).
    outs: Vec<OutStamp>,
    /// Input calls kept: (first frame, end frame, ns).
    ins: Vec<(u64, u64, u64)>,
    stamps_unkept: u64,
    /// The input, [`TAKE_CHANNELS`] interleaved, from `first_in`.
    input: Vec<f32>,
    first_in: Option<u64>,
    next_in: u64,
    input_unkept: u64,
    gaps: Vec<Gap>,
    gap_frames: u64,
    gaps_unlisted: u64,
    went_back: u64,
    last_out: Option<u64>,
    level: (f32, f64, u64),
}

impl Recorder {
    /// A recorder for `settings`, over the callbacks' ends. Everything it keeps is allocated here, for the whole
    /// session, so `pump` never allocates.
    pub fn new(
        settings: Settings,
        wiring: Wiring,
        out: StreamFacts,
        inp: StreamFacts,
    ) -> Result<Recorder, String> {
        let grid = Grid::new(&settings, out.rate)?;
        // The whole session in seconds, with room for the start, the device latencies and the wait for the end.
        let seconds = grid.frame(grid.beats()) as f64 / f64::from(out.rate) + 4.0;
        let calls = (seconds * f64::from(out.rate.max(inp.rate)) / 32.0) as usize;
        let frames = (seconds * f64::from(inp.rate)) as usize;
        Ok(Recorder {
            settings,
            grid,
            out,
            inp,
            out_stamps: wiring.out_stamps,
            in_blocks: wiring.in_blocks,
            origin: wiring.origin,
            counters: wiring.counters,
            outs: Vec::with_capacity(calls),
            ins: Vec::with_capacity(calls),
            stamps_unkept: 0,
            input: Vec::with_capacity(frames * TAKE_CHANNELS),
            first_in: None,
            next_in: 0,
            input_unkept: 0,
            gaps: Vec::with_capacity(GAPS_LISTED),
            gap_frames: 0,
            gaps_unlisted: 0,
            went_back: 0,
            last_out: None,
            level: (0.0, 0.0, 0),
        })
    }

    /// Take everything the callbacks have handed over. Call it often (every few milliseconds): the input ring holds
    /// about a second. Never allocates, never blocks.
    pub fn pump(&mut self) {
        while let Some(stamp) = self.out_stamps.pop() {
            self.last_out = Some(stamp.frame + u64::from(stamp.frames));
            if self.outs.len() < self.outs.capacity() {
                self.outs.push(stamp);
            } else {
                self.stamps_unkept += 1;
            }
        }
        while let Some(block) = self.in_blocks.pop() {
            self.lay_down(&block);
        }
    }

    fn lay_down(&mut self, b: &InBlock) {
        let frames = u64::from(b.frames);
        let expected = *self.first_in.get_or_insert(b.frame) + self.held();
        let mut skip = 0;
        if b.frame > expected {
            let missing = b.frame - expected;
            self.gap_frames += missing;
            if self.gaps.len() < self.gaps.capacity() {
                self.gaps.push(Gap {
                    at: expected,
                    frames: missing,
                    device_lost: b.lost.min(missing),
                });
            } else {
                self.gaps_unlisted += 1;
            }
            self.keep(None, missing as usize);
        } else if b.frame < expected {
            // The device's frame count went back: what overlaps is already laid down.
            self.went_back += 1;
            skip = (expected - b.frame).min(frames);
        }
        let n = (frames - skip) as usize;
        let from = skip as usize * TAKE_CHANNELS;
        self.keep(Some(&b.samples[from..from + n * TAKE_CHANNELS]), n);
        self.next_in = b.frame + frames;
        let (peak, mean_square) =
            cantrips::meter::peak_and_mean_square(&b.samples[..frames as usize * TAKE_CHANNELS]);
        self.level.0 = self.level.0.max(peak);
        self.level.1 += f64::from(mean_square) * frames as f64;
        self.level.2 += frames;
        let room = self.ins.len() < self.ins.capacity();
        match self.ins.last_mut() {
            // A long call split into blocks: one call, one time.
            Some(last) if last.2 == b.ns && last.1 == b.frame => last.1 += frames,
            _ if room => self.ins.push((b.frame, b.frame + frames, b.ns)),
            _ => self.stamps_unkept += 1,
        }
    }

    /// Frames laid down so far.
    fn held(&self) -> u64 {
        (self.input.len() / TAKE_CHANNELS) as u64 + self.input_unkept
    }

    /// Lay down `n` frames: `samples`, or silence.
    fn keep(&mut self, samples: Option<&[f32]>, n: usize) {
        let room = (self.input.capacity() - self.input.len()) / TAKE_CHANNELS;
        let kept = n.min(room);
        match samples {
            Some(s) => self.input.extend_from_slice(&s[..kept * TAKE_CHANNELS]),
            None => self
                .input
                .resize(self.input.len() + kept * TAKE_CHANNELS, 0.0),
        }
        self.input_unkept += (n - kept) as u64;
    }

    /// The input's peak and RMS (linear, 0 to 1) since the last call, and the frames they cover.
    pub fn level(&mut self) -> (f32, f32, u64) {
        let (peak, sum, n) = std::mem::take(&mut self.level);
        let rms = if n == 0 {
            0.0
        } else {
            (sum / n as f64).sqrt() as f32
        };
        (peak, rms, n)
    }

    /// The output device frame of the first beat, once the player has started.
    pub fn origin(&self) -> Option<u64> {
        match self.origin.load(Ordering::Acquire) {
            NO_ORIGIN => None,
            o => Some(o),
        }
    }

    /// Where the session is, by the output frames played so far.
    pub fn phase(&self) -> Phase {
        let (Some(origin), Some(played)) = (self.origin(), self.last_out) else {
            return Phase::Starting;
        };
        let at = played.saturating_sub(origin);
        let downbeat = self.grid.frame(self.settings.count_in_beats());
        let end = self.grid.frame(self.grid.beats());
        let rate = f64::from(self.out.rate);
        if at < downbeat {
            let beat = (0..self.settings.count_in_beats())
                .take_while(|&k| self.grid.frame(k) <= at)
                .count();
            Phase::CountIn(beat, self.settings.count_in_beats())
        } else if at < end {
            Phase::Recording(
                (at - downbeat) as f64 / rate,
                (end - downbeat) as f64 / rate,
            )
        } else {
            Phase::Played
        }
    }

    /// Line the input up with the output, from the calls seen so far around the downbeat.
    pub fn align(&self) -> Result<Alignment, String> {
        let origin = self.origin().ok_or("the output never started")?;
        let downbeat = origin + self.grid.frame(self.settings.count_in_beats());
        let (out_rate, in_rate) = (f64::from(self.out.rate), f64::from(self.inp.rate));
        let ns_out = 1e9 / out_rate;
        let ns_in = 1e9 / in_rate;
        // 1. The output line: the earliest (call start − frame time) over calls near the downbeat.
        let near = |frame: u64| frame.abs_diff(downbeat) as f64 <= WINDOW_S * out_rate;
        let (out_line, out_spread, out_calls) = earliest(
            self.outs
                .iter()
                .filter(|s| near(s.frame))
                .map(|s| s.ns as f64 - s.frame as f64 * ns_out),
        )
        .ok_or("no output call near the downbeat")?;
        let heard = out_line + (downbeat as f64 + f64::from(self.out.latency_frames)) * ns_out;
        // 2. The input line, over calls near that moment.
        let near = |ns: u64| (ns as f64 - heard).abs() <= WINDOW_S * 1e9;
        let (in_line, in_spread, in_calls) =
            earliest(self.ins.iter().filter(|c| near(c.2)).map(|c| {
                let at = if self.inp.capture_time { c.0 } else { c.1 };
                c.2 as f64 - at as f64 * ns_in
            }))
            .ok_or("no input call near the downbeat")?;
        let in_latency = if self.inp.capture_time {
            0
        } else {
            self.inp.latency_frames
        };
        // 3. The input frame captured when the downbeat was heard.
        let start = ((heard - in_line) / ns_in + f64::from(in_latency)).round();
        if start < 0.0 {
            return Err("the downbeat came before the input's first frame".into());
        }
        Ok(Alignment {
            downbeat,
            start: start as u64,
            out_latency: self.out.latency_frames,
            in_latency,
            out_calls,
            out_spread: out_spread / ns_out,
            in_calls,
            in_spread: in_spread / ns_in,
        })
    }

    /// The take's length in input frames: the recorded bars, at the input's rate.
    pub fn take_frames(&self) -> u64 {
        let bars =
            self.grid.frame(self.grid.beats()) - self.grid.frame(self.settings.count_in_beats());
        (u128::from(bars) * u128::from(self.inp.rate) / u128::from(self.out.rate)) as u64
    }

    /// Whether the input has passed the end of the take lined up as `a`.
    pub fn has_take(&self, a: &Alignment) -> bool {
        self.first_in.is_some() && self.next_in >= a.start + self.take_frames()
    }

    /// The take lined up as `a`.
    pub fn take(&self, a: &Alignment) -> Result<Take, String> {
        let first = self.first_in.ok_or("no input arrived")?;
        if a.start < first {
            return Err(format!(
                "the input started {} frames after the downbeat",
                first - a.start
            ));
        }
        if !self.has_take(a) {
            return Err("the input has not reached the end of the take".into());
        }
        if self.input_unkept > 0 {
            return Err(format!(
                "{} input frames did not fit in memory",
                self.input_unkept
            ));
        }
        let (from, len) = ((a.start - first) as usize, self.take_frames() as usize);
        let interleaved = &self.input[from * TAKE_CHANNELS..(from + len) * TAKE_CHANNELS];
        let channels = (0..TAKE_CHANNELS)
            .map(|c| {
                interleaved
                    .iter()
                    .skip(c)
                    .step_by(TAKE_CHANNELS)
                    .copied()
                    .collect()
            })
            .collect();
        let (begin, end) = (a.start, a.start + len as u64);
        let gaps = self
            .gaps
            .iter()
            .filter(|g| g.at < end && g.at + g.frames > begin)
            .map(|g| {
                let from = g.at.max(begin);
                (from - begin, (g.at + g.frames).min(end) - from)
            })
            .collect();
        Ok(Take {
            channels,
            rate: self.inp.rate,
            gaps,
        })
    }

    /// Every gap in the input, as listed (see [`Recorder::gaps_unlisted`]).
    pub fn gaps(&self) -> &[Gap] {
        &self.gaps
    }

    /// Frames missing from the input, in all its gaps.
    pub fn gap_frames(&self) -> u64 {
        self.gap_frames
    }

    /// Gaps counted in [`Recorder::gap_frames`] but not listed.
    pub fn gaps_unlisted(&self) -> u64 {
        self.gaps_unlisted
    }

    /// Times the input's device frame went back.
    pub fn went_back(&self) -> u64 {
        self.went_back
    }

    /// Call stamps not kept for lack of room.
    pub fn stamps_unkept(&self) -> u64 {
        self.stamps_unkept
    }

    /// The callbacks' counts.
    pub fn counters(&self) -> &Counters {
        &self.counters
    }

    /// The reference the take should equal with an ideal loop from output to input: each click pasted at its beat,
    /// from the downbeat, for the take's length (both rates equal).
    pub fn reference(&self) -> Vec<f32> {
        let clicks = Clicks::new(self.out.rate);
        let downbeat = self.grid.frame(self.settings.count_in_beats());
        let mut out = vec![0.0f32; self.take_frames() as usize];
        for k in self.settings.count_in_beats()..self.grid.beats() {
            let at = (self.grid.frame(k) - downbeat) as usize;
            for (i, s) in clicks.of(self.grid.accented(k)).iter().enumerate() {
                if let Some(o) = out.get_mut(at + i) {
                    *o += s;
                }
            }
        }
        out
    }
}

/// The earliest of `values`, how far the average is above it, and how many there were.
fn earliest(values: impl Iterator<Item = f64>) -> Option<(f64, f64, usize)> {
    let (mut min, mut sum, mut n) = (f64::INFINITY, 0.0, 0usize);
    for v in values {
        min = min.min(v);
        sum += v;
        n += 1;
    }
    (n > 0).then(|| (min, sum / n as f64 - min, n))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_earliest_call_is_the_line_and_the_rest_are_its_spread() {
        let (line, spread, n) = earliest([10.0, 12.0, 14.0].into_iter()).unwrap();
        assert_eq!((line, spread, n), (10.0, 2.0, 3));
        assert!(earliest(std::iter::empty()).is_none());
    }
}
