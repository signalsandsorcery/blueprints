//! The synth behind plain exported functions, for an AudioWorklet and for the page itself.
//!
//! The browser's audio thread runs one instance of this module: [`render`] is its callback, and everything else is
//! called between two callbacks. The page runs another one for what it shows: [`controls`] is the table of controls,
//! and [`wave`] and [`curve`] are the two drawings. So the page has no table and no arithmetic of its own.
//!
//! The demo tune goes round until it is stopped. Each of its half beats is a step, told to the page a little ahead of
//! the audio, so that the page can light the key of the note that is heard.

// Exporting a function under a fixed name is the only thing here that Rust calls unsafe.
#![expect(unsafe_code, reason = "exported names; there is no unsafe block")]

use std::cell::RefCell;
use std::fmt::Write;

use aethergate_web::WebRunner;
use blueprint_web::saving::{self, BLOCK, Saving, Sides};
use blueprint_web::{DARK, Lights};
use my_synth::engine::{self, Control, Frame};
use my_synth::picture;
use my_synth::tune::DEMO;
use my_synth::voice::{RELEASE, TABLE, defaults};

/// The most frames [`render`] does at once: what browsers ask a worklet for.
const MAX_FRAMES: u32 = BLOCK as u32;
/// The points of a drawing.
const POINTS: usize = 400;

/// The steps of the tune: two in each beat.
const STEPS: u32 = (DEMO.beats * 2.0) as u32;

struct Machine {
    runner: WebRunner,
    control: Control,
    lights: Lights,
    /// While the tune plays: the frame of its very first beat, and the frame up to which its rounds have been sent.
    tune: Option<(Frame, Frame)>,
}

impl Machine {
    /// The step that sounds on a frame, or [`DARK`].
    fn step_at(&self, frame: Frame) -> i32 {
        match self.tune {
            Some((first, _)) if frame >= first => {
                let rate = self.control.rate();
                let within = (frame - first) % DEMO.length(rate);
                let begins = |step: u32| DEMO.frame_of(f64::from(step) / 2.0, rate);
                (0..STEPS)
                    .rposition(|step| begins(step) <= within)
                    .map_or(DARK, |step| step as i32)
            }
            _ => DARK,
        }
    }

    /// Something is about to change from now on: the steps from here are told again.
    fn take_back(&mut self) {
        let mut lights = self.lights;
        lights.take_back(self.control.now(), |frame| self.step_at(frame));
        self.lights = lights;
    }

    /// Sends the next round of the tune when the one that plays ends within half a second.
    fn go_round(&mut self) {
        if let Some((first, sent)) = self.tune {
            let rate = self.control.rate();
            if self.control.now() + Frame::from(rate / 2) >= sent
                && self.control.play(&DEMO, sent).is_some()
            {
                self.tune = Some((first, sent + DEMO.length(rate)));
            }
        }
    }
}

/// The tune begins a twentieth of a second after Play.
fn soon(rate: u32) -> Frame {
    Frame::from(rate / 20)
}

/// What the page's own instance holds: the values the knobs show, and the last text and drawing asked for.
struct Shown {
    values: [f32; TABLE.len()],
    text: String,
    line: [f32; POINTS],
}

thread_local! {
    static MACHINE: RefCell<Option<Machine>> = const { RefCell::new(None) };
    static SHOWN: RefCell<Option<Shown>> = const { RefCell::new(None) };
}

fn with<T>(f: impl FnOnce(&mut Machine) -> T) -> Option<T> {
    MACHINE.with_borrow_mut(|machine| machine.as_mut().map(f))
}

fn shown<T>(f: impl FnOnce(&mut Shown) -> T) -> T {
    SHOWN.with_borrow_mut(|shown| {
        f(shown.get_or_insert_with(|| Shown {
            values: defaults(),
            text: String::new(),
            line: [0.0; POINTS],
        }))
    })
}

/// Build the engine at the browser's sample rate. False if it cannot run at that rate.
#[unsafe(no_mangle)]
pub extern "C" fn start(sample_rate: u32) -> bool {
    let (process, ready) = engine::deferred();
    // `WebRunner::new` prepares the process, and that sends the control side back.
    let runner = WebRunner::new(process, sample_rate, 2, MAX_FRAMES);
    let Ok(Ok(control)) = ready.try_recv() else {
        return false;
    };
    MACHINE.set(Some(Machine {
        runner,
        control,
        lights: Lights::default(),
        tune: None,
    }));
    true
}

/// Where a channel's rendered frames are. Null before [`start`]. It never moves, but the memory it is in can grow.
#[unsafe(no_mangle)]
pub extern "C" fn output(channel: usize) -> *const f32 {
    with(|m| {
        m.runner
            .planar_out_channel(channel, MAX_FRAMES as usize)
            .map(<[f32]>::as_ptr)
    })
    .flatten()
    .unwrap_or(std::ptr::null())
}

/// Render the next `frames` frames (at most 128).
#[unsafe(no_mangle)]
pub extern "C" fn render(frames: usize) {
    with(|m| {
        m.go_round();
        m.runner.render_quantum(frames);
    });
}

/// Go to the next step of the tune that begins within 50 ms, for the page's light: see [`light_step`] and
/// [`light_frame`]. Call it until it says false. After a change, steps from [`light_frame`] on are told again.
#[unsafe(no_mangle)]
pub extern "C" fn next_light() -> bool {
    with(|m| {
        let until = m.control.now() + Frame::from(m.control.rate() / 20);
        let mut lights = m.lights;
        let found = lights.next(until, |frame| m.step_at(frame));
        m.lights = lights;
        found
    })
    .unwrap_or(false)
}

/// The step told last: a half beat of the tune, counted from 0, or -1 when the tune does not play.
#[unsafe(no_mangle)]
pub extern "C" fn light_step() -> i32 {
    with(|m| m.lights.step()).unwrap_or(DARK)
}

/// The frame that step begins on.
#[unsafe(no_mangle)]
pub extern "C" fn light_frame() -> f64 {
    with(|m| m.lights.frame() as f64).unwrap_or(0.0)
}

/// The highest key that goes down on a step of the tune: the one the page lights. -1 if none does.
#[unsafe(no_mangle)]
pub extern "C" fn tune_key(step: i32) -> i32 {
    let beat = step as f32 / 2.0;
    let keys = DEMO.notes.iter().filter(|note| note.beat == beat);
    keys.map(|note| note.key as i32).max().unwrap_or(-1)
}

/// A key goes down in the next block. `id` is a number of the page's choice; the same number lets the key go.
#[unsafe(no_mangle)]
pub extern "C" fn note_on(id: u32, key: f32, velocity: f32) -> bool {
    with(|m| m.control.key_down(u64::from(id), key, velocity)).unwrap_or(false)
}

/// A key goes up in the next block, or 20 ms after it went down if that is later: a press and its release that
/// arrive together still make a sound.
#[unsafe(no_mangle)]
pub extern "C" fn note_off(id: u32) -> bool {
    with(|m| m.control.key_up(u64::from(id))).unwrap_or(false)
}

/// A control gets a new value, by its place in the table. It glides there in 20 ms.
#[unsafe(no_mangle)]
pub extern "C" fn set(control: usize, value: f32) -> bool {
    with(|m| m.control.set(control, value, 0)).unwrap_or(false)
}

/// The page was told to forget the steps from [`light_frame`] on, as the shared worklet does after every change. This
/// makes that frame the present one, so that every step from now on is told again and none is lost. A knob does not
/// move the steps.
#[unsafe(no_mangle)]
pub extern "C" fn steps_again() -> bool {
    with(Machine::take_back).is_some()
}

/// Play the four bars of the demo round and round, from a twentieth of a second ahead. Its notes have numbers of their
/// own, far above the page's.
#[unsafe(no_mangle)]
pub extern "C" fn play_tune() -> bool {
    with(|m| {
        m.take_back();
        let from = m.control.now() + soon(m.control.rate());
        m.tune = Some((from, from));
        m.go_round();
        m.tune.is_some_and(|(_, sent)| sent > from)
    })
    .unwrap_or(false)
}

/// Stop the tune, and everything else that sounds, within 5 ms.
#[unsafe(no_mangle)]
pub extern "C" fn stop_tune() -> bool {
    with(|m| {
        m.take_back();
        m.tune = None;
        m.control.all_sound_off()
    })
    .unwrap_or(false)
}

/// Voices that sound now.
#[unsafe(no_mangle)]
pub extern "C" fn sounding() -> u32 {
    with(|m| m.control.stats().sounding).unwrap_or(0)
}

/// Messages refused and bad numbers so far. It should stay 0.
#[unsafe(no_mangle)]
pub extern "C" fn trouble() -> f64 {
    with(|m| m.control.stats().trouble as f64).unwrap_or(0.0)
}

/// Write the table of controls as JSON: for each its id, name, range, starting value, unit, curve and choices. Returns
/// the text's length in bytes; [`text`] says where it is.
#[unsafe(no_mangle)]
pub extern "C" fn controls() -> usize {
    let mut json = String::from("[");
    for (n, control) in TABLE.iter().enumerate() {
        let choices: Vec<String> = control.choices.iter().map(|c| format!("\"{c}\"")).collect();
        let comma = if n == 0 { "" } else { "," };
        // The ids, names and choices are plain letters, so they need no escaping.
        let _ = write!(
            json,
            "{comma}{{\"id\":\"{}\",\"name\":\"{}\",\"min\":{},\"max\":{},\"start\":{},\"unit\":\"{:?}\",\
             \"curve\":\"{:?}\",\"choices\":[{}]}}",
            control.id,
            control.name,
            control.min,
            control.max,
            control.default,
            control.unit,
            control.curve,
            choices.join(",")
        );
    }
    json.push(']');
    shown(|s| {
        s.text = json;
        s.text.len()
    })
}

/// Where the text of the last [`controls`] is.
#[unsafe(no_mangle)]
pub extern "C" fn text() -> *const u8 {
    shown(|s| s.text.as_ptr())
}

/// The value of a control whose knob is at `position`, from 0 to 1.
#[unsafe(no_mangle)]
pub extern "C" fn value_at(control: usize, position: f32) -> f32 {
    TABLE.get(control).map_or(0.0, |c| c.value_at(position))
}

/// The knob position, from 0 to 1, of a control's value.
#[unsafe(no_mangle)]
pub extern "C" fn position_of(control: usize, value: f32) -> f32 {
    TABLE.get(control).map_or(0.0, |c| c.position_of(value))
}

/// Tell the page's instance what a control is set to, for the drawings.
#[unsafe(no_mangle)]
pub extern "C" fn show(control: usize, value: f32) {
    shown(|s| {
        if let (Some(slot), Some(row)) = (s.values.get_mut(control), TABLE.get(control)) {
            *slot = row.in_range(value);
        }
    });
}

/// How many points [`wave`] and [`curve`] give.
#[unsafe(no_mangle)]
pub extern "C" fn points() -> usize {
    POINTS
}

/// Draw two cycles of the oscillator as it is set: [`points`] values from about -1 to 1. Returns where they are.
#[unsafe(no_mangle)]
pub extern "C" fn wave() -> *const f32 {
    shown(|s| {
        picture::wave(&s.values, &mut s.line);
        s.line.as_ptr()
    })
}

/// Draw the filter's curve as it is set: [`points`] gains in dB from 20 Hz to 20 kHz. Returns where they are.
#[unsafe(no_mangle)]
pub extern "C" fn curve(sample_rate: u32) -> *const f32 {
    shown(|s| {
        picture::curve(&s.values, sample_rate, &mut s.line);
        s.line.as_ptr()
    })
}

// ───────────── A file, on the page's own instance ─────────────

/// Begin a WAV file of the demo tune, with 24 bits, or 32 for floats: once through its four bars with the values given
/// to [`show`], and on until its last note has died away. False if the engine does not run at this rate.
///
/// It makes an engine of its own, and the file has it: this instance has none afterwards.
#[unsafe(no_mangle)]
pub extern "C" fn save(sample_rate: u32, bits: u32) -> bool {
    let starts = start(sample_rate);
    let engine = MACHINE.take().filter(|_| starts);
    let Some(mut m) = engine else {
        return false;
    };
    let values = shown(|s| s.values);
    let set = values
        .iter()
        .enumerate()
        .all(|(control, value)| m.control.set(control, *value, 0));
    let from = soon(sample_rate);
    let (true, Some(end)) = (set, m.control.play(&DEMO, from)) else {
        return false;
    };
    // The envelope falls by 60 dB in the release's time and is silent at 100 dB.
    let dies = f64::from(sample_rate) * (f64::from(values[RELEASE]) * 5.0 / 3.0 + 0.05);
    let frames = end - from + dies as Frame;
    let render = move |sides: &mut Sides| {
        m.runner.render_quantum(BLOCK);
        for (channel, side) in sides.iter_mut().enumerate() {
            if let Some(block) = m.runner.planar_out_channel(channel, BLOCK) {
                side.copy_from_slice(block);
            }
        }
    };
    saving::begin(Saving::new(sample_rate, from, frames, bits, render))
}

/// Make the next bytes of the file. False when it is complete.
#[unsafe(no_mangle)]
pub extern "C" fn save_piece() -> bool {
    saving::piece()
}

/// Where the bytes are that are ready.
#[unsafe(no_mangle)]
pub extern "C" fn saved() -> *const u8 {
    saving::at()
}

/// How many there are.
#[unsafe(no_mangle)]
pub extern "C" fn saved_bytes() -> usize {
    saving::count()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn line(from: *const f32) -> Vec<f32> {
        // The tests read the drawing through the library, not through the pointer.
        assert!(!from.is_null());
        shown(|s| s.line.to_vec())
    }

    #[test]
    fn the_table_is_json_with_every_control() {
        let length = controls();
        let json = shown(|s| s.text.clone());
        assert_eq!(json.len(), length);
        assert!(json.starts_with("[{\"id\":\"shape\"") && json.ends_with("]}]"));
        assert_eq!(json.matches("\"id\":").count(), TABLE.len());
        assert!(json.contains("\"choices\":[\"Sine\",\"Triangle\",\"Saw\",\"Pulse\"]"));
        assert!(json.contains(
            "\"id\":\"cutoff\",\"name\":\"Cutoff\",\"min\":20,\"max\":20000,\"start\":900"
        ));
        assert!(json.contains("\"unit\":\"Hertz\",\"curve\":\"Log\""));
        // Balanced, and no stray quote: the page reads it with JSON.parse.
        assert_eq!(json.matches('{').count(), json.matches('}').count());
        assert_eq!(json.matches('"').count() % 2, 0);
    }

    #[test]
    fn a_knob_position_and_its_value_go_both_ways() {
        let cutoff = TABLE.iter().position(|c| c.id == "cutoff").unwrap();
        assert!((value_at(cutoff, 1.0) - 20_000.0).abs() < 0.01);
        assert!((position_of(cutoff, value_at(cutoff, 0.37)) - 0.37).abs() < 1e-5);
        assert_eq!(value_at(99, 0.5), 0.0);
    }

    #[test]
    fn the_drawings_follow_what_is_shown() {
        let shape = TABLE.iter().position(|c| c.id == "shape").unwrap();
        show(shape, 0.0);
        let sine = line(wave());
        show(shape, 3.0);
        let square = line(wave());
        assert_eq!(sine.len(), points());
        assert!(sine[50] > 0.9 && square[50] > 0.9 && (sine[20] - square[20]).abs() > 0.2);
        let cutoff = TABLE.iter().position(|c| c.id == "cutoff").unwrap();
        show(cutoff, 200.0);
        let dark = line(curve(48_000));
        show(cutoff, 5_000.0);
        let bright = line(curve(48_000));
        assert!(
            dark[300] < bright[300] - 20.0,
            "{} {}",
            dark[300],
            bright[300]
        );
        show(99, 1.0); // no such control: nothing happens
    }

    #[test]
    fn the_tune_goes_round_and_its_steps_are_told_on_their_frames() {
        assert!(start(48_000) && play_tune());
        let rate = 48_000;
        let round = DEMO.length(rate);
        let mut told = Vec::new();
        let mut loudest = 0.0f32;
        // Two rounds and a little more, in the worklet's blocks.
        for _ in 0..(2 * round + 30_000) / 128 {
            render(128);
            while next_light() {
                told.push((light_step(), light_frame() as u64));
            }
            let left = with(|m| m.runner.planar_out_channel(0, 128).map(<[f32]>::to_vec));
            for sample in left.flatten().unwrap_or_default() {
                loudest = loudest.max(sample.abs());
            }
        }
        // The first beat is a twentieth of a second in, and every half beat after it is a step, round after round.
        let first = 2_400;
        for (n, (step, frame)) in told.iter().enumerate() {
            let (rounds, within) = (n as u64 / u64::from(STEPS), n as u32 % STEPS);
            let expected = first + rounds * round + DEMO.frame_of(f64::from(within) / 2.0, rate);
            assert_eq!((*step, *frame), (within as i32, expected), "step {n}");
        }
        assert!(told.len() > 2 * STEPS as usize, "{}", told.len());
        assert!(loudest > 0.1 && loudest < 0.6, "{loudest}");
        assert_eq!(trouble(), 0.0);
        // The top line of the first bar is A, C, E, C.
        assert_eq!([0, 1, 2, 3].map(|step| tune_key(step)), [69, 72, 76, 72]);
        assert_eq!(tune_key(99), -1);

        // Stopped: the light goes dark from now on, and it is silent after the fade.
        let now = with(|m| m.control.now()).unwrap();
        assert!(stop_tune());
        render(128);
        assert!(next_light());
        assert_eq!((light_step(), light_frame() as u64), (DARK, now));
        for _ in 0..20 {
            render(128);
        }
        assert_eq!(sounding(), 0);
        assert!(!next_light());
    }

    #[test]
    fn a_key_let_go_before_the_next_block_still_sounds_and_then_is_silent() {
        assert!(start(48_000));
        // Both reach the engine in the same block, as from a page that was busy for a moment.
        assert!(note_on(57, 57.0, 0.8) && note_off(57));
        let mut loudest = (0.0f32, 0.0f32);
        for block in 0..375 {
            render(128);
            let left = with(|m| m.runner.planar_out_channel(0, 128).map(<[f32]>::to_vec));
            let out = left.flatten().unwrap_or_default();
            let peak = out.iter().fold(0.0f32, |most, x| most.max(x.abs()));
            if block < 188 {
                loudest.0 = loudest.0.max(peak);
            } else {
                loudest.1 = loudest.1.max(peak);
            }
        }
        assert!(loudest.0 > 0.05, "the key made no sound: {}", loudest.0);
        assert_eq!((loudest.1, sounding(), trouble()), (0.0, 0, 0.0));
    }

    /// The left side of the next frames that the worklet would play.
    fn heard(frames: usize) -> Vec<f32> {
        let mut all = Vec::new();
        while all.len() < frames {
            render(BLOCK);
            let block = with(|m| m.runner.planar_out_channel(0, BLOCK).map(<[f32]>::to_vec));
            all.extend(block.flatten().unwrap_or_default());
        }
        all
    }

    /// The left side of the last frames of a file of floats.
    fn filed(frames: usize) -> Vec<f32> {
        let file = saving::whole();
        let sound = file[file.len() - 8 * frames..].as_chunks::<8>().0;
        let left = sound.iter().map(|f| [f[0], f[1], f[2], f[3]]);
        left.map(f32::from_le_bytes).collect()
    }

    #[test]
    fn the_file_is_the_tune_as_it_is_heard_until_it_has_died_away() {
        let values = [(RELEASE, 1.5), (0, 2.6)];
        let round = DEMO.length(48_000) as usize;
        assert!(start(48_000) && values.iter().all(|(control, value)| set(*control, *value)));
        assert!(play_tune());
        let from = soon(48_000) as usize;
        let heard = heard(from + round);
        for (control, value) in values {
            show(control, value);
        }
        assert!(save(48_000, 32));
        // The last key goes up a little before the four bars are over.
        let last = DEMO.notes.iter().map(|note| DEMO.frames(note, 48_000).1);
        let frames = last.max().unwrap() as usize + (48_000.0 * 2.55) as usize;
        let filed = filed(frames);
        assert!(filed[..round] == heard[from..from + round]);
        assert!(filed.iter().any(|x| x.abs() > 0.05) && filed[frames - 1_000] == 0.0);
        assert!(filed[frames - 48_000] != 0.0, "no longer than it takes");
    }
}
