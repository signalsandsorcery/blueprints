//! The self-test: the whole engine, run with no audio device, and proof of what it rendered.
//!
//! 1. **The null test.** Three notes through the engine must equal, sample for sample, three bare voices that are
//!    started, ticked and added up here by hand. That proves the exact frames, and that the frame and the limiter add
//!    nothing of their own to a sound under the ceiling.
//! 2. **A knob on the beat.** A tune that turns the cutoff on its second beat must equal one bare voice whose cutoff
//!    is moved here by hand from that frame on.
//! 3. **No clicks.** A 17th note, a knob that jumps, and everything off at once.
//! 4. **The counters.** Nothing refused, no bad number, the ceiling held, and no allocation while it plays.

use aethergate::Offline;
use blueprint_testkit::{
    AllocWatch, Outcome, Report, check_ceiling, check_identical, check_null, check_silent,
    check_zero, from_db, largest_step, peak,
};
use cantrips_synth::{Playing, Voice, hz};

use crate::engine::{self, Control, Frame, NOTES};
use crate::tune::DEMO;
use crate::voice::{
    CUTOFF, GLIDE, MyVoice, RELEASE, RESONANCE, SHAPE, SWEEP, VOICES, VOLUME, WOBBLE, defaults,
};

const RATE: u32 = 48_000;
const BLOCK: usize = 256;
/// The frames a voice fades for when it is taken away.
const FADE: usize = 240;

type Scenario = fn(&mut Report) -> Result<(), String>;

/// Run every scenario and return the report.
pub fn run() -> Report {
    let scenarios: [(&str, Scenario); 9] = [
        ("three notes", three_notes),
        ("a knob on the beat", on_the_beat),
        ("block sizes", block_sizes),
        ("the 17th note", seventeenth),
        ("a knob that jumps", knob),
        ("one voice", one_voice),
        ("the ceiling", ceiling),
        ("the tune", tune),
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

/// The engine with no device, and everything it has rendered so far.
struct Rig {
    renderer: Offline,
    control: Control,
    left: Vec<f32>,
    right: Vec<f32>,
    scratch: Vec<f32>,
}

impl Rig {
    fn new() -> Result<Rig, String> {
        let (renderer, control) = engine::offline(RATE, BLOCK as u32)?;
        Ok(Rig {
            renderer,
            control,
            left: Vec::new(),
            right: Vec::new(),
            scratch: vec![0.0; 2 * BLOCK],
        })
    }

    /// Render up to frame `until`, in blocks of these sizes, one after another.
    fn render_to(&mut self, until: Frame, sizes: &[usize]) {
        for size in sizes.iter().cycle() {
            let left = until.saturating_sub(self.left.len() as Frame) as usize;
            if left == 0 {
                break;
            }
            let block = &mut self.scratch[..2 * left.min(*size)];
            self.renderer.render(block);
            for frame in block.as_chunks::<2>().0 {
                self.left.push(frame[0]);
                self.right.push(frame[1]);
            }
        }
    }

    fn send(&mut self, sent: bool) -> Result<(), String> {
        sent.then_some(())
            .ok_or_else(|| "the queue to the audio side is full".to_string())
    }

    fn note(
        &mut self,
        id: u64,
        key: f32,
        velocity: f32,
        on: Frame,
        off: Frame,
    ) -> Result<(), String> {
        let sent = self.control.note_on(id, key, velocity, on) && self.control.note_off(id, off);
        self.send(sent)
    }

    fn set(&mut self, control: usize, value: f32, at: Frame) -> Result<(), String> {
        let sent = self.control.set(control, value, at);
        self.send(sent)
    }
}

fn expect(fine: bool, text: String) -> Outcome {
    if fine { Ok(text) } else { Err(text) }
}

/// Three notes at three frames, against three voices by hand.
fn three_notes(report: &mut Report) -> Result<(), String> {
    // (key, how hard, the frame the key goes down on, the frame it goes up on)
    let notes = [
        (45.0f32, 0.4f32, 1_000usize, 20_000usize),
        (52.0, 0.35, 1_777, 20_000),
        (57.0, 0.45, 3_001, 22_222),
    ];
    let frames = RATE as usize;
    let mut rig = Rig::new()?;
    for (n, (key, velocity, on, off)) in notes.into_iter().enumerate() {
        rig.note(n as u64, key, velocity, on as Frame, off as Frame)?;
    }
    rig.render_to(frames as Frame, &[BLOCK]);

    // The reference: no engine, no instrument. The kit's frame gives each new note the first voice that is free, and
    // adds the voices up in their order.
    let controls = defaults();
    let mut reference = vec![0.0f32; frames];
    for (n, (key, velocity, on, off)) in notes.into_iter().enumerate() {
        let mut voice = MyVoice::new(RATE, n);
        let note = Playing {
            key,
            pitch: key,
            hz: hz(key),
            velocity,
        };
        voice.start(&note);
        for (frame, sum) in reference.iter_mut().enumerate().skip(on) {
            if frame == off {
                voice.release();
            }
            *sum += voice.tick(&note, &controls)[0];
        }
    }

    let ceiling = from_db(-3.0) as f32;
    report.check(
        "three notes: loud enough to mean something, and under the ceiling",
        expect(
            peak(&reference) > 0.1 && peak(&reference) < ceiling,
            format!("peak {:.3}, ceiling {ceiling:.3}", peak(&reference)),
        ),
    );
    report.check(
        "three notes: the engine gives the sum of three bare voices, sample for sample",
        check_identical(&rig.left, &reference),
    );
    report.check(
        "three notes: right is left",
        check_identical(&rig.right, &rig.left),
    );
    report.check(
        "three notes: silence before the first",
        check_silent(&rig.left, 0..1_000),
    );
    // One frame late is seen: the same reference, moved by a frame, is far from equal.
    let moved = check_identical(&rig.left[1..], &reference[..frames - 1]);
    report.check(
        "three notes: the check would see a note one frame late",
        expect(moved.is_err(), "a render moved by one frame differs".into()),
    );
    Ok(())
}

/// A tune that turns the cutoff exactly on its second beat, against one voice by hand.
fn on_the_beat(report: &mut Report) -> Result<(), String> {
    let (key, velocity) = (45.0f32, 0.5f32);
    let beat = DEMO.frame_of(1.0, RATE) as usize;
    let frames = 2 * beat;
    let mut rig = Rig::new()?;
    rig.set(SWEEP, 0.0, 0)?;
    rig.note(1, key, velocity, 0, frames as Frame)?;
    rig.set(CUTOFF, 4_000.0, beat as Frame)?;
    rig.render_to(frames as Frame, &[BLOCK]);

    // The reference: one bare voice. From the beat on its cutoff goes to the new value along a straight line, in the
    // 960 frames that 20 ms are at this rate. A control's first step is made on the frame of its change.
    let mut controls = defaults();
    controls[SWEEP] = 0.0;
    let from = controls[CUTOFF];
    let mut voice = MyVoice::new(RATE, 0);
    let note = Playing {
        key,
        pitch: key,
        hz: hz(key),
        velocity,
    };
    voice.start(&note);
    let mut reference = vec![0.0f32; frames];
    for (frame, sample) in reference.iter_mut().enumerate() {
        if frame >= beat {
            let way = ((frame - beat + 1) as f32 / 960.0).min(1.0);
            controls[CUTOFF] = from + (4_000.0 - from) * way;
        }
        *sample = voice.tick(&note, &controls)[0];
    }
    report.check(
        "a knob on the beat: the cutoff begins to move on the beat's own frame",
        check_null(&rig.left, &reference, -100.0),
    );
    // The same reference with the knob turned one frame late is told apart.
    let late = check_null(&rig.left[beat + 1..], &reference[beat..frames - 1], -100.0);
    report.check(
        "a knob on the beat: the check would see it one frame late",
        expect(
            late.is_err(),
            "a reference moved by one frame differs".into(),
        ),
    );
    Ok(())
}

/// The demo tune with three knobs turned on the way.
fn turned(sizes: &[usize]) -> Result<Vec<f32>, String> {
    let mut rig = Rig::new()?;
    rig.control.play(&DEMO, 0).ok_or("no room for the tune")?;
    rig.set(CUTOFF, 3_000.0, 30_001)?;
    rig.set(RESONANCE, 6.0, 70_000)?;
    rig.set(SHAPE, 3.0, 100_003)?;
    rig.render_to(3 * Frame::from(RATE), sizes);
    Ok(rig.left)
}

/// The same audio for any block size.
fn block_sizes(report: &mut Report) -> Result<(), String> {
    let even = turned(&[BLOCK])?;
    for (label, sizes) in [("64", &[64][..]), ("ragged", &[1, 7, 255, 256, 31][..])] {
        report.check(
            format!("block sizes: {label} gives the same audio as 256"),
            check_identical(&turned(sizes)?, &even),
        );
    }
    Ok(())
}

/// Sixteen notes are held, and one more comes.
fn seventeenth(report: &mut Report) -> Result<(), String> {
    let at = 24_000usize;
    let mut rig = Rig::new()?;
    rig.set(SHAPE, 0.0, 0)?; // sines: the sound's own steps are small, so a click would stand out
    rig.set(SWEEP, 0.0, 0)?;
    rig.set(CUTOFF, 20_000.0, 0)?;
    for n in 0..NOTES as u64 {
        rig.note(n, 36.0 + 2.0 * n as f32, 0.12, 0, 40_000)?;
    }
    rig.note(99, 50.0, 0.12, at as Frame, 40_000)?;
    rig.render_to(36_000, &[BLOCK]);
    let stats = rig.control.stats();
    report.check(
        "the 17th note: sixteen voices sound after it, and nothing was refused",
        expect(
            stats.sounding == NOTES as u32 && stats.trouble == 0,
            format!("{stats:?}"),
        ),
    );
    // The oldest note fades for 5 ms while the new one begins. No step may be larger than the sound's own.
    let (before, _) = largest_step(&rig.left[at - 4_000..at]);
    let (around, frame) = largest_step(&rig.left[at - 1..at + 2 * FADE]);
    report.check(
        "the 17th note: the oldest is taken away without a click",
        expect(
            before > 0.0 && around <= 1.5 * before,
            format!(
                "largest step {around:.5} at frame {}, {before:.5} before",
                at - 1 + frame
            ),
        ),
    );
    Ok(())
}

/// The cutoff jumps over almost its whole range while a chord sounds.
fn knob(report: &mut Report) -> Result<(), String> {
    let at = 24_000usize;
    let chord = |jump: bool| -> Result<Vec<f32>, String> {
        let mut rig = Rig::new()?;
        rig.set(CUTOFF, 150.0, 0)?;
        rig.set(SWEEP, 0.0, 0)?;
        for (n, key) in [45.0, 52.0, 57.0].into_iter().enumerate() {
            rig.note(n as u64, key, 0.4, 0, 40_000)?;
        }
        if jump {
            rig.set(CUTOFF, 15_000.0, at as Frame)?;
        }
        rig.render_to(36_000, &[BLOCK]);
        Ok(rig.left)
    };
    let (stays, jumps) = (chord(false)?, chord(true)?);
    report.check(
        "a knob that jumps: nothing differs before its frame",
        check_identical(&jumps[..at], &stays[..at]),
    );
    // The control glides for 20 ms, so the two sounds part slowly. A control that took its new value at once would
    // make a difference of the size of the sound in the first frame.
    let level = peak(&stays[at - 2_400..at]);
    let worst = (0..48)
        .map(|k| (jumps[at + k] - stays[at + k]).abs() / (k + 1) as f32)
        .fold(0.0f32, f32::max);
    report.check(
        "a knob that jumps: the sound follows it gradually",
        expect(
            level > 0.01 && worst <= 0.02 * level,
            format!(
                "at most {:.2} % of the sound's level per frame in the first millisecond",
                100.0 * worst / level
            ),
        ),
    );
    let after = peak(&jumps[at + 4_800..at + 9_600]);
    report.check(
        "a knob that jumps: and it was heard in the end",
        expect(
            after > 1.2 * level,
            format!("the level went from {level:.3} to {after:.3}"),
        ),
    );
    Ok(())
}

/// One voice: three keys are down, one note sounds. That a new key glides and does not start the note again is
/// proved in the kit's own tests, where a test voice can say how often it was started.
fn one_voice(report: &mut Report) -> Result<(), String> {
    let mut rig = Rig::new()?;
    rig.set(VOICES, 1.0, 0)?;
    rig.set(GLIDE, 0.05, 0)?;
    rig.set(RELEASE, 0.02, 0)?;
    rig.note(1, 45.0, 0.8, 100, 30_000)?;
    rig.note(2, 52.0, 0.8, 8_000, 20_000)?;
    rig.note(3, 57.0, 0.8, 14_000, 18_000)?;
    rig.render_to(24_000, &[BLOCK]);
    let held = rig.control.stats();
    rig.render_to(48_000, &[BLOCK]);
    let ended = rig.control.stats();
    report.check(
        "one voice: three keys, one note, and none when all are up",
        expect(
            held.sounding == 1 && ended.sounding == 0 && ended.trouble == 0,
            format!(
                "{} sounding with keys down, {} after",
                held.sounding, ended.sounding
            ),
        ),
    );
    Ok(())
}

/// Everything as loud as the controls allow.
fn ceiling(report: &mut Report) -> Result<(), String> {
    let mut rig = Rig::new()?;
    rig.set(VOLUME, 1.0, 0)?;
    rig.set(RESONANCE, 20.0, 0)?;
    rig.set(WOBBLE, 24.0, 0)?;
    for n in 0..NOTES as u64 {
        rig.note(n, 33.0 + 3.0 * n as f32, 1.0, 10 * n, 30_000)?;
    }
    rig.render_to(48_000, &[BLOCK]);
    let limit = from_db(-3.0) as f32;
    report.check(
        "the ceiling: sixteen notes at full level stay under -3 dBFS",
        check_ceiling(&rig.left, limit),
    );
    report.check(
        "the ceiling: and they reached it",
        expect(
            peak(&rig.left) > 0.9 * limit,
            format!("peak {:.3}", peak(&rig.left)),
        ),
    );
    // Everything off at once: silent 5 ms later, and for good.
    let mut rig = Rig::new()?;
    for n in 0..NOTES as u64 {
        rig.note(n, 40.0 + 2.0 * n as f32, 0.3, 0, 90_000)?;
    }
    rig.render_to(9_984, &[BLOCK]);
    let sent = rig.control.all_sound_off();
    rig.send(sent)?;
    rig.render_to(12_032, &[BLOCK]);
    report.check(
        "the ceiling: all sound off is silence after 5 ms",
        check_silent(&rig.left, 9_984 + FADE..12_032),
    );
    Ok(())
}

/// The four bars of the demo.
fn tune(report: &mut Report) -> Result<(), String> {
    let mut rig = Rig::new()?;
    let end = rig.control.play(&DEMO, 0).ok_or("no room for the tune")?;
    let length = end + Frame::from(RATE);
    rig.render_to(length, &[BLOCK]);
    let stats = rig.control.stats();
    report.check(
        "the tune: nothing refused, no bad number",
        check_zero("messages refused or bad numbers", stats.trouble),
    );
    // The limiter is for what a player does, not for the demo: the tune is to stay under the ceiling by itself.
    let loudest = peak(&rig.left);
    report.check(
        "the tune: it sounds, and the limiter has nothing to do",
        expect(
            loudest > 0.1 && loudest < 0.6,
            format!("peak {loudest:.3}, between 0.1 and 0.6"),
        ),
    );
    let last = (length - Frame::from(RATE) / 10) as usize..length as usize;
    report.check(
        "the tune: silence a second after the last key went up",
        check_silent(&rig.left, last)
            .and_then(|silent| expect(stats.sounding == 0, format!("{silent}, no voice sounding"))),
    );
    Ok(())
}

/// No allocation while it plays, with knobs turned and voices taken away.
fn allocations(report: &mut Report) -> Result<(), String> {
    let (mut renderer, mut control) = engine::offline(RATE, BLOCK as u32)?;
    let mut block = vec![0.0f32; 2 * BLOCK];
    let mut id = 0u64;
    let mut sent = true;
    let mut run = |blocks: usize| {
        for n in 0..blocks {
            let now = control.now();
            // A note in every block, each held for a quarter of a second: more notes than voices.
            id += 1;
            let key = 36.0 + (id % 40) as f32;
            sent &= control.note_on(id, key, 0.2, now + 17) && control.note_off(id, now + 12_000);
            if n % 20 == 0 {
                let turn = (n / 20 % 10) as f32 / 10.0;
                sent &= control.set(CUTOFF, 200.0 + 8_000.0 * turn, 0);
                sent &= control.set(SHAPE, (n / 20 % 4) as f32, 0);
                sent &= control.set(VOICES, (n / 500 % 2) as f32, 0);
            }
            renderer.render(&mut block);
        }
    };
    run(200);
    let watch = AllocWatch::start();
    run(4_000);
    let outcome = watch.check_none();
    report.check("allocations: none in 21 s of notes and knobs", outcome);
    let stats = control.stats();
    report.check(
        "allocations: and it was playing",
        expect(
            sent && stats.sounding > 0 && stats.trouble == 0,
            format!("{stats:?}, every message sent: {sent}"),
        ),
    );
    Ok(())
}
