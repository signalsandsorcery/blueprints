//! The self-test: both callbacks run against simulated devices, and proof of what was recorded.
//!
//! The simulation is a pair of devices on one timeline, measured in frames at 48 kHz, wired output to input as a
//! cable would: the input captures, at each moment, the output sample that is sounding at that moment. The two
//! devices have different periods, start counting frames at unrelated numbers, start at different times and report
//! latencies, so nothing lines up by accident. The callbacks are run through `aethergate`'s own runner, the code
//! every backend calls them through, with each call's time given by the simulation.
//!
//! With an ideal cable the take must *equal* the click track from the downbeat on: same samples, same frames. That
//! is the check that the take's first sample is the downbeat as heard. Then the same with calls that come late, with
//! a backend that gives capture times, with the control thread too slow (an overrun of the ring), and with frames the
//! device lost: each gap is counted and named, and everything around it stays in place.

use std::sync::Arc;
use std::sync::atomic::AtomicU64;
use std::time::Instant;

use aethergate::runner::Runner;
use aethergate::{DeviceId, Direction, Granted, IoTime, Offline, SampleFormat};
use blueprint_testkit::{
    AllocWatch, Outcome, Report, check_fingerprint, check_identical, check_same, check_silent,
    made_up_input,
};

use crate::click::{Clicks, Grid, Settings};
use crate::engine::{self, Counters, NO_ORIGIN, Player, TimeSource};
use crate::recorder::{Alignment, Recorder, StreamFacts, Take};

/// The sample rate of every scenario.
pub const RATE: u32 = 48_000;

/// One scenario: it adds its checks to the report, or says why it could not run at all.
type Scenario = fn(&mut Report) -> Result<(), String>;

/// Run every scenario and return the report. Print it with [`Report::render`]; exit with [`Report::exit_code`].
pub fn run() -> Report {
    let scenarios: [(&str, Scenario); 10] = [
        ("click track", click_track),
        ("block sizes", block_sizes),
        ("aligned take", aligned_take),
        ("late calls", late_calls),
        ("capture times", capture_times),
        ("input overrun", input_overrun),
        ("frames the device lost", device_lost),
        ("made-up input", made_up_input),
        ("allocations", allocations),
        ("callback cost", callback_cost),
    ];
    let mut report = Report::new();
    for (name, scenario) in scenarios {
        if let Err(error) = scenario(&mut report) {
            report.check(name, Err(format!("could not run: {error}")));
        }
    }
    report
}

/// The settings of the scenarios: 133.7 bpm, so no beat lands on a round frame; a bar of count-in, two recorded.
fn settings() -> Settings {
    Settings {
        milli_bpm: 133_700,
        beats_per_bar: 4,
        count_in_bars: 1,
        record_bars: 2,
    }
}

/// Render the click track with no device, in blocks whose sizes are taken from `sizes` in turn: one channel of the
/// stereo output, from the first beat to the end of the last click.
pub fn render(settings: Settings, rate: u32, sizes: &[usize]) -> Result<Vec<f32>, String> {
    let grid = Grid::new(&settings, rate)?;
    let clicks = Clicks::new(rate);
    let origin = Arc::new(AtomicU64::new(NO_ORIGIN));
    let player = Player::new(
        settings,
        TimeSource::Host,
        None,
        origin.clone(),
        Arc::new(Counters::default()),
    );
    let max = sizes.iter().copied().max().unwrap_or(256).max(1);
    let mut offline = Offline::new(rate, 2, max as u32, Box::new(player));
    let lead = u64::from(rate) / 4;
    let total = lead + grid.frame(grid.beats() - 1) + clicks.accent.len() as u64;
    let (mut left, mut block, mut turn) = (Vec::new(), vec![0.0f32; max * 2], 0);
    while (left.len() as u64) < total {
        let n = sizes[turn % sizes.len()]
            .clamp(1, max)
            .min((total - left.len() as u64) as usize);
        turn += 1;
        offline.render(&mut block[..n * 2]);
        left.extend(block[..n * 2].iter().step_by(2));
    }
    Ok(left.split_off(lead as usize))
}

/// The click track as the simplest code there is would make it: each click pasted at its beat.
fn pasted(settings: Settings, rate: u32, len: usize) -> Result<Vec<f32>, String> {
    let (grid, clicks) = (Grid::new(&settings, rate)?, Clicks::new(rate));
    let mut out = vec![0.0f32; len];
    for k in 0..grid.beats() {
        for (i, s) in clicks.of(grid.accented(k)).iter().enumerate() {
            if let Some(o) = out.get_mut(grid.frame(k) as usize + i) {
                *o += s;
            }
        }
    }
    Ok(out)
}

fn click_track(report: &mut Report) -> Result<(), String> {
    let name = "click track";
    let s = settings();
    let track = render(s, RATE, &[256])?;
    report.check(
        format!("{name}: every click on its beat's frame, accents on the bars"),
        check_identical(&track, &pasted(s, RATE, track.len())?),
    );
    // What every platform renders.
    report.check(
        format!("{name}: fingerprint"),
        check_fingerprint(&track, 0x89bd_6453_1882_f239),
    );
    Ok(())
}

fn block_sizes(report: &mut Report) -> Result<(), String> {
    let s = settings();
    let whole = render(s, RATE, &[256])?;
    for (what, sizes) in [
        ("64", &[64][..]),
        ("ragged", &[1, 7, 480, 33, 1024, 129][..]),
    ] {
        report.check(
            format!("block sizes: {what} the same as 256"),
            check_identical(&render(s, RATE, sizes)?, &whole),
        );
    }
    Ok(())
}

/// How the simulated devices behave.
#[derive(Clone, Copy)]
struct Wiring {
    out_period: u64,
    in_period: u64,
    /// Device frame counts at the first call.
    out_base: u64,
    in_base: u64,
    /// When each device starts, on the timeline (frames).
    out_t0: u64,
    in_t0: u64,
    /// The device latencies, reported in the grants.
    out_device: u64,
    in_device: u64,
    in_channels: u16,
    /// Late calls: output call `k` begins `late_out(k)` frames after it should, input call `k` `late_in(k)`.
    late_out: Option<fn(u64) -> u64>,
    late_in: Option<fn(u64) -> u64>,
    capture_time: bool,
    /// Input calls in this range of the timeline find the control thread not pumping.
    stall: Option<(u64, u64)>,
    /// The device loses the input call with this index.
    lose: Option<u64>,
}

const WIRING: Wiring = Wiring {
    out_period: 256,
    in_period: 480,
    out_base: 3_000_017,
    in_base: 77_777,
    out_t0: 10_000,
    in_t0: 2_000,
    out_device: 96,
    in_device: 64,
    in_channels: 1,
    late_out: None,
    late_in: None,
    capture_time: false,
    stall: None,
    lose: None,
};

/// A session against the simulated devices.
struct Sim {
    w: Wiring,
    out: Runner,
    inp: Runner,
    rec: Recorder,
    /// The output's first channel, by output call index × period.
    heard: Vec<f32>,
    out_buf: Vec<f32>,
    in_buf: Vec<f32>,
    out_k: u64,
    in_k: u64,
}

fn ns(frames: u64) -> u64 {
    (u128::from(frames) * 1_000_000_000 / u128::from(RATE)) as u64
}

impl Sim {
    fn new(w: Wiring) -> Result<Sim, String> {
        let s = settings();
        let (player, capture, ends) = engine::parts(s, TimeSource::Host);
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
            w.in_channels,
            SampleFormat::F32,
        );
        gi.latency.input_device_frames = Some(w.in_device as u32);
        gi.capture_time = w.capture_time;
        let rec = Recorder::new(
            s,
            ends,
            StreamFacts::output(&go),
            StreamFacts::input(&gi, false),
        )?;
        let seconds = 8;
        Ok(Sim {
            w,
            out: Runner::new(Box::new(player), &go, None),
            inp: Runner::new(Box::new(capture), &gi, None),
            rec,
            heard: Vec::with_capacity(seconds * RATE as usize),
            out_buf: vec![0.0; w.out_period as usize * 2],
            in_buf: vec![0.0; w.in_period as usize * usize::from(w.in_channels)],
            out_k: 0,
            in_k: 0,
        })
    }

    fn late_out(&self, k: u64) -> u64 {
        self.w.late_out.map_or(0, |f| f(k))
    }
    fn late_in(&self, k: u64) -> u64 {
        self.w.late_in.map_or(0, |f| f(k))
    }

    /// When output call `k` begins, and input call `k` (both before any lateness).
    fn out_call(&self, k: u64) -> u64 {
        self.w.out_t0 + k * self.w.out_period
    }
    fn in_call(&self, k: u64) -> u64 {
        self.w.in_t0 + (k + 1) * self.w.in_period + self.w.in_device
    }

    /// The output sample sounding at timeline moment `t`.
    fn sounding(&self, t: u64) -> f32 {
        let lag = self.w.out_t0 + self.w.out_period + self.w.out_device;
        t.checked_sub(lag)
            .and_then(|i| self.heard.get(i as usize))
            .copied()
            .unwrap_or(0.0)
    }

    /// Run until the input reaches timeline moment `until`.
    fn run_to(&mut self, until: u64) {
        while self.in_call(self.in_k) <= until {
            if self.out_call(self.out_k) <= self.in_call(self.in_k) {
                let k = self.out_k;
                let time = IoTime::new(
                    self.w.out_base + k * self.w.out_period,
                    ns(self.out_call(k) + self.late_out(k)),
                    0,
                );
                let frames = self.w.out_period as usize;
                self.out.run(frames, &mut self.out_buf, &[], time);
                if self.heard.len() + frames <= self.heard.capacity() {
                    self.heard.extend(self.out_buf.iter().step_by(2));
                }
                self.out_k += 1;
                continue;
            }
            let k = self.in_k;
            self.in_k += 1;
            let (p, ch) = (self.w.in_period, usize::from(self.w.in_channels));
            let first = k * p;
            if self.w.lose == Some(k) {
                continue;
            }
            for i in 0..p {
                let s = self.sounding(self.w.in_t0 + first + i);
                self.in_buf[i as usize * ch..(i as usize + 1) * ch].fill(s);
            }
            let at = if self.w.capture_time {
                self.w.in_t0 + first
            } else {
                self.in_call(k)
            };
            let mut time = IoTime::new(self.w.in_base + first, ns(at + self.late_in(k)), 0);
            if self.w.lose == Some(k.wrapping_sub(1)) {
                time = time.after_losing(p);
            }
            self.inp.run(p as usize, &mut [], &self.in_buf, time);
            let stalled = self
                .w
                .stall
                .is_some_and(|(a, b)| (a..b).contains(&self.in_call(k)));
            if !stalled {
                self.rec.pump();
            }
        }
    }

    /// Run the whole session and line the take up.
    fn session(&mut self) -> Result<(Alignment, Take), String> {
        let end = self.w.out_t0
            + RATE as u64 / 4
            + Grid::new(&settings(), RATE)?.frame(settings().beats())
            + RATE as u64;
        self.run_to(end);
        self.rec.pump();
        let a = self.rec.align()?;
        let take = self.rec.take(&a)?;
        Ok((a, take))
    }

    /// Where the take must start, worked out from the wiring alone.
    fn expected_start(&self) -> u64 {
        let w = self.w;
        let downbeat = RATE as u64 / 4
            + Grid::new(&settings(), RATE).map_or(0, |g| g.frame(settings().count_in_beats()));
        // Output frame `downbeat` (counted from the first call) sounds at this moment; the input captures it then.
        let heard = w.out_t0 + downbeat + w.out_period + w.out_device;
        w.in_base + (heard - w.in_t0)
    }
}

/// The take is the click track from the downbeat on, in both channels, and starts where the wiring says.
fn prove_take(report: &mut Report, name: &str, sim: &Sim, a: &Alignment, take: &Take) {
    report.check(
        format!("{name}: the take starts on the input frame captured as the downbeat sounded"),
        check_same("start", &[a.start], &[sim.expected_start()]),
    );
    let reference = sim.rec.reference();
    for (c, channel) in take.channels.iter().enumerate() {
        report.check(
            format!(
                "{name}: channel {} equals the click track from the downbeat",
                c + 1
            ),
            check_identical(channel, &reference),
        );
    }
}

fn aligned_take(report: &mut Report) -> Result<(), String> {
    let name = "aligned take";
    let mut sim = Sim::new(WIRING)?;
    let (a, take) = sim.session()?;
    prove_take(report, name, &sim, &a, &take);
    report.check(
        format!("{name}: the downbeat is the take's first sample"),
        check_identical(
            &take.channels[0][..Clicks::new(RATE).accent.len()],
            &Clicks::new(RATE).accent,
        ),
    );
    report.check(format!("{name}: no gap, no overrun"), clean(&sim, &take));
    // The same rule with the take one frame out must fail: the check can see a single frame.
    let reference = sim.rec.reference();
    report.check(
        format!("{name}: a take one frame late would be caught"),
        match check_identical(&reference[1..], &reference[..reference.len() - 1]) {
            Ok(_) => Err("a one-frame shift compared equal".into()),
            Err(_) => Ok("a one-frame shift does not compare equal".into()),
        },
    );
    Ok(())
}

fn clean(sim: &Sim, take: &Take) -> Outcome {
    let c = sim.rec.counters();
    let counts = [
        Counters::read(&c.in_dropped_frames),
        Counters::read(&c.in_lost_frames),
        Counters::read(&c.out_stamps_dropped),
        sim.rec.gap_frames(),
        take.gaps.len() as u64,
    ];
    if counts == [0; 5] {
        Ok("0 dropped, 0 lost, 0 gaps".into())
    } else {
        Err(format!(
            "dropped, lost, stamps dropped, gap frames, gaps in the take: {counts:?}"
        ))
    }
}

fn late_calls(report: &mut Report) -> Result<(), String> {
    let name = "late calls";
    // Output calls begin up to 200 frames (4 ms) late, all but each seventh; input calls up to 300 frames late, all
    // but each eleventh. Different on each side, so an error on one cannot cancel one on the other.
    let mut sim = Sim::new(Wiring {
        late_out: Some(|k| {
            if k.is_multiple_of(7) {
                0
            } else {
                (k * 7919) % 201
            }
        }),
        late_in: Some(|k| {
            if k.is_multiple_of(11) {
                0
            } else {
                (k * 104_729) % 301
            }
        }),
        ..WIRING
    })?;
    let (a, take) = sim.session()?;
    prove_take(report, name, &sim, &a, &take);
    report.check(
        format!("{name}: the lateness is measured, not ignored"),
        if a.out_spread > 10.0 && a.in_spread > 10.0 {
            Ok(format!(
                "calls began {:.0} (output) and {:.0} (input) frames late on average",
                a.out_spread, a.in_spread
            ))
        } else {
            Err(format!(
                "spreads {:.1} and {:.1}",
                a.out_spread, a.in_spread
            ))
        },
    );
    Ok(())
}

fn capture_times(report: &mut Report) -> Result<(), String> {
    let mut sim = Sim::new(Wiring {
        capture_time: true,
        in_channels: 2,
        ..WIRING
    })?;
    let (a, take) = sim.session()?;
    prove_take(report, "capture times", &sim, &a, &take);
    Ok(())
}

/// The control thread stops taking input for 1.6 s in the middle of the take: the ring fills and the capture drops
/// blocks. Every dropped frame must be counted, shown as a gap where it was, and the rest of the take kept in place.
fn input_overrun(report: &mut Report) -> Result<(), String> {
    let name = "input overrun";
    let start = WIRING.out_t0 + RATE as u64 / 4 + 3 * RATE as u64;
    let mut sim = Sim::new(Wiring {
        stall: Some((start, start + 16 * RATE as u64 / 10)),
        ..WIRING
    })?;
    let (a, take) = sim.session()?;
    let dropped = Counters::read(&sim.rec.counters().in_dropped_frames);
    let in_take: u64 = take.gaps.iter().map(|g| g.1).sum();
    report.check(
        format!("{name}: every dropped frame is counted and shown as a gap"),
        if dropped > 0 && dropped == sim.rec.gap_frames() && dropped == in_take {
            Ok(format!(
                "{dropped} frames dropped, in {} gap(s) of the take: {:?}",
                take.gaps.len(),
                take.gaps
            ))
        } else {
            Err(format!(
                "dropped {dropped}, gap frames {}, gap frames in the take {in_take}",
                sim.rec.gap_frames()
            ))
        },
    );
    report.check(
        format!("{name}: the gaps are named as the app's, not the device's"),
        check_same(
            "device-lost frames",
            &[sim.rec.gaps().iter().map(|g| g.device_lost).sum::<u64>()],
            &[0],
        ),
    );
    around_gaps(report, name, &sim, &a, &take);
    Ok(())
}

/// Outside its gaps the take still equals the click track at the same frames; inside, it is silent.
fn around_gaps(report: &mut Report, name: &str, sim: &Sim, a: &Alignment, take: &Take) {
    report.check(
        format!("{name}: the take still starts where the wiring says"),
        check_same("start", &[a.start], &[sim.expected_start()]),
    );
    let mut reference = sim.rec.reference();
    for &(at, n) in &take.gaps {
        let range = at as usize..(at + n) as usize;
        report.check(
            format!("{name}: silence in the gap at {at}"),
            check_silent(&take.channels[0], range.clone()),
        );
        reference[range].fill(0.0);
    }
    report.check(
        format!("{name}: everything else equals the click track, in place"),
        check_identical(&take.channels[0], &reference),
    );
}

/// The device loses one input call during the take and says so: the gap is counted as the device's.
fn device_lost(report: &mut Report) -> Result<(), String> {
    let name = "frames the device lost";
    // An input call 3 s into the session: inside the take.
    let lose = (RATE as u64 / 4 + 3 * RATE as u64) / WIRING.in_period;
    let mut sim = Sim::new(Wiring {
        lose: Some(lose),
        ..WIRING
    })?;
    let (a, take) = sim.session()?;
    let lost = Counters::read(&sim.rec.counters().in_lost_frames);
    report.check(
        format!("{name}: counted by the device and shown as its gap"),
        check_same(
            "lost, gap frames, device-lost in the gap",
            &[
                lost,
                sim.rec.gap_frames(),
                sim.rec.gaps().iter().map(|g| g.device_lost).sum(),
            ],
            &[WIRING.in_period; 3],
        ),
    );
    around_gaps(report, name, &sim, &a, &take);
    Ok(())
}

/// What the app records when nobody asked for the microphone, on its own thread and in real time.
fn made_up_input(report: &mut Report) -> Result<(), String> {
    let (_player, capture, ends) = engine::parts(settings(), TimeSource::Host);
    let given = made_up_input::granted(RATE);
    let out = Granted::new(
        DeviceId("not opened".into()),
        Direction::Output,
        RATE,
        256,
        2,
        SampleFormat::F32,
    );
    let mut rec = Recorder::new(
        settings(),
        ends,
        StreamFacts::output(&out),
        StreamFacts::input(&given, true),
    )?;
    let input = made_up_input::open(Box::new(capture), RATE).map_err(|e| e.to_string())?;
    let since = Instant::now();
    let mut loudest = 0.0f32;
    // The tone's highest level is a quarter of full scale, at the start of each of its seconds.
    while loudest < 0.2 && since.elapsed().as_secs() < 10 {
        std::thread::sleep(std::time::Duration::from_millis(10));
        rec.pump();
        loudest = loudest.max(rec.level().0);
    }
    input.close();
    report.check(
        "made-up input: it sings, and arrives as a microphone would",
        if (0.2..=0.25).contains(&loudest) {
            Ok(format!("peak {loudest:.3}"))
        } else {
            Err(format!("peak {loudest:.3}, and not 0.2 to 0.25"))
        },
    );
    Ok(())
}

/// Two seconds of the session, both callbacks and the control side, with the allocation count watched. The guarded
/// allocator would also have ended the process if a callback had allocated.
fn allocations(report: &mut Report) -> Result<(), String> {
    let name = "allocations";
    let mut sim = Sim::new(WIRING)?;
    // Half a second to warm up: every ring slot and buffer has been touched.
    sim.run_to(WIRING.out_t0 + RATE as u64 / 2);
    let before = Counters::read(&sim.rec.counters().in_calls);
    let watch = AllocWatch::start();
    sim.run_to(WIRING.out_t0 + 5 * RATE as u64 / 2);
    let outcome = watch.check_none();
    let calls = Counters::read(&sim.rec.counters().in_calls) - before;
    report.check(
        format!("{name}: none in two seconds of counting in and recording"),
        outcome,
    );
    report.check(
        format!("{name}: and it was running"),
        if calls >= 190 {
            Ok(format!("{calls} input calls in the window"))
        } else {
            Err(format!("only {calls} input calls in the window"))
        },
    );
    Ok(())
}

/// What one call of each callback costs, through the runner, in this build. Printed, not checked: a number for the
/// README and for comparing machines.
fn callback_cost(report: &mut Report) -> Result<(), String> {
    let name = "callback cost";
    let mut sim = Sim::new(WIRING)?;
    sim.run_to(WIRING.out_t0 + RATE as u64 / 2);
    let calls = 2_000u64;
    let (mut out_ns, mut in_ns) = (0u128, 0u128);
    for k in 0..calls {
        let t = IoTime::new(
            WIRING.out_base + (sim.out_k + k) * 256,
            ns(sim.out_call(sim.out_k + k)),
            0,
        );
        let clock = Instant::now();
        sim.out.run(256, &mut sim.out_buf, &[], t);
        out_ns += clock.elapsed().as_nanos();
        let t = IoTime::new(
            WIRING.in_base + (sim.in_k + k) * 480,
            ns(sim.in_call(sim.in_k + k)),
            0,
        );
        let clock = Instant::now();
        sim.inp.run(480, &mut [], &sim.in_buf, t);
        in_ns += clock.elapsed().as_nanos();
        sim.rec.pump();
    }
    let per = |total: u128| total as f64 / calls as f64;
    report.note(
        format!("{name}: output"),
        format!(
            "{:.0} ns a call of 256 frames, 2 channels, clicks sounding (5333 µs of audio)",
            per(out_ns)
        ),
    );
    report.note(
        format!("{name}: input"),
        format!(
            "{:.0} ns a call of 480 frames, 1 channel (10 000 µs of audio)",
            per(in_ns)
        ),
    );
    Ok(())
}
