//! The self-test: a made-up player against a made-up clock, with no device and no hand.
//!
//! The clock is exact, so the answers are known: the block that begins with frame `f` is asked for at `f` frames
//! after the start, and the player hears it a fixed number of frames later. The player listens for the beat and
//! presses a known number of frames after a click was heard. Each press is given to the engine up to 30 ms late, and
//! some come together with their release.

use aethergate::align::StreamFacts;
use aethergate::runner::Runner;
use aethergate::{DeviceId, Direction, Granted, IoTime, SampleFormat};
use blueprint_testkit::{AllocWatch, Outcome, Report, as_callback, check_identical};
use orrery_time::PPQ;

use crate::engine::{self, BEAT, Control, Heard, Played};
use crate::phrase::{ALL, Document, ROUND, Ticks};

const RATE: u32 = 48_000;
/// The clock's time at the first call, in nanoseconds.
const T0: u64 = 5_000_000_000;
/// Frames between a call and the loudspeaker, as the made-up device says.
const WAIT: u64 = 1_234;

/// The engine, its made-up device and the clock.
struct Rig {
    runner: Runner,
    control: Control,
    tempo: u32,
    period: usize,
    /// Frames more that a sound waits, which the device does not say.
    hidden: u64,
    /// The platform says ten times a second which frame is at the loudspeaker, as a browser does.
    told: bool,
    now: u64,
    /// Where in the log the last Play begins.
    from: usize,
    log: Vec<Heard>,
    /// The left side, while it is kept.
    out: Vec<f32>,
    keep: bool,
    buf: Vec<f32>,
}

/// A key that goes down and up: the frames that are heard at those two moments, and how late each is given on.
struct Stroke {
    down: u64,
    up: u64,
    key: u8,
    late_ns: (u64, u64),
    /// The press is given on together with the release: a quick tap while the app was busy.
    together: bool,
}

impl Rig {
    fn new(period: usize, tempo: u32) -> Result<Rig, String> {
        let mut granted = Granted::new(
            DeviceId("made up".into()),
            Direction::Output,
            RATE,
            period as u32,
            2,
            SampleFormat::F32,
        );
        granted.latency.output_queue_frames = Some(WAIT as u32);
        let (process, arrives) = engine::deferred(true);
        let runner = Runner::new(process, &granted, None);
        let mut control = arrives
            .try_recv()
            .map_err(|_| "the engine was not prepared".to_string())??;
        control.set_tempo(tempo)?;
        control.facts(StreamFacts::output(&granted));
        Ok(Rig {
            runner,
            control,
            tempo,
            period,
            hidden: 0,
            told: false,
            now: 0,
            from: 0,
            log: Vec::with_capacity(1 << 16),
            out: Vec::new(),
            keep: false,
            buf: vec![0.0; 2 * period],
        })
    }

    /// When the block that begins with a frame is asked for.
    fn called(&self, frame: u64) -> u64 {
        T0 + frame * 62_500 / 3
    }

    /// When a frame is heard.
    fn heard(&self, frame: u64) -> u64 {
        self.called(frame + WAIT + self.hidden)
    }

    /// Ticks in a number of frames, at this tempo.
    fn ticks(&self, frames: u64) -> f64 {
        frames as f64 * f64::from(self.tempo) * PPQ as f64 / (60.0 * f64::from(RATE))
    }

    /// One call, and the control side before and after it.
    fn call(&mut self) -> Result<(), String> {
        self.control.pump()?;
        // Every fifth call comes 0.7 ms late. The line is found from those that were in time.
        let late = if (self.now / self.period as u64) % 5 == 3 {
            700_000
        } else {
            0
        };
        let time = IoTime::new(self.now, self.called(self.now) + late, 0);
        let (runner, buf, period) = (&mut self.runner, &mut self.buf, self.period);
        as_callback(|| runner.run(period, buf, &[], time));
        if self.keep {
            self.out.extend(self.buf.iter().step_by(2));
        }
        self.now += self.period as u64;
        self.control.take_log(&mut self.log);
        let calls = self.now / self.period as u64;
        if self.told && calls.is_multiple_of(37) {
            // Every third of these readings is 2 ms old when it is taken.
            let old = if calls.is_multiple_of(111) {
                2_000_000
            } else {
                0
            };
            let frame = self.now;
            self.control.at_the_device(frame, self.heard(frame) + old);
        }
        Ok(())
    }

    /// Run until the clock shows a moment.
    fn until(&mut self, ns: u64) -> Result<(), String> {
        while self.called(self.now) < ns {
            self.call()?;
        }
        Ok(())
    }

    fn play(&mut self) -> Result<u64, String> {
        while self.control.now() < self.now {
            self.call()?;
        }
        self.from = self.log.len();
        self.control.play()
    }

    /// The frame on which a beat's click began, in a round since the last Play. It runs on until the click was made.
    fn beat(&mut self, round: usize, beat: u32) -> Result<u64, String> {
        let limit = self.now + 40 * u64::from(RATE);
        loop {
            let click = |heard: &&Heard| heard.on && heard.note == BEAT | beat;
            if let Some(heard) = self.log[self.from..].iter().filter(click).nth(round) {
                return Ok(heard.frame);
            }
            if self.now > limit {
                return Err(format!("beat {beat} of round {round} never came"));
            }
            self.call()?;
        }
    }

    /// The frames on which a note of the round began or ended, since the last Play.
    fn frames(&self, note: u32, on: bool) -> Vec<u64> {
        let wanted = |heard: &&Heard| heard.note == note && heard.on == on;
        let found = self.log[self.from..].iter().filter(wanted);
        found.map(|heard| heard.frame).collect()
    }

    /// The made-up player presses a key and lets it go. Returns the note that the engine made of it.
    fn stroke(&mut self, stroke: &Stroke) -> Result<Option<Played>, String> {
        let (down, up) = (self.heard(stroke.down), self.heard(stroke.up));
        if !stroke.together {
            self.until(down + stroke.late_ns.0)?;
        } else {
            self.until(up + stroke.late_ns.1)?;
        }
        if !self.control.press(stroke.key, 100, down) {
            return Err(format!("key {} was not taken", stroke.key));
        }
        self.until(up + stroke.late_ns.1)?;
        Ok(self.control.let_go(stroke.key, up))
    }
}

fn said(good: bool, text: String) -> Outcome {
    if good { Ok(text) } else { Err(text) }
}

/// How far a beat's stroke comes after its click, in frames, and how long the key is down.
fn after(beat: u32) -> (u64, u64) {
    (
        u64::from(beat * 7_919 + 13) % 18_000,
        2_000 + 100 * u64::from(beat),
    )
}

/// The player plays one stroke after every click of the second round. Returns each as the engine wrote it.
fn sixteen(rig: &mut Rig) -> Result<Vec<Played>, String> {
    rig.play()?;
    let mut all = Vec::new();
    for beat in 0..16 {
        let click = rig.beat(1, beat)?;
        let (by, held) = after(beat);
        let stroke = Stroke {
            down: click + by,
            up: click + by + held,
            key: 48 + beat as u8,
            late_ns: (
                u64::from(beat * 977 % 30) * 1_000_000,
                u64::from(beat * 613 % 30) * 1_000_000,
            ),
            together: beat % 3 == 2,
        };
        let played = rig
            .stroke(&stroke)?
            .ok_or(format!("the stroke after beat {beat} was not written"))?;
        all.push(played);
    }
    Ok(all)
}

/// How far the strokes lie from where they were heard, and how far their lengths are off, in ticks at most.
fn furthest(rig: &Rig, played: &[Played], shift: u64) -> (f64, f64) {
    let mut most = (0.0f64, 0.0f64);
    for (beat, note) in (0..).zip(played) {
        let (by, held) = after(beat);
        let start = Ticks::from(beat) as f64 * PPQ as f64 + rig.ticks(by + shift);
        most.0 = most.0.max((note.start as f64 - start).abs());
        most.1 = most.1.max((note.length as f64 - rig.ticks(held)).abs());
    }
    most
}

/// A hand against the clock: every note lies on the tick that was heard as its key went down.
fn where_a_note_lies(report: &mut Report) -> Result<(), String> {
    for (period, tempo) in [(128, 97), (1, 240), (64, 97), (480, 120), (2_048, 61)] {
        let mut rig = Rig::new(period, tempo)?;
        let played = sixteen(&mut rig)?;
        let (start, length) = furthest(&rig, &played, 0);
        let frame = rig.ticks(1);
        let keys = (48..).zip(&played).all(|(key, note)| note.key == key);
        let trouble = rig.control.stats().trouble;
        report.check(
            format!("a hand against the clock: {period} frames a call, {tempo} beats a minute"),
            said(
                played.len() == 16 && keys && start <= frame + 1.0 && length <= frame + 1.0 && trouble == 0,
                format!(
                    "16 notes; the furthest lies {start:.2} ticks from where it was heard, and a length is off by \
                     {length:.2} at most (a frame is {frame:.2} ticks); trouble {trouble}"
                ),
            ),
        );
    }
    Ok(())
}

/// The round plays the notes where the hand was, and Tighten moves them while it goes round.
fn the_round_and_tighten(report: &mut Report) -> Result<(), String> {
    let mut rig = Rig::new(128, 97)?;
    let played = sixteen(&mut rig)?;
    let mut document = Document::new();
    for note in &played {
        document.played(note.start, note.length, note.key, note.velocity);
    }
    rig.control.apply(&document.view())?;

    // Round 3 and 4: each note begins as many frames after its click as the hand was, once a round.
    rig.beat(5, 0)?;
    let mut off = 0u64;
    let mut once = true;
    for round in [3, 4] {
        for beat in 0..16 {
            let click = rig.beat(round, beat)?;
            let next = if beat < 15 {
                rig.beat(round, beat + 1)?
            } else {
                rig.beat(round + 1, 0)?
            };
            let begun: Vec<u64> = rig
                .frames(beat + 1, true)
                .into_iter()
                .filter(|f| (click..next).contains(f))
                .collect();
            once &= begun.len() == 1;
            off = off.max(
                begun
                    .first()
                    .map_or(u64::MAX, |f| (f - click).abs_diff(after(beat).0)),
            );
        }
    }
    report.check(
        "the round plays each note where the hand was",
        said(
            once && off <= 1,
            format!("every note once a round, at most {off} frames from the hand's place after its click"),
        ),
    );

    // Tighten, all of the way: every note begins on the frame of its line.
    document.tighten(ALL);
    let view = document.view();
    let on_lines = view.iter().all(|note| note.start % (PPQ / 4) == 0);
    rig.control.apply(&view)?;
    let mut off = 0u64;
    for note in &view {
        let beat = (note.start / PPQ) as u32;
        let click = rig.beat(7, beat)?;
        let next = rig.beat(8, 0)?;
        let line = click + rig.control.frame_of(note.start)
            - rig.control.frame_of(Ticks::from(beat) * PPQ);
        let begun: Vec<u64> = rig
            .frames(note.id, true)
            .into_iter()
            .filter(|f| (click..next).contains(f))
            .collect();
        off = off.max(begun.first().map_or(u64::MAX, |f| f.abs_diff(line)));
    }
    report.check(
        "Tighten, all of the way: every note begins on the frame of its line",
        said(
            on_lines && off <= 1,
            format!("16 notes on lines of sixteenths, at most {off} frames from the line's frame"),
        ),
    );

    // Tighten is turned back while a note sounds: the note that is moved ends on that frame, and nothing hangs.
    let click = rig.beat(9, 0)?;
    let long = Stroke {
        down: click + 3_000,
        up: click + 50_000,
        key: 40,
        late_ns: (0, 0),
        together: false,
    };
    let long = rig.stroke(&long)?.ok_or("the long note was not written")?;
    let id = document
        .played(long.start, long.length, long.key, long.velocity)
        .ok_or("no room")?;
    rig.control.apply(&document.view())?;
    let click = rig.beat(11, 0)?;
    rig.until(rig.called(click + 20_000))?;
    let begun = rig.frames(id, true).last().copied();
    document.tighten(0);
    let at = rig.control.apply(&document.view())?;
    rig.beat(12, 0)?;
    let ended = rig.frames(id, false).last().copied();
    report.check(
        "Tighten is turned while a note sounds: the note that is moved ends on that frame",
        said(
            begun.is_some_and(|begun| (click..click + 2).contains(&begun)) && ended == Some(at),
            format!("it began on frame {begun:?}, the change was heard from {at}, and it ended on {ended:?}"),
        ),
    );
    // And what the round plays is what was played again, to the frame.
    let click = rig.beat(13, 0)?;
    rig.beat(14, 0)?;
    let back = rig.frames(id, true).last().copied();
    report.check(
        "Tighten turned back to 0: the note is where it was played",
        said(
            back.is_some_and(|back| (back - click).abs_diff(3_000) <= 1),
            format!("{back:?}, 3,000 frames after the click on {click}"),
        ),
    );

    // Stop. Every note that began has ended, and after the release there is silence.
    rig.control.stop()?;
    rig.until(rig.called(rig.now + u64::from(RATE)))?;
    rig.keep = true;
    rig.until(rig.called(rig.now + u64::from(RATE) / 2))?;
    let mut sounding = 0i64;
    for heard in &rig.log {
        sounding += if heard.on { 1 } else { -1 };
    }
    let silent = rig.out.iter().all(|x| *x == 0.0);
    let trouble = rig.control.stats().trouble;
    report.check(
        "after Stop nothing hangs",
        said(
            sounding == 0 && silent && trouble == 0 && rig.out.len() >= 24_000,
            format!(
                "{} notes began and as many ended; a second later the output is silent; trouble {trouble}",
                rig.log.len() / 2
            ),
        ),
    );
    Ok(())
}

/// The round's end: a key held over it, a press just before and just after it, a key held for more than a round.
fn the_rounds_end(report: &mut Report) -> Result<(), String> {
    let mut rig = Rig::new(128, 120)?;
    let mut document = Document::new();
    rig.play()?;
    let (down, up) = (rig.beat(0, 15)? + 100, rig.beat(1, 1)? + 50);
    let over = Stroke {
        down,
        up,
        key: 60,
        late_ns: (4_000_000, 9_000_000),
        together: false,
    };
    let over = rig
        .stroke(&over)?
        .ok_or("the note over the end was not written")?;
    let want = (15.0 * PPQ as f64 + rig.ticks(100), rig.ticks(up - down));
    let near = |a: Ticks, b: f64| (a as f64 - b).abs() <= 2.0;
    report.check(
        "a key held over the round's end is one note",
        said(
            near(over.start, want.0)
                && near(over.length, want.1)
                && over.start + over.length > ROUND,
            format!(
                "it begins on tick {} and lasts {}: {} ticks beyond the end",
                over.start,
                over.length,
                over.start + over.length - ROUND
            ),
        ),
    );
    let id = document
        .played(over.start, over.length, over.key, over.velocity)
        .ok_or("no room")?;
    rig.control.apply(&document.view())?;
    // In the round it is struck once and sounds through the end: nothing of it begins or ends there.
    let (from, seam, to) = (rig.beat(3, 0)?, rig.beat(4, 0)?, rig.beat(5, 0)?);
    let (begun, ended) = (rig.frames(id, true), rig.frames(id, false));
    let inside = |frames: &[u64]| {
        frames
            .iter()
            .filter(|f| (from..to).contains(f))
            .copied()
            .collect::<Vec<u64>>()
    };
    let (begun, ended) = (inside(&begun), inside(&ended));
    let (first, last) = (rig.beat(3, 15)? + 100, rig.beat(4, 1)? + 50);
    report.check(
        "over the round's end it sounds through: struck once, and nothing begins or ends at the end",
        said(
            begun.len() == 2
                && ended.len() == 2
                && begun[0].abs_diff(first) <= 1
                && ended[1].abs_diff(last) <= 1
                && !begun.contains(&seam)
                && !ended.contains(&seam),
            format!("in two rounds it began on {begun:?} and ended on {ended:?}; the end between is frame {seam}"),
        ),
    );
    // Stop while its first part sounds: it ends there, and does not wait for a rest that will not come.
    let third = rig.beat(5, 15)? + 100;
    rig.until(rig.called(third + 2_000))?;
    let stopped = rig.control.stop()?;
    rig.until(rig.called(rig.now + 24_000))?;
    let (begun, ended) = (rig.frames(id, true), rig.frames(id, false));
    report.check(
        "Stop while such a note sounds before the round's end: it ends on that frame",
        said(
            begun.last().is_some_and(|begun| begun.abs_diff(third) <= 1)
                && ended.last() == Some(&stopped)
                && begun.len() == ended.len(),
            format!(
                "it began on frame {:?}, Stop was on {stopped}, it ended on {:?}",
                begun.last(),
                ended.last()
            ),
        ),
    );
    // Played from the beginning, its rest alone is silent: a note sounds only if its beginning was played.
    let began = rig.play()?;
    let first = rig.beat(0, 15)? + 100;
    rig.beat(1, 2)?;
    let begun = rig.frames(id, true);
    report.check(
        "played from the beginning, the rest of such a note is silent until its beginning was played",
        said(
            begun.first().is_some_and(|f| f.abs_diff(first) <= 1),
            format!("the round began on frame {began}, the note on {:?}", begun.first()),
        ),
    );

    // Ten frames before the end was heard, and ten frames after it.
    let end = rig.beat(2, 0)?;
    let before = Stroke {
        down: end - 10,
        up: end + 5,
        key: 62,
        late_ns: (7_000_000, 0),
        together: false,
    };
    let before = rig
        .stroke(&before)?
        .ok_or("the note before the end was not written")?;
    let after = Stroke {
        down: end + 10,
        up: end + 600,
        key: 64,
        late_ns: (0, 29_000_000),
        together: true,
    };
    let after = rig
        .stroke(&after)?
        .ok_or("the note after the end was not written")?;
    let ten = rig.ticks(10);
    report.check(
        "a press ten frames before the round's end lies at its end, one ten frames after it at its beginning",
        said(
            near(before.start, ROUND as f64 - ten) && near(after.start, ten),
            format!("ticks {} and {} of {ROUND}", before.start, after.start),
        ),
    );
    // Down for seventeen beats, of 24,000 frames each at this tempo.
    let down = rig.beat(3, 2)?;
    let up = down + 17 * 24_000;
    let long = Stroke {
        down,
        up,
        key: 65,
        late_ns: (0, 0),
        together: false,
    };
    let long = rig.stroke(&long)?.ok_or("the long note was not written")?;
    report.check(
        "a key held for longer than the round is a note as long as the round",
        said(
            long.length == ROUND && near(long.start, 2.0 * PPQ as f64),
            format!("from tick {}, {} ticks", long.start, long.length),
        ),
    );
    report.check(
        "no trouble at the round's end",
        said(
            rig.control.stats().trouble == 0,
            format!("{:?}", rig.control.stats()),
        ),
    );
    Ok(())
}

/// What a device does not say about its wait is made good by hand.
fn by_ear(report: &mut Report) -> Result<(), String> {
    let mut rig = Rig::new(128, 97)?;
    rig.hidden = 576;
    let late = sixteen(&mut rig)?;
    let (not_told, _) = furthest(&rig, &late, 0);
    let (told, _) = furthest(&rig, &late, 576);
    let frame = rig.ticks(1);
    report.check(
        "what the device does not say: 12 ms more wait, and every note lies 12 ms late",
        said(
            told <= frame + 1.0 && not_told >= rig.ticks(575),
            format!("{not_told:.0} ticks late, which is 576 frames"),
        ),
    );
    let mut rig = Rig::new(128, 97)?;
    rig.hidden = 576;
    let fine = rig.control.offset(12.0);
    let played = sixteen(&mut rig)?;
    let (start, _) = furthest(&rig, &played, 0);
    report.check(
        "made good by ear: with an offset of 12 ms every note lies where it was heard",
        said(
            fine && start <= frame + 1.0,
            format!("the furthest lies {start:.2} ticks off"),
        ),
    );
    Ok(())
}

/// A platform that says itself which frame is at the loudspeaker, as a browser does: nothing is left to make good.
fn told_by_the_platform(report: &mut Report) -> Result<(), String> {
    let mut rig = Rig::new(128, 97)?;
    // The device hides 12 ms, and what it does say would be counted twice if it were added to the platform's word.
    rig.hidden = 576;
    rig.told = true;
    let played = sixteen(&mut rig)?;
    let (start, length) = furthest(&rig, &played, 0);
    let frame = rig.ticks(1);
    report.check(
        "the platform says which frame is at the loudspeaker: every note lies where it was heard, with no offset",
        said(
            played.len() == 16 && start <= frame + 1.0 && length <= frame + 1.0,
            format!(
                "the device hides 576 frames and every third reading is 2 ms old; the furthest lies {start:.2} ticks \
                 off, a length {length:.2} (a frame is {frame:.2} ticks)"
            ),
        ),
    );

    // In the first second after the platform first spoke, the callback's own calls are still near. They say when a
    // call began, not when its frame was heard, and must not be asked.
    let mut rig = Rig::new(128, 97)?;
    rig.hidden = 576;
    rig.told = true;
    rig.play()?;
    let click = rig.beat(0, 1)?;
    let stroke = Stroke {
        down: click + 500,
        up: click + 3_500,
        key: 60,
        late_ns: (0, 0),
        together: false,
    };
    let soon = rig.stroke(&stroke)?;
    let expected = PPQ as f64 + rig.ticks(500);
    report.check(
        "and so does a key in the first second after the platform first spoke",
        said(
            soon.is_some_and(|note| (note.start as f64 - expected).abs() <= frame + 1.0),
            format!("{:?}, expected {expected:.0}", soon.map(|note| note.start)),
        ),
    );

    // For a page: the beat that is played on a frame, and the tick of a key that is down.
    let before = rig.control.beat_at(rig.now);
    rig.control.stop()?;
    let stopped = rig.now + 48_000;
    while rig.now < stopped {
        rig.call()?;
    }
    let none = (rig.control.beat_at(rig.now - 1), rig.control.pressed_at(60));
    rig.play()?;
    let clicks: Result<Vec<u64>, String> = (0..16).map(|beat| rig.beat(0, beat)).collect();
    let clicks = clicks?;
    let beats = (0..16).all(|beat| {
        let click = clicks[beat as usize];
        rig.control.beat_at(click) == beat && rig.control.beat_at(click + 20_000) == beat
    });
    let fifth = rig.beat(1, 4)?;
    let down = rig.heard(fifth + 1_000);
    rig.until(down)?;
    let pressed = rig.control.press(60, 100, down);
    let tick = rig.control.pressed_at(60);
    let expected = 4.0 * PPQ as f64 + rig.ticks(1_000);
    let near = tick.is_some_and(|tick| (tick as f64 - expected).abs() <= frame + 1.0);
    let other = rig.control.pressed_at(61);
    let written = rig.control.let_go(60, down + 100_000_000);
    let after = rig.control.pressed_at(60);
    report.check(
        "for a page: the beat that is played on a frame, and the tick of a key while it is down",
        said(
            (0..16).contains(&before)
                && none == (-1, None)
                && beats
                && pressed
                && near
                && other.is_none()
                && written.is_some()
                && after.is_none(),
            format!(
                "while it went: beat {before}; stopped: {none:?}; the 16 beats are right: {beats}; key 60 down 1,000 \
                 frames after the fifth click: {tick:?}, expected {expected:.0}; another key {other:?}; let go: \
                 {after:?}"
            ),
        ),
    );
    Ok(())
}

/// The same notes sound the same, whatever the size of the calls.
fn any_call_size(report: &mut Report) -> Result<(), String> {
    const FRAMES: usize = 250_000;
    let sound = |period: usize, frames: usize| -> Result<Vec<f32>, String> {
        let mut rig = Rig::new(period, 120)?;
        let mut document = Document::new();
        for (start, length, key) in [
            (100, 9_000, 60),
            (PPQ, 30_000, 64),
            (PPQ + 77, 30_000, 67),
            (ROUND - 5_000, 20_000, 48),
            (3 * PPQ, PPQ, 60),
        ] {
            document.played(start, length, key, 90).ok_or("no room")?;
        }
        rig.control.apply(&document.view())?;
        rig.keep = true;
        let began = rig.play()? as usize;
        rig.until(rig.called((began + frames) as u64))?;
        Ok(rig.out[began..began + frames].to_vec())
    };
    let reference = sound(128, FRAMES)?;
    let loud = reference.iter().fold(0.0f32, |most, x| most.max(x.abs()));
    for period in [64, 1_000, 2_048] {
        let other = sound(period, FRAMES)?;
        report.check(
            format!("the round sounds the same with calls of {period} frames as with 128"),
            check_identical(&other, &reference),
        );
    }
    let single = sound(1, 60_000)?;
    report.check(
        "and with calls of one frame",
        check_identical(&single, &reference[..60_000]),
    );
    report.check(
        "and it is no silence that was compared",
        said(loud > 0.05, format!("the loudest sample is {loud:.3}")),
    );
    Ok(())
}

/// While the round does not go, and what is refused.
fn stopped_and_refused(report: &mut Report) -> Result<(), String> {
    let mut rig = Rig::new(128, 120)?;
    let tap = Stroke {
        down: 20_000,
        up: 30_000,
        key: 60,
        late_ns: (0, 0),
        together: false,
    };
    let written = rig.stroke(&tap)?;
    rig.until(rig.called(rig.now + 4_800))?;
    let sounded = rig.frames(0, true).len() == 1 && rig.frames(0, false).len() == 1;
    report.check(
        "while the round does not go, a key sounds and nothing is written",
        said(
            written.is_none() && sounded,
            format!("{written:?}; it began and ended once: {sounded}"),
        ),
    );
    // A press and its release that arrive together would be no sound at all.
    let quick = Stroke {
        down: 60_000,
        up: 60_010,
        key: 61,
        late_ns: (0, 0),
        together: true,
    };
    rig.stroke(&quick)?;
    rig.until(rig.called(rig.now + 4_800))?;
    let (on, off) = (rig.frames(0, true), rig.frames(0, false));
    let lasted = (on.len() == 2 && off.len() == 2).then(|| off[1] - on[1]);
    report.check(
        "a tap whose press and release arrive together sounds for 20 ms",
        said(
            lasted == Some(u64::from(RATE) / 50),
            format!("it sounded for {lasted:?} frames"),
        ),
    );
    rig.play()?;
    let click = rig.beat(0, 1)?;
    rig.until(rig.heard(click))?;
    let down = rig.control.press(62, 100, rig.heard(click))
        && rig.control.press(63, 100, rig.heard(click));
    rig.until(rig.heard(click + 5_000))?;
    let going = rig.control.is_playing();
    rig.control.stop()?;
    let stopped = !rig.control.is_playing();
    let written = rig.control.let_go(62, rig.heard(click + 9_000));
    // The round goes again before the other key comes up.
    rig.play()?;
    let again = rig.beat(0, 1)?;
    rig.until(rig.heard(again))?;
    let later = rig.control.let_go(63, rig.heard(again));
    rig.control.stop()?;
    report.check(
        "a key that is still down at Stop is not written, also if the round goes again before it comes up",
        said(
            down && going && stopped && written.is_none() && later.is_none(),
            format!("it went: {going}; it stopped: {stopped}; written: {written:?}, {later:?}"),
        ),
    );

    let (mut asked, mut refused) = (0, Vec::new());
    let mut refuse = |what: &str, was: bool| {
        asked += 1;
        if !was {
            refused.push(what.to_string());
        }
    };
    refuse("a tempo of 39", rig.control.set_tempo(39).is_err());
    refuse("a tempo of 241", rig.control.set_tempo(241).is_err());
    refuse("an offset that is no number", !rig.control.offset(f64::NAN));
    refuse(
        "an offset of more than a second",
        !rig.control.offset(1_000.5),
    );
    refuse(
        "key 128",
        !rig.control.press(128, 100, 0) && rig.control.let_go(128, 0).is_none(),
    );
    let note = |id, start, length, key| crate::phrase::Note {
        id,
        start,
        length,
        key,
        velocity: 90,
    };
    for (what, bad) in [
        (
            "a note that begins at the round's end",
            note(1, ROUND, 10, 60),
        ),
        ("a note with no length", note(1, 0, 0, 60)),
        ("a note longer than the round", note(1, 0, ROUND + 1, 60)),
        ("a note with no number", note(0, 0, 10, 60)),
        ("a note with a beat's number", note(BEAT, 0, 10, 60)),
        ("a note on key 128", note(1, 0, 10, 128)),
    ] {
        // In the app's own words: the sequencer would refuse some of them too, and say less.
        let answer = rig.control.apply(&[bad]);
        refuse(
            what,
            answer == Err("these are not notes of the round".into()),
        );
    }
    let none = rig.control.apply(&[]).is_ok();
    let one = rig.control.apply(&[note(1, 0, 10, 60)]).is_ok();
    refuse(
        "another tempo while there are notes",
        one && rig.control.set_tempo(100)
            == Err("the notes were played to this tempo: clear them first".into()),
    );
    report.check(
        "what cannot be is refused, and nothing changes",
        said(
            refused.is_empty() && asked == 12 && none && rig.control.tempo() == 120,
            format!(
                "{} of {asked}; not refused: {refused:?}; no notes at all are fine: {none}; the tempo is {}",
                asked - refused.len(),
                rig.control.tempo()
            ),
        ),
    );

    // More presses than can wait: the ones too many are refused, and a release that found no room is sent later.
    let mut rig = Rig::new(128, 120)?;
    let taken = (0..100u8)
        .filter(|key| rig.control.press(*key, 100, 0))
        .count();
    let let_go = (0..100u8)
        .filter(|key| rig.control.let_go(*key, 0).is_none())
        .count();
    for _ in 0..400 {
        rig.call()?;
    }
    let (begun, ended) = (rig.frames(0, true).len(), rig.frames(0, false).len());
    report.check(
        "more presses than can wait: the rest is refused, and no key that sounded hangs",
        said(
            taken < 100 && taken > 0 && let_go == 100 && begun == taken && ended == taken,
            format!("{taken} of 100 presses taken; {begun} keys began and {ended} ended"),
        ),
    );
    Ok(())
}

/// Nothing asks for memory while the round goes: not the callback, and not the control side between two changes.
fn no_memory(report: &mut Report) -> Result<(), String> {
    let mut rig = Rig::new(128, 120)?;
    let mut document = Document::new();
    document.played(0, PPQ, 60, 90);
    document.played(ROUND - PPQ, 2 * PPQ, 64, 90);
    rig.control.apply(&document.view())?;
    rig.play()?;
    let click = rig.beat(1, 0)?;
    let watch = AllocWatch::start();
    let mut written = 0;
    for beat in 0..8 {
        let stroke = Stroke {
            down: click + beat * 24_000 + 500,
            up: click + beat * 24_000 + 9_000,
            key: 70,
            late_ns: (3_000_000, 5_000_000),
            together: beat % 2 == 0,
        };
        written += usize::from(rig.stroke(&stroke)?.is_some());
    }
    let outcome = watch.check_none();
    report.check(
        "no memory is asked for while it plays and keys are pressed",
        outcome.and_then(|none| {
            said(
                written == 8,
                format!("8 strokes over 4 seconds, each written: {none}"),
            )
        }),
    );
    Ok(())
}

/// A part of the self-test. It says its checks to the report, or why it could not go on.
type Part = fn(&mut Report) -> Result<(), String>;

/// Run every check.
pub fn run() -> Report {
    let mut report = Report::new();
    let parts: [(&str, Part); 8] = [
        ("a hand against the clock", where_a_note_lies),
        ("the round and Tighten", the_round_and_tighten),
        ("the round's end", the_rounds_end),
        ("by ear", by_ear),
        ("told by the platform", told_by_the_platform),
        ("any call size", any_call_size),
        ("stopped and refused", stopped_and_refused),
        ("no memory", no_memory),
    ];
    for (name, part) in parts {
        if let Err(error) = part(&mut report) {
            report.check(format!("{name}: it ran to its end"), Err(error));
        }
    }
    report
}
