//! The backing beat: four bars of a kick, a snare, a hat and a bass, the bar that counts in, and a melody to try
//! the recorder with.
//!
//! The beat is made once, as sound, when the sample rate and the tempo are known. Playing it is reading it, so the
//! audio callback does no more for it than a copy, and a take can be compared with it sample by sample.
//!
//! Every hit begins on the frame where `orrery-time` puts its step. A hit that would ring on after the loop's end goes
//! on at its beginning, so the loop has no seam. With the pattern here nothing does: the loop ends in silence, and a
//! file of one round can be played once or round and round.
//!
//! The pattern, the melody and the sounds are new numbers and have not been judged by ear yet.

use cantrips_synth::{Envelope, Filter, FilterMode, Noise, Oscillator, Shape, hz};
use orrery_time::{MeterChange, PPQ, TempoChange, TempoMap, Ticks};

/// The loop: four bars of four beats, and four steps to a beat.
pub const BARS: usize = 4;
/// Beats in a bar.
pub const BEATS: usize = 4;
/// Steps in a bar: sixteenth notes.
pub const BAR: usize = BEATS * 4;
/// Steps in the loop.
pub const STEPS: usize = BARS * BAR;
const STEP: Ticks = PPQ / 4;
/// The tempos it can have, in beats a minute, and the one it begins with.
pub const TEMPOS: (f32, f32) = (60.0, 160.0);
/// The tempo it begins with.
pub const TEMPO: f32 = 96.0;

/// The pattern is two bars long and is played twice.
const PATTERN: usize = 2 * BAR;
/// The steps of the kick, and of the bass with the key it plays there.
const KICK: [usize; 7] = [0, 6, 8, 16, 22, 24, 27];
const BASS: [(usize, u8); 7] = [
    (0, 33),
    (6, 33),
    (8, 36),
    (16, 29),
    (22, 29),
    (24, 31),
    (27, 31),
];
/// The snare is on the second and fourth beat of each bar, the hat on every eighth note.
const SNARE: [usize; 4] = [4, 12, 20, 28];
/// The melody: the step, the key and for how many steps it is held. It fits the bass: A, C, F and G.
const MELODY: [(usize, u8, usize); 24] = [
    (0, 69, 2),
    (2, 72, 2),
    (4, 76, 3),
    (8, 72, 2),
    (10, 76, 2),
    (12, 79, 3),
    (16, 77, 2),
    (18, 72, 2),
    (20, 69, 3),
    (24, 71, 2),
    (26, 74, 2),
    (28, 79, 3),
    (32, 76, 2),
    (34, 72, 2),
    (36, 69, 3),
    (40, 79, 2),
    (42, 76, 2),
    (44, 72, 3),
    (48, 69, 2),
    (50, 72, 2),
    (52, 77, 3),
    (56, 74, 2),
    (58, 71, 2),
    (60, 69, 2),
];

/// Stereo sound of some length.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Sound {
    /// The left side.
    pub left: Vec<f32>,
    /// The right side, as long as the left.
    pub right: Vec<f32>,
}

impl Sound {
    fn silent(frames: usize) -> Sound {
        Sound {
            left: vec![0.0; frames],
            right: vec![0.0; frames],
        }
    }

    /// How many frames it has.
    pub fn frames(&self) -> usize {
        self.left.len()
    }

    /// Add one hit from frame `at` on, at a level for each side. With `round`, what reaches past the end goes on at
    /// the beginning.
    fn add(&mut self, at: usize, round: bool, levels: (f32, f32), hit: &[f32]) {
        let frames = self.frames();
        for (n, sample) in hit.iter().enumerate() {
            let place = if round { (at + n) % frames } else { at + n };
            if place < frames {
                self.left[place] += levels.0 * sample;
                self.right[place] += levels.1 * sample;
            }
        }
    }
}

/// The beat and its count-in at one sample rate and tempo.
#[derive(Clone, Debug, PartialEq)]
pub struct Beat {
    /// The sample rate.
    pub rate: u32,
    /// The frame of the loop on which each step begins, and after them the loop's length.
    pub steps: Vec<usize>,
    /// The loop: [`BARS`] bars.
    pub round: Sound,
    /// One bar of four clicks, as long as a bar of the loop.
    pub count_in: Sound,
}

/// The frame on which each step of the loop begins, and after them the loop's length.
pub fn steps(rate: u32, tempo: f32) -> Result<Vec<usize>, String> {
    if !(tempo >= TEMPOS.0 && tempo <= TEMPOS.1) {
        return Err(format!(
            "the tempo goes from {} to {} beats a minute",
            TEMPOS.0, TEMPOS.1
        ));
    }
    let milli = (f64::from(tempo) * 1000.0).round() as u32;
    let map = TempoMap::new(
        rate,
        &[TempoChange::new(0, milli)],
        &[MeterChange::new(0, BEATS as u16, 4)],
    )
    .map_err(|error| format!("tempo map: {error:?}"))?;
    Ok((0..=STEPS)
        .map(|step| map.frame_at(step as Ticks * STEP) as usize)
        .collect())
}

impl Beat {
    /// The step that sounds on a frame of the loop: 0 to [`STEPS`] − 1.
    pub fn step_at(&self, frame: usize) -> usize {
        self.steps
            .partition_point(|begins| *begins <= frame)
            .clamp(1, STEPS)
            - 1
    }

    /// Make the beat. A tempo outside [`TEMPOS`], or one that is no number, is refused.
    pub fn new(rate: u32, tempo: f32) -> Result<Beat, String> {
        let steps = steps(rate, tempo)?;
        let mut round = Sound::silent(steps[STEPS]);
        let (kick, snare, hat) = (kick(rate), snare(rate), hat(rate));
        for from in (0..STEPS).step_by(PATTERN) {
            for step in KICK {
                round.add(steps[from + step], true, (0.5, 0.5), &kick);
            }
            for step in SNARE {
                round.add(steps[from + step], true, (0.36, 0.4), &snare);
            }
            for step in (0..PATTERN).step_by(2) {
                round.add(steps[from + step], true, (0.14, 0.18), &hat);
            }
            for (step, key) in BASS {
                // A bass note is held for two steps.
                let held = steps[from + step + 2] - steps[from + step];
                round.add(
                    steps[from + step],
                    true,
                    (0.24, 0.2),
                    &bass(rate, key, held),
                );
            }
        }
        let bar = steps[BAR];
        let mut count_in = Sound::silent(bar);
        for beat in 0..BEATS {
            let click = click(rate, if beat == 0 { 1760.0 } else { 1320.0 });
            count_in.add(steps[beat * 4], false, (0.3, 0.3), &click);
        }
        Ok(Beat {
            rate,
            steps,
            round,
            count_in,
        })
    }
}

/// A melody over the four bars, on one channel: something to record when there is no microphone. Frame 0 is the
/// downbeat, and it is as long as the loop.
pub fn melody(rate: u32, tempo: f32) -> Result<Vec<f32>, String> {
    let steps = steps(rate, tempo)?;
    let mut line = Sound::silent(steps[STEPS]);
    for (step, key, held) in MELODY {
        let held = steps[step + held] - steps[step];
        line.add(steps[step], false, (0.3, 0.0), &tone(rate, key, held));
    }
    Ok(line.left)
}

/// `seconds` of sound, one sample from each call of `next`.
fn hit(rate: u32, seconds: f32, mut next: impl FnMut() -> f32) -> Vec<f32> {
    (0..(seconds * rate as f32) as usize)
        .map(|_| next())
        .collect()
}

/// A sine that falls from 150 Hz to 50 Hz while it dies away.
fn kick(rate: u32) -> Vec<f32> {
    let mut tone = Oscillator::new(rate, Shape::Sine);
    let mut level = Envelope::new(rate);
    level.set(0.001, 0.22, 0.0, 0.05);
    level.gate(true);
    // The fall: each sample a fixed part nearer to 50 Hz. A product, so every system gives the same numbers.
    let (mut above, nearer) = (100.0f32, 1.0 - 1.0 / (0.012 * rate as f32));
    hit(rate, 0.3, || {
        above *= nearer;
        tone.tick(50.0 + above) * level.tick()
    })
}

/// Noise through a band, with a short tone under it.
fn snare(rate: u32) -> Vec<f32> {
    let (mut noise, mut band) = (Noise::new(7), Filter::new(rate));
    band.set_mode(FilterMode::Band);
    band.set(1_800.0, 1.2);
    let mut tone = Oscillator::new(rate, Shape::Sine);
    let (mut level, mut body) = (Envelope::new(rate), Envelope::new(rate));
    level.set(0.001, 0.13, 0.0, 0.05);
    body.set(0.001, 0.05, 0.0, 0.05);
    level.gate(true);
    body.gate(true);
    hit(rate, 0.2, || {
        band.tick(noise.tick()) * level.tick() + 0.4 * tone.tick(190.0) * body.tick()
    })
}

/// A little of the top of noise.
fn hat(rate: u32) -> Vec<f32> {
    let (mut noise, mut top) = (Noise::new(11), Filter::new(rate));
    top.set_mode(FilterMode::High);
    top.set(7_000.0, 0.9);
    let mut level = Envelope::new(rate);
    level.set(0.0005, 0.035, 0.0, 0.02);
    level.gate(true);
    hit(rate, 0.06, || top.tick(noise.tick()) * level.tick())
}

/// A saw through a low-pass, held for `held` frames and then let go.
fn bass(rate: u32, key: u8, held: usize) -> Vec<f32> {
    let (mut saw, mut low) = (Oscillator::new(rate, Shape::Saw), Filter::new(rate));
    low.set(520.0, 1.5);
    let mut level = Envelope::new(rate);
    level.set(0.004, 0.2, 0.6, 0.06);
    level.gate(true);
    let (pitch, mut frame) = (hz(f32::from(key)), 0);
    hit(rate, held as f32 / rate as f32 + 0.1, || {
        if frame == held {
            level.gate(false);
        }
        frame += 1;
        low.tick(saw.tick(pitch)) * level.tick()
    })
}

/// A triangle, held for `held` frames and then let go: the melody's voice.
fn tone(rate: u32, key: u8, held: usize) -> Vec<f32> {
    let mut wave = Oscillator::new(rate, Shape::Triangle);
    let mut level = Envelope::new(rate);
    level.set(0.005, 0.15, 0.5, 0.04);
    level.gate(true);
    let (pitch, mut frame) = (hz(f32::from(key)), 0);
    hit(rate, held as f32 / rate as f32 + 0.05, || {
        if frame == held {
            level.gate(false);
        }
        frame += 1;
        wave.tick(pitch) * level.tick()
    })
}

/// A short tone that falls away in a straight line: the count-in.
fn click(rate: u32, pitch: f32) -> Vec<f32> {
    let mut tone = Oscillator::new(rate, Shape::Sine);
    let frames = (0.03 * rate as f32) as usize;
    let mut left = frames;
    hit(rate, 0.03, || {
        left -= 1;
        tone.tick(pitch) * left as f32 / frames as f32
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_loop_is_as_long_as_its_bars_and_every_step_is_on_its_frame() {
        // At 120 beats a minute and 48 kHz a step is 6,000 frames.
        let at = steps(48_000, 120.0).unwrap();
        assert_eq!((at[0], at[1], at[STEPS]), (0, 6_000, 384_000));
        let beat = Beat::new(48_000, 120.0).unwrap();
        assert_eq!(
            (beat.round.frames(), beat.count_in.frames()),
            (384_000, 96_000)
        );
        assert_eq!(beat.round.left.len(), beat.round.right.len());
        assert_eq!(beat.steps, at);
        let found = [0, 5_999, 6_000, 383_999, 384_000].map(|frame| beat.step_at(frame));
        assert_eq!(found, [0, 0, 1, 63, 63]);
        // A tempo where no step is a round number.
        let at = steps(44_100, 97.3).unwrap();
        let exact = |step: usize| step as f64 * 44_100.0 * 60.0 / 97.3 / 4.0;
        assert!(
            at.iter()
                .enumerate()
                .all(|(step, frame)| (*frame as f64 - exact(step)).abs() <= 1.0)
        );
    }

    #[test]
    fn the_second_half_is_the_first_again_and_the_loop_ends_in_silence() {
        for (rate, tempo) in [(48_000, 120.0), (44_100, 160.0), (48_000, 60.0)] {
            let beat = Beat::new(rate, tempo).unwrap();
            let (half, all) = (beat.round.frames() / 2, beat.round.frames());
            // 120 and 60 beats a minute put every step on a whole frame, so the halves are the same numbers.
            if rate == 48_000 {
                assert_eq!(beat.round.left[..half], beat.round.left[half..]);
            }
            // The last 50 ms are silent.
            let tail = all - rate as usize / 20;
            assert!(
                beat.round.left[tail..]
                    .iter()
                    .chain(&beat.round.right[tail..])
                    .all(|x| *x == 0.0)
            );
        }
    }

    #[test]
    fn the_melody_is_as_long_as_the_loop_and_ends_in_silence() {
        for (rate, tempo) in [(48_000, 96.0), (44_100, 160.0), (48_000, 60.0)] {
            let melody = melody(rate, tempo).unwrap();
            assert_eq!(melody.len(), Beat::new(rate, tempo).unwrap().round.frames());
            let peak = melody.iter().fold(0.0f32, |most, x| most.max(x.abs()));
            assert!(peak > 0.2 && peak < 0.7, "a peak of {peak}");
            assert!(
                melody[melody.len() - rate as usize / 20..]
                    .iter()
                    .all(|x| *x == 0.0)
            );
        }
        assert!(melody(48_000, 200.0).is_err());
    }

    #[test]
    fn it_is_sound_that_stays_inside() {
        for (rate, tempo) in [(48_000, 120.0), (44_100, 60.0), (96_000, 160.0)] {
            let beat = Beat::new(rate, tempo).unwrap();
            let all = beat
                .round
                .left
                .iter()
                .chain(&beat.round.right)
                .chain(&beat.count_in.left);
            let peak = all.fold(0.0f32, |most, x| most.max(x.abs()));
            assert!(
                peak > 0.3 && peak < 0.95,
                "{rate} Hz at {tempo}: a peak of {peak}"
            );
        }
    }

    #[test]
    fn the_same_beat_again_is_the_same_numbers_and_the_count_in_ends_in_silence() {
        let beat = Beat::new(48_000, 120.0).unwrap();
        assert_eq!(beat, Beat::new(48_000, 120.0).unwrap());
        // Its last click is over after 30 ms.
        assert!(
            beat.count_in.left[72_000 + 1_440..]
                .iter()
                .all(|x| *x == 0.0)
        );
    }

    #[test]
    fn what_reaches_past_the_end_goes_on_at_the_beginning() {
        let mut round = Sound::silent(10);
        round.add(8, true, (1.0, 0.5), &[1.0, 2.0, 3.0, 4.0]);
        assert_eq!(
            round.left,
            [3.0, 4.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 1.0, 2.0]
        );
        assert_eq!(round.right[0], 1.5);
        let mut bar = Sound::silent(10);
        bar.add(8, false, (1.0, 1.0), &[1.0, 2.0, 3.0, 4.0]);
        assert_eq!(bar.left, [0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 1.0, 2.0]);
    }

    #[test]
    fn a_tempo_that_cannot_be_is_refused() {
        for tempo in [59.9, 160.1, f32::NAN, f32::INFINITY, -120.0] {
            assert_eq!(
                Beat::new(48_000, tempo).unwrap_err(),
                "the tempo goes from 60 to 160 beats a minute"
            );
        }
    }
}
