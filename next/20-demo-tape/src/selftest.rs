//! The self-test: a whole session with no audio device and nobody playing, and proof of where every take lies.
//!
//! What comes in is made up here, so the test knows every sample that must be in a take.
//!
//! 1. **One clock**, as in a browser: 128 frames a call, the input in the same call as the output. A "file" goes in
//!    so that its first frame arrives `late` frames after the downbeat. The take must be the file, and the saved four
//!    bars must be the file again with the beat turned off: frame by frame, at two sample rates and five values of
//!    `late`. Three calls without an input must be 384 frames of silence, with everything after them in its place.
//! 2. **Two clocks**, as with a sound card: an output and an input with periods of their own, frame counts that
//!    begin anywhere, and latencies. What the loudspeaker plays comes back into the input, so the take must be the
//!    beat itself, to the bit. Calls that come late, a latency the device hides, a call the device loses and a control
//!    side that stalls are each a case.
//! 3. **What is saved is what is heard**, to the bit, and the size of a call has no say in the sound.
//! 4. **Nothing asks for memory** once the tape is made: not the callbacks and not the control side.

use std::sync::Arc;

use aethergate::align::StreamFacts;
use aethergate::runner::Runner;
use aethergate::{DeviceId, Direction, Granted, IoTime, Offline, SampleFormat};
use blueprint_testkit::{
    AllocWatch, Outcome, Report, as_callback, check_fingerprint, check_identical, check_noticed,
};
use cantrips::gain::db_to_gain;

use crate::beat::{Beat, TEMPO, melody};
use crate::player::{
    Counters, Duplex, FADE_SECONDS, LEVELS, Mix, Order, RISE_SECONDS, SLOTS, parts,
};
use crate::tape::{Lineup, State, Tape, place};

/// A browser's call.
const QUANTUM: usize = 128;
/// The beat off, the first take as it is, in the middle.
const TAKE_ALONE: Mix = Mix {
    chosen: Some(0),
    take_db: 0.0,
    pan: 0.0,
    beat_db: LEVELS.0,
};

type Scenario = fn(&mut Report) -> Result<(), String>;

/// Run every scenario and return the report.
pub fn run() -> Report {
    let scenarios: [(&str, Scenario); 9] = [
        ("one clock", one_clock),
        ("lost input", lost_input),
        ("stop while it records", stop_while_it_records),
        ("two clocks", two_clocks),
        ("the mix", the_mix),
        ("saved is heard", saved_is_heard),
        ("block sizes", block_sizes),
        ("refusals", refusals),
        ("allocations", allocations),
    ];
    let mut report = Report::new();
    for (name, scenario) in scenarios {
        if let Err(error) = scenario(&mut report) {
            report.check(name, Err(format!("could not run: {error}")));
        }
    }
    report
}

/// A sound that no instrument makes: every sample another number, each one a whole step of a 24-bit file, and none of
/// them silent. A take that is off by one frame anywhere is another list of numbers.
fn file(frames: usize, seed: u32) -> Vec<f32> {
    let mut state = seed;
    (0..frames)
        .map(|_| {
            state = state.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            let step = (state >> 10) as i32 - (1 << 21);
            (if step == 0 { 1 } else { step }) as f32 / 8_388_608.0
        })
        .collect()
}

/// The file as a take plays it: the same, but for the fades over its first three milliseconds and its last ten.
fn faded(file: &[f32], rate: u32) -> Vec<f32> {
    let rise = (RISE_SECONDS * rate as f32) as usize;
    let fade = (FADE_SECONDS * rate as f32) as usize;
    let last = file.len() - 1;
    let level = |at: usize| {
        let up = if at < rise {
            (at as f32 + 0.5) / rise as f32
        } else {
            1.0
        };
        let down = if last - at < fade {
            ((last - at) as f32 + 0.5) / fade as f32
        } else {
            1.0
        };
        up * down
    };
    file.iter()
        .enumerate()
        .map(|(at, x)| x * level(at))
        .collect()
}

/// One stream with the input in the output's call, as a browser has it.
struct Worklet {
    runner: Runner,
    tape: Tape,
    /// The frame of the next call.
    now: u64,
    /// What goes in: a sound and the frame its first sample arrives on.
    source: Option<(Vec<f32>, u64)>,
    /// Calls from this frame up to that one bring no input.
    absent: (u64, u64),
    /// Everything that came out, interleaved. Its room is made at the start.
    out: Vec<f32>,
    input: [f32; 2 * QUANTUM],
}

impl Worklet {
    fn new(rate: u32, tempo: f32, seconds: usize) -> Result<Worklet, String> {
        let beat = Arc::new(Beat::new(rate, tempo)?);
        let (player, capture, ends) = parts(beat.clone(), None)?;
        let granted = Granted::new(
            DeviceId("worklet".into()),
            Direction::Output,
            rate,
            QUANTUM as u32,
            2,
            SampleFormat::F32,
        );
        Ok(Worklet {
            runner: Runner::new(Box::new(Duplex { player, capture }), &granted, None),
            tape: Tape::new(beat, ends, Lineup::OneClock),
            now: 0,
            source: None,
            absent: (0, 0),
            out: Vec::with_capacity(2 * seconds * rate as usize),
            input: [0.0; 2 * QUANTUM],
        })
    }

    /// One call, and the control side after it.
    fn call(&mut self) {
        for (i, pair) in self.input.as_chunks_mut::<2>().0.iter_mut().enumerate() {
            let frame = self.now + i as u64;
            let sample = self
                .source
                .as_ref()
                .and_then(|(sound, at)| sound.get(frame.checked_sub(*at)? as usize))
                .copied()
                .unwrap_or(0.0);
            pair.fill(sample);
        }
        let there = !(self.absent.0..self.absent.1).contains(&self.now);
        let input: &[f32] = if there { &self.input } else { &[] };
        let from = self.out.len();
        if from + 2 * QUANTUM <= self.out.capacity() {
            self.out.resize(from + 2 * QUANTUM, 0.0);
        }
        let mut scratch = [0.0; 2 * QUANTUM];
        let out = self
            .out
            .get_mut(from..)
            .filter(|out| !out.is_empty())
            .unwrap_or(&mut scratch);
        let (runner, time) = (&mut self.runner, IoTime::new(self.now, 0, 0));
        as_callback(|| runner.run(QUANTUM, out, input, time));
        self.now += QUANTUM as u64;
        self.tape.pump();
    }

    fn run_to(&mut self, frame: u64) {
        while self.now < frame {
            self.call();
        }
    }

    /// Record into `slot` from the next call on. Returns the frame of the downbeat.
    fn record(&mut self, slot: usize, late: i64) -> Result<u64, String> {
        self.tape.record(slot, late, Some(self.now))?;
        Ok(self.now + self.tape.beat().count_in.frames() as u64)
    }

    /// One side of what came out, from a frame on.
    fn left(&self, from: u64, frames: usize) -> Vec<f32> {
        self.out[2 * from as usize..]
            .iter()
            .step_by(2)
            .take(frames)
            .copied()
            .collect()
    }
}

fn one_clock(report: &mut Report) -> Result<(), String> {
    for rate in [44_100, 48_000] {
        for late in [0, 1, 127, 128, 5_000] {
            let mut page = Worklet::new(rate, TEMPO, 1)?;
            let frames = page.tape.frames();
            let file = file(frames, rate + late);
            page.tape.mix(TAKE_ALONE)?;
            page.run_to(10 * QUANTUM as u64);
            // Facts of two streams, told to a tape with one clock: nothing comes of it.
            let facts = StreamFacts {
                rate,
                latency_frames: 480,
                capture_time: false,
            };
            page.tape.facts(facts, facts);
            let downbeat = page.record(0, i64::from(late))?;
            page.source = Some((file.clone(), downbeat + u64::from(late)));
            let mut states = vec![page.tape.state(page.now)];
            let end = downbeat + u64::from(late) + frames as u64;
            while page.now < end + 4 * QUANTUM as u64 && page.tape.recording().is_some() {
                page.call();
                let state = page.tape.state(page.now - 1);
                if states.last() != Some(&state) {
                    states.push(state);
                }
            }
            let name = format!("one clock: {rate} Hz, late by {late}");
            // The take is complete with the call that brings its last frame.
            let on_time = page.now == end.div_ceil(QUANTUM as u64) * QUANTUM as u64;
            let take = page.tape.take(0).ok_or("there is no take")?;
            let outcome = check_identical(take, &file).and_then(|same| {
                let order = [State::CountIn, State::Records, State::Plays];
                if !on_time || states != order || page.tape.lost() != 0 {
                    return Err(format!(
                        "complete at frame {} and not at {end}, through {states:?}, {} lost",
                        page.now,
                        page.tape.lost()
                    ));
                }
                Ok(format!("the take is the file, {same}"))
            });
            report.check(format!("{name}: the take"), outcome);
            let saved = page.tape.mixdown()?;
            let heard = faded(&file, rate);
            let outcome = check_identical(&saved.left, &heard)
                .and_then(|_| check_identical(&saved.right, &heard))
                .and_then(|same| {
                    // From three milliseconds on, and up to the last ten, nothing was done to the file at all.
                    let (rise, fade) = (rate as usize * 3 / 1000, rate as usize / 100);
                    let untouched = rise..frames - fade;
                    check_identical(&saved.left[untouched.clone()], &file[untouched]).map(|_| {
                        format!("with the beat off, the saved four bars are the file: {same}")
                    })
                });
            report.check(format!("{name}: saved"), outcome);
        }
    }
    // The deliberate break: a take laid down one call late is another list of numbers.
    let mut page = Worklet::new(48_000, TEMPO, 1)?;
    let file = file(page.tape.frames(), 7);
    let downbeat = page.record(0, 0)?;
    page.source = Some((file.clone(), downbeat + QUANTUM as u64));
    page.run_to(downbeat + file.len() as u64 + 2 * QUANTUM as u64);
    let take = page.tape.take(0).ok_or("there is no take")?;
    report.check(
        "one clock: a take that lies one call late is noticed",
        check_noticed(check_identical(take, &file)),
    );
    Ok(())
}

fn lost_input(report: &mut Report) -> Result<(), String> {
    // At 120 beats a minute the downbeat is on the first frame of a call.
    let mut page = Worklet::new(48_000, 120.0, 1)?;
    let frames = page.tape.frames();
    let file = file(frames, 3);
    let downbeat = page.record(0, 0)?;
    page.source = Some((file.clone(), downbeat));
    // Three calls in the take bring nothing.
    let gone = downbeat + 1_000 * QUANTUM as u64;
    page.absent = (gone, gone + 3 * QUANTUM as u64);
    page.run_to(gone + 2 * QUANTUM as u64);
    let meanwhile = page.tape.lost();
    page.run_to(gone + 10 * QUANTUM as u64);
    let after = page.tape.lost();
    // And so do the last two of it, and one more.
    let end = downbeat + frames as u64;
    page.absent = (end - 2 * QUANTUM as u64, end + QUANTUM as u64);
    page.run_to(end);
    let over = page.tape.recording().is_none();
    let mut with_holes = file.clone();
    with_holes[1_000 * QUANTUM..1_003 * QUANTUM].fill(0.0);
    with_holes[frames - 2 * QUANTUM..].fill(0.0);
    let mut whole = page.tape.take(0).ok_or("there is no take")?.to_vec();
    whole.resize(frames, 0.0);
    let outcome = check_identical(&whole, &with_holes).and_then(|same| {
        let counts = (meanwhile, after, page.tape.lost());
        if counts != (256, 384, 640) || !over {
            return Err(format!("{counts:?} frames lost, over: {over}"));
        }
        Ok(format!(
            "384 frames of silence and everything after them in place, {same}; counted as they go by"
        ))
    });
    report.check("lost input: three calls without an input", outcome);
    report.check(
        "lost input: without an input at its end the take is over on time all the same",
        if over {
            Ok("256 more frames of silence".into())
        } else {
            Err("it still records".into())
        },
    );
    // What is no number does not get into a take.
    let mut page = Worklet::new(48_000, 120.0, 1)?;
    let mut bad = file.clone();
    (bad[10], bad[11], bad[12]) = (f32::NAN, f32::INFINITY, f32::NEG_INFINITY);
    let downbeat = page.record(0, 0)?;
    page.source = Some((bad, downbeat));
    page.run_to(downbeat + frames as u64 + QUANTUM as u64);
    let mut clean = file.clone();
    clean[10..13].fill(0.0);
    let counted = Counters::read(&page.tape.counters().in_bad_samples);
    let take = page.tape.take(0).ok_or("there is no take")?;
    let outcome = check_identical(take, &clean).and_then(|_| {
        // The made-up input has two channels, and the first is heard.
        if counted == 3 {
            Ok("three samples are silence, and counted".into())
        } else {
            Err(format!("{counted} counted"))
        }
    });
    report.check("lost input: a sample that is no number is silence", outcome);
    // Nor into a take that comes from a file. The second one lies in the second piece that is laid down.
    let mut page = Worklet::new(48_000, 120.0, 1)?;
    let mut bad = file[..3_000].to_vec();
    (bad[10], bad[2_000]) = (f32::NAN, f32::NEG_INFINITY);
    page.tape.put(1, &bad)?;
    (bad[10], bad[2_000]) = (0.0, 0.0);
    let take = page.tape.take(1).ok_or("there is no take")?;
    report.check(
        "lost input: a sample of a file that is no number is silence",
        check_identical(take, &bad),
    );
    Ok(())
}

fn stop_while_it_records(report: &mut Report) -> Result<(), String> {
    let mut page = Worklet::new(48_000, TEMPO, 1)?;
    let frames = page.tape.frames();
    let file = file(frames, 5);
    let downbeat = page.record(1, 0)?;
    page.source = Some((file.clone(), downbeat));
    page.run_to(downbeat - QUANTUM as u64);
    page.tape.stop()?;
    page.run_to(downbeat + 10 * QUANTUM as u64);
    report.check(
        "stop while it records: before the downbeat it leaves nothing",
        if page.tape.take(1).is_none()
            && page.tape.fresh().is_none()
            && page.tape.state(page.now) == State::Rest
        {
            Ok("no take".into())
        } else {
            Err("something is there".into())
        },
    );
    let downbeat = page.record(1, 0)?;
    page.source = Some((file.clone(), downbeat));
    let kept = 50 * QUANTUM + (QUANTUM - (downbeat % QUANTUM as u64) as usize) % QUANTUM;
    page.run_to(downbeat + kept as u64);
    // The page takes the samples as they come.
    let mut drawn = Vec::new();
    while let Some(fresh) = page.tape.fresh() {
        if fresh.samples.is_empty() {
            break;
        }
        if fresh.at != drawn.len() || fresh.slot != 1 {
            return Err(format!(
                "fresh samples at {} after {}",
                fresh.at,
                drawn.len()
            ));
        }
        drawn.extend_from_slice(fresh.samples);
    }
    page.tape.stop()?;
    let last = page
        .tape
        .fresh()
        .is_some_and(|fresh| fresh.complete && fresh.samples.is_empty());
    let take = page.tape.take(1).ok_or("there is no take")?;
    let outcome = check_identical(take, &file[..kept]).and_then(|same| {
        if drawn != file[..kept] || !last {
            return Err("the samples that were reported as they came are not the take".into());
        }
        Ok(format!(
            "what was there from the downbeat on is the take, {same}"
        ))
    });
    report.check("stop while it records: after the downbeat", outcome);
    // Such a take plays: it falls over its own last ten milliseconds, so it does not end with a click, and the rest
    // of the four bars is silence.
    page.tape.mix(Mix {
        chosen: Some(1),
        ..TAKE_ALONE
    })?;
    let saved = page.tape.mixdown()?;
    let mut heard = faded(&file[..kept], 48_000);
    heard.resize(frames, 0.0);
    report.check(
        "stop while it records: the take fades where it ends, and the rest is silence",
        check_identical(&saved.left, &heard),
    );
    Ok(())
}

/// How two simulated devices behave. All times are in frames on one timeline.
#[derive(Clone, Copy)]
struct Wiring {
    out_period: u64,
    in_period: u64,
    /// The device frame counts at the first call.
    out_base: u64,
    in_base: u64,
    /// When each device starts.
    out_t0: u64,
    in_t0: u64,
    /// The device latencies, as the grants report them.
    out_device: u64,
    in_device: u64,
    /// Latency of the output that nothing reports.
    hidden: u64,
    /// The output's device latency as its grant says it at open, where that is not yet the true one. A device knows
    /// how long sound waits in it only after it has run for a while.
    opened: Option<u64>,
    /// The moment of the timeline from which the output's grant says the true latency.
    settles: u64,
    /// Input calls in this range of the timeline do not come: the device gives nothing.
    deaf: (u64, u64),
    /// Output call `k` begins `late_out(k)` frames after it should, input call `k` `late_in(k)`.
    late_out: fn(u64) -> u64,
    late_in: fn(u64) -> u64,
    /// The device loses the input call with this number.
    lose: Option<u64>,
    /// Input calls in this range of the timeline find the control side not looking.
    stall: (u64, u64),
}

const RATE: u32 = 48_000;
const WIRING: Wiring = Wiring {
    out_period: 256,
    in_period: 480,
    out_base: 3_000_017,
    in_base: 77_777,
    out_t0: 10_000,
    in_t0: 2_000,
    out_device: 96,
    in_device: 64,
    hidden: 0,
    opened: None,
    settles: 0,
    deaf: (0, 0),
    late_out: |_| 0,
    late_in: |_| 0,
    lose: None,
    stall: (0, 0),
};

/// A session against two simulated devices in a room: what the output plays, the input hears.
struct Devices {
    w: Wiring,
    out: Runner,
    inp: Runner,
    tape: Tape,
    /// The streams' facts as their grants say them when a take is over, and as they said them at open.
    now: (StreamFacts, StreamFacts),
    then: (StreamFacts, StreamFacts),
    /// The output's left side, by output frame from the first call.
    played: Vec<f32>,
    out_buf: Vec<f32>,
    in_buf: Vec<f32>,
    out_k: u64,
    in_k: u64,
}

fn ns(frames: u64) -> u64 {
    (u128::from(frames) * 1_000_000_000 / u128::from(RATE)) as u64
}

impl Devices {
    fn new(w: Wiring, seconds: usize) -> Result<Devices, String> {
        let beat = Arc::new(Beat::new(RATE, 120.0)?);
        let (player, capture, ends) = parts(beat.clone(), Some(crate::player::Clock::Host))?;
        let mut go = Granted::new(
            DeviceId("sim-out".into()),
            Direction::Output,
            RATE,
            w.out_period as u32,
            2,
            SampleFormat::F32,
        );
        go.latency.buffer_frames = Some(w.out_period as u32);
        go.latency.output_device_frames = Some(w.out_device as u32);
        let mut gi = Granted::new(
            DeviceId("sim-in".into()),
            Direction::Input,
            RATE,
            w.in_period as u32,
            1,
            SampleFormat::F32,
        );
        gi.latency.input_device_frames = Some(w.in_device as u32);
        let now = (StreamFacts::output(&go), StreamFacts::input(&gi, false));
        // At open the output's grant may say less than it does later.
        let mut early = go.clone();
        early.latency.output_device_frames = Some(w.opened.unwrap_or(w.out_device) as u32);
        let then = (StreamFacts::output(&early), now.1);
        let lineup = Lineup::TwoClocks {
            output: then.0,
            input: then.1,
        };
        Ok(Devices {
            w,
            out: Runner::new(Box::new(player), &go, None),
            inp: Runner::new(Box::new(capture), &gi, None),
            tape: Tape::new(beat, ends, lineup),
            now,
            then,
            played: Vec::with_capacity(seconds * RATE as usize),
            out_buf: vec![0.0; w.out_period as usize * 2],
            in_buf: vec![0.0; w.in_period as usize],
            out_k: 0,
            in_k: 0,
        })
    }

    /// When output call `k` begins, and input call `k`: when its last frame is in, and the device's latency later.
    fn out_call(&self, k: u64) -> u64 {
        self.w.out_t0 + k * self.w.out_period
    }
    fn in_call(&self, k: u64) -> u64 {
        self.w.in_t0 + (k + 1) * self.w.in_period + self.w.in_device
    }

    /// The output sample that sounds at a moment.
    fn sounding(&self, t: u64) -> f32 {
        let lag = self.w.out_t0 + self.w.out_period + self.w.out_device + self.w.hidden;
        t.checked_sub(lag)
            .and_then(|i| self.played.get(i as usize))
            .copied()
            .unwrap_or(0.0)
    }

    /// Run until the input has reached a moment.
    fn run_to(&mut self, until: u64) {
        while self.in_call(self.in_k) <= until {
            if self.out_call(self.out_k) <= self.in_call(self.in_k) {
                let k = self.out_k;
                let late = (self.w.late_out)(k);
                let time = IoTime::new(
                    self.w.out_base + k * self.w.out_period,
                    ns(self.out_call(k) + late),
                    0,
                );
                let frames = self.w.out_period as usize;
                let (out, buf) = (&mut self.out, &mut self.out_buf);
                as_callback(|| out.run(frames, buf, &[], time));
                if self.played.len() + frames <= self.played.capacity() {
                    self.played.extend(self.out_buf.iter().step_by(2));
                }
                self.out_k += 1;
                continue;
            }
            let k = self.in_k;
            self.in_k += 1;
            let period = self.w.in_period;
            if self.w.lose == Some(k) {
                continue;
            }
            if (self.w.deaf.0..self.w.deaf.1).contains(&self.in_call(k)) {
                self.look();
                continue;
            }
            for i in 0..period {
                self.in_buf[i as usize] = self.sounding(self.w.in_t0 + k * period + i);
            }
            let late = (self.w.late_in)(k);
            let mut time = IoTime::new(self.w.in_base + k * period, ns(self.in_call(k) + late), 0);
            if self.w.lose == Some(k.wrapping_sub(1)) {
                time = time.after_losing(period);
            }
            let (inp, buf) = (&mut self.inp, &self.in_buf);
            as_callback(|| inp.run(period as usize, &mut [], buf, time));
            if !(self.w.stall.0..self.w.stall.1).contains(&self.in_call(k)) {
                self.look();
            }
        }
    }

    /// What the control side does every few milliseconds: take in what the callbacks handed over, and when a take's
    /// last frame has been played, read the streams' facts as they are then and tell the tape.
    fn look(&mut self) {
        self.tape.pump();
        if self.tape.due() {
            // What the grants say at this moment.
            let settled = self.in_call(self.in_k) >= self.w.settles;
            let (output, input) = if settled { self.now } else { self.then };
            self.tape.facts(output, input);
        }
    }

    /// A second of both streams, then a recording into slot 0 until it is over. Returns the take.
    fn session(&mut self, late: i64) -> Result<Vec<f32>, String> {
        self.session_from(0, late)
    }

    /// The same, from a moment of the timeline on.
    fn session_from(&mut self, from: u64, late: i64) -> Result<Vec<f32>, String> {
        self.run_to(from + RATE as u64);
        self.tape.record(0, late, None)?;
        let bars = (self.tape.frames() + self.tape.beat().count_in.frames()) as u64;
        self.run_to(from + 2 * RATE as u64 + bars);
        if let Some(problem) = self.tape.problem() {
            return Err(problem);
        }
        if self.tape.recording().is_some() {
            return Err("the recording is not over".into());
        }
        let mut take = self.tape.take(0).ok_or("there is no take")?.to_vec();
        take.resize(self.tape.frames(), 0.0);
        Ok(take)
    }
}

fn two_clocks(report: &mut Report) -> Result<(), String> {
    let seconds = 14;
    let beat = Beat::new(RATE, 120.0)?.round.left;
    let mut devices = Devices::new(WIRING, seconds)?;
    let take = devices.session(0)?;
    report.check(
        "two clocks: the take is the beat that the loudspeaker played",
        check_identical(&take, &beat).and_then(|same| match devices.tape.lost() {
            0 => Ok(same),
            lost => Err(format!("{lost} frames are said to be lost")),
        }),
    );
    report.check(
        "two clocks: a take that lies one call late is noticed",
        check_noticed(check_identical(
            &take[WIRING.in_period as usize..],
            &beat[..beat.len() - 480],
        )),
    );

    // Some calls begin late, as on a busy machine. Never the same ones of both streams.
    let busy = Wiring {
        late_out: |k| if k % 7 == 3 { 180 } else { 0 },
        late_in: |k| if k % 5 == 1 { 300 } else { 0 },
        ..WIRING
    };
    let take = Devices::new(busy, seconds)?.session(0)?;
    report.check(
        "two clocks: calls that come late do not move the take",
        check_identical(&take, &beat),
    );

    // A latency that no device reports: the take is late by it, and `late` says so.
    let hiding = Wiring {
        hidden: 37,
        ..WIRING
    };
    let take = Devices::new(hiding, seconds)?.session(0)?;
    report.check(
        "two clocks: a latency that is not reported moves the take by as much",
        check_identical(&take[37..], &beat[..beat.len() - 37]),
    );
    let take = Devices::new(hiding, seconds)?.session(37)?;
    report.check(
        "two clocks: and with that number given as late, the take is the beat again",
        check_identical(&take, &beat),
    );

    // A device says how long sound waits in it only after it has run for a while: at open the grant says 96 frames,
    // and from the middle of the take on 1,266. The take is lined up at its end, by what is read then.
    let settling = Wiring {
        out_device: 1_266,
        opened: Some(96),
        settles: 6 * RATE as u64,
        ..WIRING
    };
    let take = Devices::new(settling, seconds)?.session(0)?;
    report.check(
        "two clocks: the devices are asked at the end of the take, and it is lined up by what they say then",
        check_identical(&take, &beat),
    );
    let stale = Wiring {
        settles: u64::MAX,
        ..settling
    };
    let take = Devices::new(stale, seconds)?.session(0)?;
    report.check(
        "two clocks: by the figure of the opening the take would be 1,170 frames off",
        check_identical(&take[1_170..], &beat[..beat.len() - 1_170]),
    );

    // Calls of 32 and 48 frames: 15,000 output calls from the count-in to the end of the take, more than are kept.
    // Those around the count-in's first frame must still be there when the take is lined up.
    let short = Wiring {
        out_period: 32,
        in_period: 48,
        ..WIRING
    };
    let take = Devices::new(short, seconds)?.session(0)?;
    report.check(
        "two clocks: with short calls the calls around the count-in are kept to the take's end",
        check_identical(&take, &beat),
    );

    // A second take on the same tape, when the first has been cleared: the input kept for the first is gone.
    let mut devices = Devices::new(WIRING, 2 * seconds)?;
    devices.session(0)?;
    devices.tape.clear(0)?;
    let take = devices.session_from(12 * RATE as u64, 0)?;
    report.check(
        "two clocks: a second take is cut out of its own input",
        check_identical(&take, &beat),
    );

    // Stopped two seconds into the take: what is there is lined up, by the facts told last, and kept.
    let mut devices = Devices::new(settling, seconds)?;
    devices.run_to(RATE as u64);
    devices.tape.record(0, 0, None)?;
    let lead = devices.tape.beat().count_in.frames() as u64;
    devices.run_to(3 * RATE as u64 + lead);
    devices.tape.facts(devices.now.0, devices.now.1);
    devices.tape.stop()?;
    let take = devices.tape.take(0).ok_or("there is no take")?;
    let seconds_kept = take.len() as f64 / f64::from(RATE);
    let outcome = if (1.9..2.0).contains(&seconds_kept) && devices.tape.lost() == 0 {
        check_identical(take, &beat[..take.len()])
            .map(|same| format!("{seconds_kept:.3} s of the beat, {same}"))
    } else {
        Err(format!(
            "{seconds_kept:.3} s were kept, {} frames lost",
            devices.tape.lost()
        ))
    };
    report.check(
        "two clocks: stopped in the take, what is there is kept in its place",
        outcome,
    );
    // Stopped in the count-in: nothing is kept, and nothing is wrong.
    let mut devices = Devices::new(WIRING, seconds)?;
    devices.run_to(RATE as u64);
    devices.tape.record(0, 0, None)?;
    devices.run_to(RATE as u64 + lead / 2);
    devices.tape.stop()?;
    let left = (
        devices.tape.take(0).map(<[f32]>::len),
        devices.tape.recording(),
        devices.tape.problem(),
    );
    report.check(
        "two clocks: stopped in the count-in, nothing is kept",
        if left == (None, None, None) {
            Ok("no take, no recording, no complaint".into())
        } else {
            Err(format!("{left:?}"))
        },
    );

    // An input that gives nothing until long after the count-in: the take cannot be lined up, and that is said.
    let deaf = Wiring {
        deaf: (0, 4 * RATE as u64),
        ..WIRING
    };
    let mut devices = Devices::new(deaf, seconds)?;
    let said = devices.session(0);
    let words =
        "the take could not be lined up: no input call within a second of the moment it was heard";
    report.check(
        "two clocks: an input that gives nothing around the count-in",
        match said {
            Err(said) if said == words && devices.tape.recording().is_none() => Ok(said),
            other => Err(format!("{:?}", other.map(|take| take.len()))),
        },
    );

    // The device loses one input call in the take: 480 frames.
    let k = (WIRING.out_t0 + 4 * RATE as u64) / WIRING.in_period;
    let losing = Wiring {
        lose: Some(k),
        ..WIRING
    };
    let mut devices = Devices::new(losing, seconds)?;
    let take = devices.session(0)?;
    let silent: Vec<usize> = (0..take.len())
        .filter(|i| take[*i] == 0.0 && beat[*i] != 0.0)
        .collect();
    let mut holed = beat.clone();
    if let (Some(first), Some(last)) = (silent.first(), silent.last()) {
        holed[*first..=*last].fill(0.0);
    }
    let outcome = check_identical(&take, &holed).and_then(|same| {
        let lost = devices.tape.lost();
        if lost != 480 || silent.len() > 480 {
            return Err(format!("{lost} lost, {} frames silent", silent.len()));
        }
        Ok(format!(
            "480 frames of silence, everything after them in place, {same}"
        ))
    });
    report.check("two clocks: a call that the device loses", outcome);

    // The control side does not look for a second: the ring fills, and what did not fit is counted.
    let from = WIRING.out_t0 + 4 * RATE as u64;
    let stalled = Wiring {
        stall: (from, from + RATE as u64),
        ..WIRING
    };
    let mut devices = Devices::new(stalled, seconds)?;
    let take = devices.session(0)?;
    let dropped = Counters::read(&devices.tape.counters().in_dropped_frames);
    let silent = (0..take.len()).filter(|i| take[*i] != beat[*i]).count() as u64;
    let outcome = if dropped > 0 && devices.tape.lost() == dropped && silent <= dropped {
        let after = take.len() - RATE as usize;
        check_identical(&take[after..], &beat[after..]).map(|_| {
            format!("{dropped} frames did not fit and are silence; what came after is in place")
        })
    } else {
        Err(format!(
            "{dropped} dropped, {} lost, {silent} differ",
            devices.tape.lost()
        ))
    };
    report.check("two clocks: a control side that stalls", outcome);
    Ok(())
}

/// The player alone, with these orders, in calls of these sizes: `frames` frames of both sides.
fn render(
    beat: &Arc<Beat>,
    orders: Vec<Order>,
    sizes: &[usize],
    frames: usize,
) -> Result<Vec<f32>, String> {
    let (player, _, mut ends) = parts(beat.clone(), None)?;
    for order in orders {
        ends.orders.push(order).map_err(|_| "too many orders")?;
    }
    let most = sizes.iter().copied().max().unwrap_or(1);
    let mut offline = Offline::new(beat.rate, 2, most as u32, Box::new(player));
    let mut out = vec![0.0; 2 * frames];
    let (mut done, mut turn) = (0, 0);
    while done < frames {
        let n = sizes[turn % sizes.len()].min(frames - done);
        let block = &mut out[2 * done..2 * (done + n)];
        as_callback(|| offline.render(block));
        (done, turn) = (done + n, turn + 1);
    }
    Ok(out)
}

fn sides(both: &[f32]) -> (Vec<f32>, Vec<f32>) {
    (
        both.iter().step_by(2).copied().collect(),
        both.iter().skip(1).step_by(2).copied().collect(),
    )
}

fn the_mix(report: &mut Report) -> Result<(), String> {
    let beat = Arc::new(Beat::new(RATE, TEMPO)?);
    let frames = beat.round.frames();
    let (_, _, ends) = parts(beat.clone(), None)?;
    let mut tape = Tape::new(beat.clone(), ends, Lineup::OneClock);
    let file = file(frames, 11);
    tape.put(0, &file)?;
    let heard = faded(&file, RATE);

    // The beat alone is the beat, and with the take it is their sum.
    tape.mix(Mix {
        chosen: None,
        ..Mix::START
    })?;
    let alone = tape.mixdown()?;
    report.check(
        "the mix: the beat alone at 0 dB is the beat, to the bit",
        check_identical(&alone.left, &beat.round.left)
            .and_then(|_| check_identical(&alone.right, &beat.round.right)),
    );
    tape.mix(Mix {
        chosen: Some(0),
        ..Mix::START
    })?;
    let both = tape.mixdown()?;
    let sum: Vec<f32> = beat
        .round
        .right
        .iter()
        .zip(&heard)
        .map(|(a, b)| a + b)
        .collect();
    report.check(
        "the mix: with a take it is the beat plus the take",
        check_identical(&both.right, &sum),
    );

    // Levels are plain factors, and the lowest is silence.
    tape.mix(Mix {
        chosen: Some(0),
        take_db: -6.0,
        pan: 0.0,
        beat_db: LEVELS.0,
    })?;
    let quieter = tape.mixdown()?;
    let factor = db_to_gain(-6.0);
    let expected: Vec<f32> = heard.iter().map(|x| x * factor).collect();
    report.check(
        "the mix: a level of -6 dB is that factor",
        check_identical(&quieter.left, &expected),
    );
    tape.mix(Mix {
        chosen: Some(0),
        take_db: LEVELS.0,
        pan: 0.0,
        beat_db: LEVELS.0,
    })?;
    let nothing = tape.mixdown()?;
    report.check(
        "the mix: both levels at their lowest are silence",
        check_identical(&nothing.left, &vec![0.0; frames]),
    );

    // To one side, that side keeps the take and the other loses it.
    tape.mix(Mix {
        pan: 1.0,
        ..TAKE_ALONE
    })?;
    let right = tape.mixdown()?;
    tape.mix(Mix {
        pan: -0.5,
        ..TAKE_ALONE
    })?;
    let half = tape.mixdown()?;
    let halved: Vec<f32> = heard.iter().map(|x| x * 0.5).collect();
    let outcome = check_identical(&right.right, &heard)
        .and_then(|_| check_identical(&right.left, &vec![0.0; frames]))
        .and_then(|_| check_identical(&half.left, &heard))
        .and_then(|_| check_identical(&half.right, &halved));
    report.check(
        "the mix: the pan takes the take away from the other side",
        outcome,
    );

    // While it plays, a change is heard over ten milliseconds and not at once.
    let fade = (FADE_SECONDS * RATE as f32) as usize;
    let quiet = Mix {
        chosen: None,
        take_db: 0.0,
        pan: 0.0,
        beat_db: 0.0,
    };
    let steady = render(
        &beat,
        vec![Order::Mix(quiet), Order::Play],
        &[QUANTUM],
        4 * RATE as usize,
    )?;
    let (player, _, mut ends) = parts(beat.clone(), None)?;
    let mut offline = Offline::new(RATE, 2, QUANTUM as u32, Box::new(player));
    for order in [Order::Mix(quiet), Order::Play] {
        ends.orders.push(order).map_err(|_| "too many orders")?;
    }
    let mut moved = vec![0.0; 2 * 4 * RATE as usize];
    let change = 2 * RATE as usize;
    for (number, block) in moved.chunks_mut(2 * QUANTUM).enumerate() {
        if number * QUANTUM == change {
            let lower = Mix {
                beat_db: LEVELS.0,
                ..quiet
            };
            ends.orders
                .push(Order::Mix(lower))
                .map_err(|_| "too many orders")?;
        }
        offline.render(block);
    }
    let (steady, moved) = (sides(&steady).0, sides(&moved).0);
    let ratio = |i: usize| {
        if steady[i] == 0.0 {
            None
        } else {
            Some(moved[i] / steady[i])
        }
    };
    let falling = (change..change + fade)
        .filter_map(ratio)
        .collect::<Vec<f32>>();
    let outcome = check_identical(&moved[..change], &steady[..change]).and_then(|_| {
        let down = falling.windows(2).all(|pair| pair[1] <= pair[0] + 1e-6);
        let first = falling.first().copied().unwrap_or(0.0);
        let after = moved[change + fade..].iter().all(|x| *x == 0.0);
        if !down || first < 0.95 || !after || falling.len() < fade / 2 {
            return Err(format!(
                "it begins at {first}, falls all the way: {down}, silent after: {after}"
            ));
        }
        Ok(format!(
            "the beat falls to silence over {fade} frames, never rising"
        ))
    });
    report.check(
        "the mix: a change while it plays is a fade of ten milliseconds",
        outcome,
    );

    // Another take is chosen while it plays, and then Stop: two takes that are one number each, so every step shows.
    let mut page = Worklet::new(RATE, TEMPO, 3)?;
    let (one, other) = (0.5, -0.25);
    page.tape.put(0, &vec![one; frames])?;
    page.tape.put(1, &vec![other; frames])?;
    page.tape.mix(TAKE_ALONE)?;
    page.tape.play()?;
    let (change, stop) = (u64::from(RATE), 2 * u64::from(RATE));
    page.run_to(change);
    page.tape.mix(Mix {
        chosen: Some(1),
        ..TAKE_ALONE
    })?;
    page.run_to(stop);
    page.tape.stop()?;
    page.run_to(stop + u64::from(RATE) / 2);
    // From `from` to `to` in `fade` frames: no frame goes back, and none goes further than its share.
    let glides = |at: u64, from: f32, to: f32| {
        let heard = page.left(at - 1, fade + 3);
        let share = (to - from) / fade as f32;
        let most = heard
            .windows(2)
            .map(|pair| (pair[1] - pair[0]) / share)
            .fold((f32::MAX, f32::MIN), |(low, high), part| {
                (low.min(part), high.max(part))
            });
        if heard[0] != from || heard[fade + 2] != to || most.0 < -1e-3 || most.1 > 1.01 {
            return Err(format!(
                "from {} to {}, and of a frame's share of the way a frame goes {} to {}",
                heard[0],
                heard[fade + 2],
                most.0,
                most.1
            ));
        }
        Ok(format!(
            "from {from} to {to} in {fade} frames, no step larger than {:.5}",
            share.abs()
        ))
    };
    report.check(
        "the mix: another take comes in while the one before goes, over ten milliseconds",
        glides(change, one, other),
    );
    report.check(
        "the mix: Stop is a fade of ten milliseconds, not a cut",
        glides(stop, other, 0.0),
    );
    Ok(())
}

fn saved_is_heard(report: &mut Report) -> Result<(), String> {
    // A page that records the melody, then plays on. The third round is compared with what Save gives.
    let rate = 48_000;
    let mut page = Worklet::new(rate, TEMPO, 60)?;
    let frames = page.tape.frames();
    let mix = Mix {
        chosen: Some(0),
        take_db: -3.0,
        pan: 0.25,
        beat_db: -1.5,
    };
    page.tape.mix(mix)?;
    let downbeat = page.record(0, 0)?;
    page.source = Some((melody(rate, TEMPO)?, downbeat));
    page.run_to(downbeat + 3 * frames as u64 + QUANTUM as u64);
    let saved = page.tape.mixdown()?;
    let third = downbeat + 2 * frames as u64;
    let outcome = check_identical(&page.left(third, frames), &saved.left).and_then(|same| {
        let right: Vec<f32> = page.out[2 * third as usize + 1..]
            .iter()
            .step_by(2)
            .take(frames)
            .copied()
            .collect();
        check_identical(&right, &saved.right)
            .map(|_| format!("a round as it plays is the saved four bars, {same}"))
    });
    report.check("saved is heard: to the bit", outcome);
    let both: Vec<f32> = saved.left.iter().chain(&saved.right).copied().collect();
    report.check(
        "saved is heard: fingerprint of the beat and the melody",
        check_fingerprint(&both, 0x3755_03c6_a0b5_98a9),
    );
    let take = page.tape.take(0).ok_or("there is no take")?;
    report.check(
        "saved is heard: and the take in it is the melody",
        check_identical(take, &melody(rate, TEMPO)?),
    );
    // The first round has the beat alone: the take is not played back while it is recorded.
    let beat_alone: Vec<f32> = page
        .tape
        .beat()
        .round
        .left
        .iter()
        .map(|x| x * db_to_gain(-1.5))
        .collect();
    report.check(
        "saved is heard: while it records, the input is not played back",
        check_identical(&page.left(downbeat, frames), &beat_alone),
    );
    // The count-in is four clicks and nothing else.
    let count_in = page.left(
        downbeat - page.tape.beat().count_in.frames() as u64,
        page.tape.beat().count_in.frames(),
    );
    report.check(
        "saved is heard: the bar before is the count-in",
        check_identical(&count_in, &page.tape.beat().count_in.left),
    );
    // Where the loop comes round, a take that never is silent makes no step: its end fades out, its beginning in.
    let mut page = Worklet::new(rate, TEMPO, 60)?;
    page.tape.put(0, &vec![0.5; frames])?;
    page.tape.mix(TAKE_ALONE)?;
    page.tape.play()?;
    page.run_to(2 * frames as u64);
    // The first call began the loop on frame 0, so it comes round on this one.
    let around = page.left((frames - 600) as u64, 1_200);
    let largest = around
        .windows(2)
        .map(|pair| (pair[1] - pair[0]).abs())
        .fold(0.0f32, f32::max);
    let rise = (RISE_SECONDS * rate as f32) as usize;
    let lowest = around.iter().fold(1.0f32, |least, x| least.min(*x));
    let step = 0.5 / rise as f32;
    report.check(
        "saved is heard: where the loop comes round, a take that rings on makes no step",
        if largest <= step * 1.01 && lowest < step && around[0] == 0.5 && around[1_199] == 0.5 {
            Ok(format!(
                "the largest step is {largest:.5}, of a take at 0.5"
            ))
        } else {
            Err(format!(
                "a step of {largest}, the lowest sample is {lowest}"
            ))
        },
    );

    // A take moved in time lies in its place, in the file too, and has no step where it begins or ends. A copy is
    // moved; here a file of 24-bit steps, and a take that never is silent.
    let (rise, fade) = (
        (RISE_SECONDS * rate as f32) as usize,
        (FADE_SECONDS * rate as f32) as usize,
    );
    let (file, by) = (file(frames, 20), 960);
    let saved_of = |sound: &[f32], later: i64| -> Result<(Vec<f32>, usize), String> {
        let mut page = Worklet::new(rate, TEMPO, 1)?;
        let mut room = sound.to_vec();
        let kept = place(&mut room, frames, later, rate);
        page.tape.put(0, &room[..kept])?;
        page.tape.mix(TAKE_ALONE)?;
        Ok((page.tape.mixdown()?.left, kept))
    };
    let steepest = |sound: &[f32]| {
        sound
            .windows(2)
            .map(|pair| (pair[1] - pair[0]).abs())
            .fold(0.0f32, f32::max)
    };
    // 20 ms later: silence, then the file from its first sample, rising. What is pushed past the end is gone.
    let (later, kept) = saved_of(&file, by as i64)?;
    let rising = (0..rise).all(|at| {
        let should = file[at] * ((at as f32 + 0.5) / rise as f32);
        (later[by + at] - should).abs() <= 1e-6
    });
    let outcome = check_identical(
        &later[by + rise..frames - fade],
        &file[rise..frames - by - fade],
    )
    .and_then(|same| {
        if kept != frames || later[..by].iter().any(|x| *x != 0.0) || !rising {
            return Err(format!(
                "{kept} frames; the silence before it or its rise are not as said"
            ));
        }
        Ok(format!(
            "960 frames of silence, a rise of 3 ms, then the file: {same}"
        ))
    });
    report.check(
        "saved is heard: a take moved 20 ms later lies 960 frames later",
        outcome,
    );
    // 20 ms earlier: the file from its frame 960 on, shorter by as much. Nothing comes round to the end.
    let (earlier, kept) = saved_of(&file, -(by as i64))?;
    let outcome = check_identical(
        &earlier[rise..frames - by - fade],
        &file[by + rise..frames - fade],
    )
    .and_then(|same| {
        if kept != frames - by || earlier[frames - by..].iter().any(|x| *x != 0.0) {
            return Err(format!("{kept} frames, and the end is not silent"));
        }
        Ok(format!("the file from frame 960 on, then silence: {same}"))
    });
    report.check(
        "saved is heard: a take moved 20 ms earlier lies 960 frames earlier",
        outcome,
    );
    // A take at 0.5 all the way through, moved either way: nowhere a step larger than the rise makes.
    let ringing = vec![0.5; frames];
    let steps = [
        steepest(&saved_of(&ringing, by as i64)?.0),
        steepest(&saved_of(&ringing, -(by as i64))?.0),
    ];
    // Moved by hand, with silence put where the sound was taken away, the same take steps by its whole height: the
    // player's fades are at the ends of what it is given, and there is silence there.
    let by_hand = |later: bool| -> Result<f32, String> {
        let mut copy = vec![0.0; frames];
        let sound = if later { by..frames } else { 0..frames - by };
        copy[sound].fill(0.5);
        Ok(steepest(&saved_of(&copy, 0)?.0))
    };
    report.check(
        "saved is heard: a take moved by hand, with silence in the gap, would step",
        match (by_hand(true)?, by_hand(false)?) {
            (0.5, 0.5) => Ok("a step of 0.5 either way, of a take at 0.5".into()),
            other => Err(format!("steps of {other:?}")),
        },
    );
    let step = 0.5 / rise as f32;
    report.check(
        "saved is heard: a moved take that rings on begins and ends without a step",
        if steps.iter().all(|largest| *largest <= step * 1.01) {
            Ok(format!(
                "the largest steps are {:.5} and {:.5}, of a take at 0.5",
                steps[0], steps[1]
            ))
        } else {
            Err(format!("steps of {steps:?}"))
        },
    );
    Ok(())
}

fn block_sizes(report: &mut Report) -> Result<(), String> {
    let beat = Arc::new(Beat::new(RATE, 140.0)?);
    let (_, _, ends) = parts(beat.clone(), None)?;
    let mut tape = Tape::new(beat.clone(), ends, Lineup::OneClock);
    tape.put(2, &melody(RATE, 140.0)?)?;
    let session = || {
        vec![
            Order::Take {
                slot: 2,
                take: tape.shared(2),
            },
            Order::Mix(Mix {
                chosen: Some(2),
                take_db: -2.0,
                pan: -0.3,
                beat_db: -4.0,
            }),
            Order::Record { at: Some(1_000) },
        ]
    };
    let frames = 1_000 + beat.count_in.frames() + beat.round.frames() + 5_000;
    let reference = render(&beat, session(), &[QUANTUM], frames)?;
    for sizes in [
        &[1][..],
        &[64],
        &[480],
        &[1024],
        &[2048],
        &[7, 129, 512, 1, 300],
    ] {
        let other = render(&beat, session(), sizes, frames)?;
        report.check(
            format!("block sizes: calls of {sizes:?} frames give the same samples as calls of 128"),
            check_identical(&other, &reference),
        );
    }
    let (left, _) = sides(&reference);
    let waited = check_identical(&left[..1_000], &[0.0; 1_000]).and_then(|_| {
        check_identical(
            &left[1_000..1_000 + beat.count_in.frames()],
            &beat.count_in.left,
        )
    });
    report.check(
        "block sizes: and it waited for the frame it was told to begin on",
        waited,
    );
    Ok(())
}

fn refused(what: &str, outcome: Result<(), String>, words: &str) -> (String, Outcome) {
    let name = format!("refusals: {what}");
    match outcome {
        Err(said) if said == words => (name, Ok(said)),
        Err(said) => (name, Err(format!("it said: {said}"))),
        Ok(()) => (name, Err("it was not refused".into())),
    }
}

fn refusals(report: &mut Report) -> Result<(), String> {
    let mut page = Worklet::new(RATE, TEMPO, 1)?;
    let frames = page.tape.frames();
    let tape = &mut page.tape;
    tape.put(0, &[0.25; 100])?;
    let mut all = vec![
        refused(
            "a take in a full slot",
            tape.put(0, &[0.5; 10]),
            "take A is there: clear it first",
        ),
        refused(
            "a recording into a full slot",
            tape.record(0, 0, None),
            "take A is there: clear it first",
        ),
        refused(
            "a fourth take",
            tape.record(SLOTS, 0, None),
            "there are 3 takes",
        ),
        refused(
            "a take longer than the four bars",
            tape.put(1, &vec![0.0; frames + 1]),
            &format!(
                "{} frames are more than the four bars have: {frames}",
                frames + 1
            ),
        ),
    ];
    for (what, mix) in [
        (
            "a level that is no number",
            Mix {
                take_db: f32::NAN,
                ..Mix::START
            },
        ),
        (
            "a level above the range",
            Mix {
                take_db: 6.5,
                ..Mix::START
            },
        ),
    ] {
        all.push(refused(
            what,
            tape.mix(mix),
            "the take's level goes from -48 to 6 dB",
        ));
    }
    all.push(refused(
        "a beat's level below the range",
        tape.mix(Mix {
            beat_db: -49.0,
            ..Mix::START
        }),
        "the beat's level goes from -48 to 6 dB",
    ));
    all.push(refused(
        "a pan that is no number",
        tape.mix(Mix {
            pan: f32::NAN,
            ..Mix::START
        }),
        "the pan goes from -1 to 1",
    ));
    all.push(refused(
        "a pan beyond the right side",
        tape.mix(Mix {
            pan: 1.5,
            ..Mix::START
        }),
        "the pan goes from -1 to 1",
    ));
    all.push(refused(
        "a take that there cannot be",
        tape.mix(Mix {
            chosen: Some(SLOTS),
            ..Mix::START
        }),
        "there are 3 takes",
    ));
    tape.record(1, 0, None)?;
    all.push(refused(
        "a second recording at once",
        tape.record(2, 0, None),
        "it records already",
    ));
    all.push(refused("play while it records", tape.play(), "it records"));
    all.push(refused(
        "clearing the take that is recorded",
        tape.clear(1),
        "it records",
    ));
    for (name, outcome) in all {
        report.check(name, outcome);
    }
    report.check(
        "refusals: what was refused changed nothing",
        if tape.mixed() == Mix::START
            && tape.take(0) == Some(&[0.25; 100][..])
            && tape.recording() == Some(1)
        {
            Ok("the mix, the take and the recording are as before".into())
        } else {
            Err("something changed".into())
        },
    );
    report.check(
        "refusals: a tempo outside the range",
        match Beat::new(RATE, 161.0) {
            Err(said) if said == "the tempo goes from 60 to 160 beats a minute" => Ok(said),
            other => Err(format!("{:?}", other.map(|_| ()))),
        },
    );

    // A player made for one sample rate, on a device that runs at another, stays silent and says so.
    let beat = Arc::new(Beat::new(48_000, TEMPO)?);
    let (player, _, mut ends) = parts(beat, None)?;
    ends.orders
        .push(Order::Play)
        .map_err(|_| "too many orders")?;
    let mut offline = Offline::new(44_100, 2, 256, Box::new(player));
    let mut out = vec![1.0; 512];
    offline.render(&mut out);
    let calls = Counters::read(&ends.counters.wrong_rate_calls);
    report.check(
        "refusals: a player on a device of another sample rate is silent, and counted",
        if calls == 1 && out.iter().all(|x| *x == 0.0) {
            Ok("silence".into())
        } else {
            Err(format!("{calls} calls counted"))
        },
    );
    Ok(())
}

fn allocations(report: &mut Report) -> Result<(), String> {
    // A whole session on one clock: three takes, choosing, a mix that moves, a take cleared and recorded again, a
    // stop in the middle of one. The callbacks and the control side together.
    let mut page = Worklet::new(RATE, 160.0, 0)?;
    let frames = page.tape.frames() as u64;
    let sound = melody(RATE, 160.0)?;
    page.source = Some((sound, 0));
    page.tape.put(2, &[0.1; 4_800])?;
    page.run_to(100 * QUANTUM as u64);
    let watch = AllocWatch::start();
    let mut session = || -> Result<(), String> {
        for slot in [0, 1] {
            let downbeat = page.record(slot, 64)?;
            page.tape.mix(Mix {
                chosen: Some(slot),
                ..Mix::START
            })?;
            let mut number = 0u32;
            while page.tape.recording().is_some() {
                page.call();
                number += 1;
                if number.is_multiple_of(23) {
                    let db = -(number as f32 / 23.0 % 40.0);
                    page.tape.mix(Mix {
                        chosen: Some(slot),
                        take_db: db,
                        pan: db / 40.0,
                        beat_db: db,
                    })?;
                    while page
                        .tape
                        .fresh()
                        .is_some_and(|fresh| !fresh.samples.is_empty())
                    {}
                    page.tape.peak();
                    page.tape.state(page.now);
                }
                if page.now > downbeat + 2 * frames {
                    return Err("the recording is not over".into());
                }
            }
            page.run_to(page.now + frames / 3);
        }
        page.tape.clear(2)?;
        let downbeat = page.record(2, 0)?;
        page.run_to(downbeat + frames / 2);
        page.tape.stop()?;
        page.tape.clear(0)?;
        page.tape.put(0, &[0.2; 9_600])?;
        page.tape.play()?;
        page.run_to(page.now + frames / 2);
        page.tape.stop()?;
        page.run_to(page.now + 50 * QUANTUM as u64);
        Ok(())
    };
    session()?;
    let outcome = watch.check_none();
    let seconds = page.now / RATE as u64;
    report.check(
        format!(
            "allocations: none in a session of {seconds} s, callbacks and control side together"
        ),
        outcome,
    );
    report.check(
        "allocations: and it was a session",
        if (0..SLOTS).all(|slot| page.tape.take(slot).is_some()) && page.tape.problem().is_none() {
            Ok("three takes at its end".into())
        } else {
            Err("a take is missing".into())
        },
    );
    Ok(())
}
