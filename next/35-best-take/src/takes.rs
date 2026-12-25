//! Three takes of the same few bars, in memory and ready to be cut.
//!
//! A take is one channel, and its first frame is the downbeat. That is what blueprint 20, the demo tape,
//! writes with `--record take.wav`. The longest of the three says how long the round is, and the others are silent where they
//! have nothing.
//!
//! The ends are made ready once, here: a take comes up from silence in the first 3 ms and goes down to it in its last 10 ms.
//! So the round has no step where it begins again, whichever takes are heard there, and nobody after this has to think of it.

use cantrips::clip::{Clip, Fade};
use scriptorium_codec::{SampleFormat, decode, encode_wav};

use crate::plan::TAKES;

/// The sample rates that can be played.
const RATES: std::ops::RangeInclusive<u32> = 8_000..=192_000;
/// The longest take.
pub const LONGEST_MINUTES: usize = 5;

/// Three takes at one sample rate, each as long as the round.
#[derive(Clone, Debug, PartialEq)]
pub struct Takes {
    rate: u32,
    lanes: [Vec<f32>; TAKES],
}

impl Takes {
    /// Make takes ready to be cut. A take that is missing is silent.
    pub fn new(rate: u32, takes: Vec<Vec<f32>>) -> Result<Takes, String> {
        if !RATES.contains(&rate) {
            return Err(format!("{rate} Hz; 8000 to 192000 Hz can be played"));
        }
        if takes.len() > TAKES {
            return Err(format!("there is room for {TAKES} takes"));
        }
        let frames = takes.iter().map(Vec::len).max().unwrap_or(0);
        if frames < rate as usize / 10 {
            return Err("the takes are shorter than a tenth of a second".into());
        }
        if frames > LONGEST_MINUTES * 60 * rate as usize {
            return Err(format!("a take lasts at most {LONGEST_MINUTES} minutes"));
        }
        let mut lanes = std::array::from_fn(|_| vec![0.0; frames]);
        for (lane, mut take) in lanes.iter_mut().zip(takes) {
            // A file of floats can hold what is no number, or a sample of no sense.
            for x in &mut take {
                *x = if x.is_finite() { *x } else { 0.0 };
            }
            let mut clip = Clip::whole(&take[..]);
            clip.fade_in = Fade::over(rate as usize * 3 / 1_000);
            clip.fade_out = Fade::over(rate as usize / 100);
            clip.mix(0, &mut [&mut lane[..]]);
        }
        Ok(Takes { rate, lanes })
    }

    /// Read them from the bytes of WAV or AIFF files, the first channel of each. The names are for what is said about them.
    pub fn read(files: &[(String, Vec<u8>)]) -> Result<Takes, String> {
        let mut reading = Reading::default();
        for (name, bytes) in files {
            reading.file(name, bytes)?;
        }
        reading.takes()
    }

    /// Room for takes of this many frames that are ready already. The page hands them to its audio thread in pieces, by
    /// [`push`](Takes::push).
    pub fn with_room(rate: u32, frames: usize) -> Takes {
        Takes {
            rate,
            lanes: std::array::from_fn(|_| Vec::with_capacity(frames)),
        }
    }

    /// The next frames of all three.
    pub fn push(&mut self, piece: [&[f32]; TAKES]) {
        for (lane, piece) in self.lanes.iter_mut().zip(piece) {
            lane.extend_from_slice(piece);
        }
    }

    /// The sample rate they were made at.
    pub fn rate(&self) -> u32 {
        self.rate
    }

    /// How many frames the round has.
    pub fn frames(&self) -> usize {
        self.lanes[0].len()
    }

    /// One take, as long as the round.
    pub fn take(&self, take: usize) -> &[f32] {
        self.lanes.get(take).map_or(&[], Vec::as_slice)
    }

    /// Look at a take in as many columns as `out` has: for each the lowest and the highest sample.
    pub fn view(&self, take: usize, out: &mut [[f32; 2]]) {
        let (samples, columns) = (self.take(take), out.len());
        for (n, column) in out.iter_mut().enumerate() {
            let from = n * samples.len() / columns;
            let to = ((n + 1) * samples.len() / columns).max(from + 1);
            *column = (samples.iter().take(to).skip(from))
                .fold([0.0; 2], |[low, high], x| [x.min(low), x.max(high)]);
        }
    }
}

/// Takes while their files are read one after the other, so that only one file at a time has to be in memory.
#[derive(Debug, Default)]
pub struct Reading {
    rate: Option<u32>,
    takes: Vec<Vec<f32>>,
}

impl Reading {
    /// The next take, from the bytes of its file.
    pub fn file(&mut self, name: &str, bytes: &[u8]) -> Result<(), String> {
        let file = decode(bytes, 1).map_err(|e| format!("{name}: {e}"))?;
        let its = file.header.format.sample_rate.round() as u32;
        let first = *self.rate.get_or_insert(its);
        if its != first {
            return Err(format!(
                "{name} is at {its} Hz and the take before it at {first} Hz: they must be alike"
            ));
        }
        self.takes.push(file.channel(0).to_vec());
        Ok(())
    }

    /// That was the last one.
    pub fn takes(self) -> Result<Takes, String> {
        Takes::new(self.rate.ok_or("no takes")?, self.takes)
    }
}

/// A finished sound as the bytes of a 24-bit WAV file. The terminal and the page both save it with this.
pub fn wav(sound: &[f32], rate: u32) -> Result<Vec<u8>, String> {
    encode_wav(&[sound], rate, SampleFormat::I24)
        .map_err(|e| format!("could not write the WAV: {e}"))
}

#[cfg(test)]
mod tests {
    use scriptorium_codec::{SampleFormat, encode_wav};

    use super::*;

    #[test]
    fn files_become_takes_as_long_as_the_longest_with_silent_ends() {
        let file = |frames: usize, level: f32| {
            let wav = encode_wav(&[vec![level; frames]], 48_000, SampleFormat::F32);
            ("take".to_string(), wav.unwrap())
        };
        let takes = Takes::read(&[file(9_000, 0.5), file(6_000, f32::NAN), file(6_000, 0.25)]);
        let takes = takes.unwrap();
        assert_eq!((takes.rate(), takes.frames()), (48_000, 9_000));
        assert!(takes.take(1).iter().all(|x| *x == 0.0));
        for (take, frames, level) in [(0, 9_000, 0.5), (2, 6_000, 0.25)] {
            let x = takes.take(take);
            assert!(x[0].abs() < 0.01 && x[frames - 1].abs() < 0.01);
            assert!(x[144..frames - 480].iter().all(|x| *x == level));
            assert!(x[frames..].iter().all(|x| *x == 0.0));
        }
    }

    #[test]
    fn takes_that_are_handed_over_in_pieces_are_the_same_takes() {
        let made = |level: f32| vec![level; 9_001];
        let takes = Takes::new(48_000, vec![made(0.5), made(-0.25)]).unwrap();
        let mut copy = Takes::with_room(48_000, takes.frames());
        for at in (0..takes.frames()).step_by(700) {
            let to = (at + 700).min(takes.frames());
            copy.push(std::array::from_fn(|n| &takes.take(n)[at..to]));
        }
        assert_eq!(copy, takes);
        // And in 10 columns: the ends begin at silence, and what is in a column is found.
        let mut view = [[9.0; 2]; 10];
        takes.view(1, &mut view);
        assert!(
            view.iter().all(|column| *column == [-0.25, 0.0]),
            "{view:?}"
        );
        let mut fine = vec![[9.0; 2]; 20_000];
        takes.view(0, &mut fine);
        assert!(fine[0][1] < 0.01, "{:?}", fine[0]);
        assert_eq!(fine[10_000], [0.0, 0.5]);
    }

    #[test]
    fn what_cannot_be_is_refused_in_words() {
        let wav = |rate| encode_wav(&[vec![0.1; 9_000]], rate, SampleFormat::I16).unwrap();
        let error = |files: &[(String, Vec<u8>)]| Takes::read(files).unwrap_err();
        assert!(error(&[("a".into(), b"some text, no sound".into())]).starts_with("a: "));
        let two = [("a".into(), wav(48_000)), ("b".into(), wav(44_100))];
        assert!(error(&two).contains("b is at 44100 Hz"));
        assert!(error(&[]).contains("no takes"));
        assert!(Takes::new(48_000, vec![vec![0.0; 9_000]; 4]).is_err());
        assert!(Takes::new(48_000, vec![vec![0.0; 9]]).is_err());
        assert!(Takes::new(4_000, vec![vec![0.0; 9_000]]).is_err());
        let long = vec![0.0; 8_000 * 60 * LONGEST_MINUTES + 1];
        assert!(Takes::new(8_000, vec![long]).is_err());
    }
}
