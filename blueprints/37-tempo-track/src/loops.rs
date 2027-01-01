//! The drum loop: a recording that goes round.
//!
//! A [`Loop`] is samples in memory, and how many beats they are. Notes have no length in seconds: they are played
//! where the tempo puts them. A recording has one, and to follow a tempo it must be played slower or faster. The
//! engine does that with `cantrips`' stretch, which leaves the pitch alone.
//!
//! **How many beats a recording is** is not written in a sound file. This app takes it as 1, 2, 4, 8, 16 or 32 beats:
//! whichever puts the loop's own tempo between 70 and 140 beats a minute. Exactly one of them does, since each is
//! twice the one before. See [`beats_of`].
//!
//! [`Loop::read`] takes a WAV or AIFF file with `scriptorium-codec`. [`Loop::built_in`] makes two bars of drums with
//! plain arithmetic, so that the app has a loop before a file is dropped on it.

use cantrips::math::sinf;
use cantrips::sampler::Source;
use cantrips_synth::{Filter, FilterMode, Noise};
use scriptorium_codec::decode;

use crate::song::TEMPOS;

/// The numbers of beats a loop can be.
pub const BEAT_COUNTS: [u32; 6] = [1, 2, 4, 8, 16, 32];
/// The sample rates a loop can have: those a browser can play at.
pub const RATES: std::ops::RangeInclusive<u32> = 8_000..=96_000;
/// A sample is kept between this and its negative: twelve dB over full scale.
const MOST: f32 = 4.0;

/// How many beats a recording of this length is: the one count that puts its tempo from 70 up to, but not including,
/// 140 beats a minute. `None` if it is shorter than a beat at that tempo or longer than 32 beats.
pub fn beats_of(seconds: f64) -> Option<u32> {
    let range = f64::from(TEMPOS.0)..f64::from(TEMPOS.1);
    BEAT_COUNTS
        .into_iter()
        .find(|beats| range.contains(&(f64::from(*beats) * 60.0 / seconds)))
}

/// Samples in memory, and how many beats they are.
#[derive(Clone, Debug, PartialEq)]
pub struct Loop {
    rate: u32,
    beats: u32,
    channels: Vec<Vec<f32>>,
}

impl Loop {
    /// A loop from samples: one channel, or two of the same length. The error is the end of a sentence for a person.
    pub fn new(rate: u32, mut channels: Vec<Vec<f32>>) -> Result<Loop, String> {
        if !RATES.contains(&rate) {
            return Err(format!("{rate} Hz; 8000 to 96000 Hz can be played"));
        }
        let frames = channels.first().map_or(0, Vec::len);
        if !(1..=2).contains(&channels.len()) || channels.iter().any(|c| c.len() != frames) {
            return Err("a loop has one channel or two of the same length".into());
        }
        let seconds = frames as f64 / f64::from(rate);
        let Some(beats) = beats_of(seconds) else {
            return Err(format!(
                "{seconds:.2} seconds; a loop of 1 to 32 beats at 70 to 140 beats a minute lasts from 0.43 to 27.4"
            ));
        };
        for sample in channels.iter_mut().flatten() {
            if !sample.is_finite() {
                return Err("it has samples that are not numbers".into());
            }
            *sample = sample.clamp(-MOST, MOST);
        }
        Ok(Loop {
            rate,
            beats,
            channels,
        })
    }

    /// Read a WAV or AIFF file. Of more than two channels, the first two are kept.
    pub fn read(bytes: &[u8]) -> Result<Loop, String> {
        let decoded = decode(bytes, 2).map_err(|error| error.to_string())?;
        let rate = decoded.header.format.sample_rate;
        if rate.fract() != 0.0 || !(1.0..=1e6).contains(&rate) {
            return Err(format!("{rate} Hz; 8000 to 96000 Hz can be played"));
        }
        let channels = (0..decoded.channels)
            .map(|channel| decoded.channel(channel).to_vec())
            .collect();
        Loop::new(rate as u32, channels)
    }

    /// The sample rate of the recording.
    pub fn rate(&self) -> u32 {
        self.rate
    }

    /// How many beats it is.
    pub fn beats(&self) -> u32 {
        self.beats
    }

    /// How many frames it has.
    pub fn len(&self) -> usize {
        self.channels[0].len()
    }

    /// Never: a loop has at least one frame.
    pub fn is_empty(&self) -> bool {
        false
    }

    /// Its own tempo, in beats a minute.
    pub fn bpm(&self) -> f64 {
        f64::from(self.beats) * 60.0 * f64::from(self.rate) / self.len() as f64
    }

    /// The samples of each channel.
    pub fn samples(&self) -> &[Vec<f32>] {
        &self.channels
    }

    /// For a picture: the lowest and the highest sample of the frames `from..to`, for each of `columns` equal parts
    /// of them. A part with no frame in it gets nought twice.
    pub fn view(&self, from: usize, to: usize, columns: &mut [[f32; 2]]) {
        let to = to.min(self.len());
        let (from, count) = (from.min(to), columns.len());
        for (number, column) in columns.iter_mut().enumerate() {
            let edge = |n: usize| from + ((to - from) as u128 * n as u128 / count as u128) as usize;
            let part = edge(number)..edge(number + 1).max(edge(number) + 1).min(to);
            *column = [0.0; 2];
            for channel in &self.channels {
                for sample in &channel[part.clone()] {
                    *column = [column[0].min(*sample), column[1].max(*sample)];
                }
            }
        }
    }
}

/// How `cantrips` reads a loop.
impl Source for Loop {
    fn channel_count(&self) -> usize {
        self.channels.len()
    }

    fn channel(&self, index: usize) -> Option<&[f32]> {
        self.channels.get(index).map(Vec::as_slice)
    }

    fn rate(&self) -> Option<f64> {
        Some(f64::from(self.rate))
    }
}

// ───────────── The loop it comes with ─────────────

/// The tempo of the loop it comes with, and its sixteenths: two bars.
const OWN_BPM: f64 = 105.0;
const STEPS: usize = 32;
/// Its loudest sample.
const OWN_PEAK: f32 = 0.45;
/// On which sixteenths each drum is hit.
const KICKS: [usize; 7] = [0, 6, 8, 16, 22, 24, 27];
const SNARES: [usize; 4] = [4, 12, 20, 28];
/// The hi-hat is hit on every eighth, and louder between the beats.
const HAT_EVERY: usize = 2;

impl Loop {
    /// Two bars of drums at 105 beats a minute, made here: a kick, a snare and a hi-hat. The numbers are new and have
    /// not been judged by ear yet.
    ///
    /// Only `+ − × ÷`, `cantrips`' own sine and its filter are used, so the samples are meant to be the same on every
    /// platform. A drum that is still sounding at the end goes on at the beginning, as it would in the second round.
    pub fn built_in(rate: u32) -> Loop {
        let rate = rate.clamp(*RATES.start(), *RATES.end());
        let frames = (STEPS as f64 / 4.0 * 60.0 / OWN_BPM * f64::from(rate)).round() as usize;
        let mut samples = vec![0.0f32; frames];
        let at = |step: usize| step * frames / STEPS;
        // What a level is multiplied by on each frame, so that it is down to 37 % after `seconds`.
        let fall = |seconds: f32| 1.0 - 1.0 / (seconds * rate as f32);
        let mut hit = |from: usize, mut next: Box<dyn FnMut() -> Option<f32>>| {
            let mut frame = from;
            while let Some(sample) = next() {
                samples[frame % frames] += sample;
                frame += 1;
            }
        };

        for step in KICKS {
            // A sine that falls from 160 Hz to 48 Hz while it dies away.
            let (mut phase, mut sweep, mut level) = (0.0f32, 112.0f32, 0.85f32);
            let (slower, quieter) = (fall(0.035), fall(0.11));
            hit(
                at(step),
                Box::new(move || {
                    phase += (48.0 + sweep) / rate as f32;
                    phase -= phase.floor();
                    sweep *= slower;
                    level *= quieter;
                    (level > 1e-4).then(|| level * sinf(std::f32::consts::TAU * phase))
                }),
            );
        }
        for (number, step) in SNARES.into_iter().enumerate() {
            // Noise above 1.2 kHz and a short tone at 185 Hz.
            let mut noise = Noise::new(11 + number as u32);
            let mut filter = Filter::new(rate);
            filter.set_mode(FilterMode::High);
            filter.set(1200.0, 0.7);
            let (mut phase, mut tone, mut level) = (0.0f32, 0.5f32, 0.45f32);
            let (shorter, quieter) = (fall(0.03), fall(0.07));
            hit(
                at(step),
                Box::new(move || {
                    phase += 185.0 / rate as f32;
                    phase -= phase.floor();
                    tone *= shorter;
                    level *= quieter;
                    let body = tone * sinf(std::f32::consts::TAU * phase);
                    (level > 1e-4).then(|| level * filter.tick(noise.tick()) + body)
                }),
            );
        }
        for step in (0..STEPS).step_by(HAT_EVERY) {
            // Noise above 7 kHz, very short.
            let mut noise = Noise::new(101 + step as u32);
            let mut filter = Filter::new(rate);
            filter.set_mode(FilterMode::High);
            filter.set(7000.0, 0.7);
            let mut level = if step % 4 == 2 { 0.3f32 } else { 0.16 };
            let quieter = fall(0.018);
            hit(
                at(step),
                Box::new(move || {
                    level *= quieter;
                    (level > 1e-4).then(|| level * filter.tick(noise.tick()))
                }),
            );
        }
        // The loudest sample at −7 dB, so that the loop and the notes together stay under the limiter's ceiling.
        let peak = samples.iter().fold(0.0f32, |most, x| most.max(x.abs()));
        for sample in &mut samples {
            *sample *= OWN_PEAK / peak;
        }
        Loop::new(rate, vec![samples]).expect("two bars at 105 beats a minute are a loop")
    }
}

#[cfg(test)]
mod tests {
    use scriptorium_codec::{SampleFormat, encode_wav};

    use super::*;

    #[test]
    fn the_beats_put_the_tempo_between_seventy_and_a_hundred_and_forty() {
        // Two seconds are four beats at 120. One bar at 70, two at 140: the faster one is not in the range.
        assert_eq!(beats_of(2.0), Some(4));
        assert_eq!(beats_of(4.0 * 60.0 / 70.0), Some(4));
        assert_eq!(beats_of(8.0 * 60.0 / 139.9), Some(8));
        assert_eq!(beats_of(0.5), Some(1));
        // A beat at 140 is not in the range, and neither is half a beat at 70. Two beats at 140 are one at 70.
        assert_eq!(beats_of(60.0 / 140.0), None);
        assert_eq!(beats_of(120.0 / 140.0), Some(1));
        assert_eq!(beats_of(27.0), Some(32));
        assert_eq!(beats_of(0.42), None);
        assert_eq!(beats_of(27.5), None);
        for tenth in 5..270 {
            let seconds = f64::from(tenth) / 10.0;
            let fit = BEAT_COUNTS
                .iter()
                .filter(|beats| (70.0..140.0).contains(&(f64::from(**beats) * 60.0 / seconds)));
            assert_eq!(fit.count(), 1, "{seconds} s");
        }
    }

    #[test]
    fn a_file_is_read_with_its_rate_and_its_beats() {
        let left: Vec<f32> = (0..88_200).map(|n| (n % 101) as f32 / 512.0).collect();
        let right: Vec<f32> = left.iter().map(|x| -0.5 * x).collect();
        let bytes = encode_wav(&[left.clone(), right.clone()], 44_100, SampleFormat::F32).unwrap();
        let sound = Loop::read(&bytes).unwrap();
        assert_eq!(
            (sound.rate(), sound.len(), sound.beats()),
            (44_100, 88_200, 4)
        );
        assert_eq!(sound.bpm(), 120.0);
        assert_eq!(sound.samples(), [left, right]);
        // Three channels: the first two.
        let three = encode_wav(
            &[vec![0.25; 48_000], vec![0.5; 48_000], vec![0.75; 48_000]],
            48_000,
            SampleFormat::I16,
        );
        let sound = Loop::read(&three.unwrap()).unwrap();
        assert_eq!((sound.samples().len(), sound.beats()), (2, 2));
    }

    #[test]
    fn what_cannot_be_a_loop_is_refused_in_words() {
        let error = |bytes: Vec<u8>| Loop::read(&bytes).unwrap_err();
        let wav =
            |samples: Vec<f32>, rate| encode_wav(&[samples], rate, SampleFormat::F32).unwrap();
        assert_eq!(
            error(b"not a sound at all, but text".into()),
            "not a WAV or AIFF file"
        );
        assert!(error(wav(vec![0.0; 8_000], 4_000)).contains("4000 Hz"));
        assert!(error(wav(vec![0.0; 480], 48_000)).contains("0.01 seconds"));
        assert!(error(wav(vec![0.0; 28 * 8_000], 8_000)).contains("28.00 seconds"));
        // The writer stores silence for what is not a number, so the last sample is spoilt in the file itself.
        let mut file = wav(vec![0.0; 48_000], 48_000);
        let end = file.len();
        file[end - 4..].copy_from_slice(&f32::NAN.to_le_bytes());
        // `scriptorium-codec` reads it as silence.
        assert_eq!(Loop::read(&file).unwrap().samples()[0][47_999], 0.0);
        let mut broken = vec![0.0; 48_000];
        broken[777] = f32::INFINITY;
        assert!(
            Loop::new(48_000, vec![broken])
                .unwrap_err()
                .contains("not numbers")
        );
        assert!(Loop::new(48_000, vec![vec![0.0; 48_000], vec![0.0; 47_999]]).is_err());
        assert!(Loop::new(48_000, Vec::new()).is_err());
        assert!(Loop::new(48_000, vec![vec![0.0; 48_000]; 3]).is_err());
    }

    #[test]
    fn a_picture_shows_the_peak_in_its_column() {
        let mut left = vec![0.0; 48_000];
        (left[24_100], left[47_999]) = (0.75, -0.5);
        let sound = Loop::new(48_000, vec![left, vec![0.1; 48_000]]).unwrap();
        let mut view = vec![[9.0; 2]; 10];
        sound.view(0, 48_000, &mut view);
        assert_eq!(
            (view[5], view[9], view[0]),
            ([0.0, 0.75], [-0.5, 0.1], [0.0, 0.1])
        );
        // Closer than a frame a column, and past the end.
        let mut view = vec![[9.0; 2]; 8];
        sound.view(24_099, 24_103, &mut view);
        assert_eq!((view[2][1], view[3][1], view[0][1]), (0.75, 0.75, 0.1));
        sound.view(47_999, 99_999, &mut view);
        assert_eq!(view[0], [-0.5, 0.1]);
        sound.view(60_000, 70_000, &mut view);
        assert_eq!(view, vec![[0.0; 2]; 8]);
    }

    #[test]
    fn a_sample_far_over_full_scale_is_cut() {
        let mut loud = vec![0.0; 48_000];
        (loud[1], loud[2]) = (1e30, -1e30);
        let sound = Loop::new(48_000, vec![loud]).unwrap();
        assert_eq!(sound.samples()[0][..3], [0.0, 4.0, -4.0]);
    }

    #[test]
    fn the_loop_it_comes_with_is_two_bars_and_the_same_every_time() {
        for rate in [44_100, 48_000, 96_000] {
            let sound = Loop::built_in(rate);
            assert_eq!(sound.beats(), 8, "{rate}");
            assert!((sound.bpm() - 105.0).abs() < 0.01, "{}", sound.bpm());
            let peak = sound.samples()[0]
                .iter()
                .fold(0.0f32, |most, x| most.max(x.abs()));
            assert!((0.449..0.451).contains(&peak), "{peak}");
            assert_eq!(sound, Loop::built_in(rate));
        }
    }
}
