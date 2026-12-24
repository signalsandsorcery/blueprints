//! From a file's bytes to something the engine can play.
//!
//! [`Reader`] decodes a file a quarter of a second at a time, so that whoever calls it can do other work in between.
//! [`Scan`] looks at the pieces: the outline to draw, the loudest sample and the loudness. A [`Track`] is what the engine
//! plays: samples in memory and their rate. It does not know what kind of file they came from, so another kind of source
//! only has to make one.

use cantrips::gain::db_to_gain;
use cantrips::meter::LoudnessMeter;
use cantrips::sampler::Source;
use scriptorium_codec::{Header, SliceSource, decode_frames, parse_header};

/// Frames in one piece of a file.
pub const PIECE: usize = 12_000;
/// Frames each point of an outline stands for.
pub const OUTLINE: usize = 512;
/// The sample rates that can be played. The sampler has no others.
pub const RATES: std::ops::RangeInclusive<u32> = 8_000..=192_000;
/// The longest file. A track is held in memory whole, at eight bytes a frame.
pub const LONGEST_MINUTES: u64 = 20;

/// How loud a track is made when all are to be equally loud, and the level its largest sample must stay under.
const EVEN_LUFS: f32 = -16.0;
const EVEN_PEAK_DB: f32 = -1.0;
/// The most the sampler can turn a note up.
const MOST_GAIN: f32 = 4.0;

/// Reads a WAV or AIFF file piece by piece.
#[derive(Debug)]
pub struct Reader {
    bytes: Vec<u8>,
    header: Header,
    rate: u32,
    channels: usize,
    /// Frames read so far.
    done: usize,
    piece: [Vec<f32>; 2],
}

impl Reader {
    /// Read the header. The error is a sentence for a person.
    pub fn open(bytes: Vec<u8>) -> Result<Reader, String> {
        let header = parse_header(&mut SliceSource(&bytes)).map_err(|e| e.to_string())?;
        let rate = header.format.sample_rate.round() as u32;
        if !RATES.contains(&rate) {
            return Err(format!("{rate} Hz; 8000 to 192000 Hz can be played"));
        }
        if header.frames == 0 {
            return Err("there is no sound in it".into());
        }
        if header.frames > LONGEST_MINUTES * 60 * u64::from(rate) {
            return Err(format!("longer than {LONGEST_MINUTES} minutes"));
        }
        Ok(Reader {
            bytes,
            header,
            rate,
            // Of more than two channels, the first two are the front left and right.
            channels: header.kept_channels(2),
            done: 0,
            piece: [vec![0.0; PIECE], vec![0.0; PIECE]],
        })
    }

    /// The file's sample rate.
    pub fn rate(&self) -> u32 {
        self.rate
    }

    /// 1 or 2.
    pub fn channels(&self) -> usize {
        self.channels
    }

    /// The length in frames.
    pub fn frames(&self) -> usize {
        self.header.frames as usize
    }

    /// Decode the next piece, one slice for each channel. `None` at the end.
    pub fn piece(&mut self) -> Option<[&[f32]; 2]> {
        let count = PIECE.min(self.frames() - self.done);
        if count == 0 {
            return None;
        }
        let size = self.header.format.frame_bytes();
        let from = self.header.data_offset as usize + self.done * size;
        let [left, right] = &mut self.piece;
        let outs = &mut [&mut left[..count], &mut right[..count]];
        decode_frames(
            &self.header.format,
            self.bytes.get(from..from + count * size)?,
            outs,
        );
        self.done += count;
        let [left, right] = &self.piece;
        Some([&left[..count], &right[..count]])
    }
}

/// What a file sounds like, for the eye and for even loudness.
#[derive(Debug)]
pub struct Scan {
    /// For each [`OUTLINE`] frames the lowest and the highest sample of all channels.
    pub outline: Vec<[f32; 2]>,
    /// The largest sample.
    pub peak: f32,
    seen: usize,
    channels: usize,
    meter: LoudnessMeter,
}

impl Scan {
    /// A scan of a file of this rate, with 1 or 2 channels.
    pub fn new(rate: u32, channels: usize) -> Result<Scan, String> {
        Ok(Scan {
            outline: Vec::new(),
            peak: 0.0,
            seen: 0,
            channels,
            meter: LoudnessMeter::new(rate, channels).map_err(|e| e.to_string())?,
        })
    }

    /// Look at the next piece.
    pub fn add(&mut self, piece: [&[f32]; 2]) {
        let piece = &piece[..self.channels];
        // It fails only on another number of channels, which `new` was told.
        let _ = self.meter.process(piece);
        for at in 0..piece[0].len() {
            if self.seen.is_multiple_of(OUTLINE) {
                self.outline.push([0.0; 2]);
            }
            self.seen += 1;
            let Some([low, high]) = self.outline.last_mut() else {
                return;
            };
            for channel in piece {
                *low = low.min(channel[at]);
                *high = high.max(channel[at]);
            }
            self.peak = self.peak.max(-*low).max(*high);
        }
    }

    /// The loudness of all that was added, in LUFS. Negative infinity for silence.
    pub fn loudness(&self) -> f32 {
        self.meter.integrated_lufs()
    }

    /// The gain that makes this file as loud as the others: up or down to −16 LUFS, but never so far up that its largest
    /// sample passes −1 dBFS. So nothing has to be limited, and nothing is.
    pub fn even_gain(&self) -> f32 {
        let loudness = self.loudness();
        if !loudness.is_finite() || self.peak <= 0.0 {
            return 1.0;
        }
        let wanted = db_to_gain(EVEN_LUFS - loudness);
        wanted
            .min(db_to_gain(EVEN_PEAK_DB) / self.peak)
            .min(MOST_GAIN)
    }
}

/// Samples in memory, ready to play.
#[derive(Clone, Debug, PartialEq)]
pub struct Track {
    rate: u32,
    channels: Vec<Vec<f32>>,
}

impl Track {
    /// An empty track with room for `frames` frames, so that [`Track::push`] never has to move it.
    pub fn with_room(rate: u32, channels: usize, frames: usize) -> Track {
        let channel = || Vec::with_capacity(frames);
        Track {
            rate,
            channels: (0..channels.clamp(1, 2)).map(|_| channel()).collect(),
        }
    }

    /// Add a piece at the end.
    pub fn push(&mut self, piece: [&[f32]; 2]) {
        for (channel, new) in self.channels.iter_mut().zip(piece) {
            channel.extend_from_slice(new);
        }
    }

    /// Read a whole file.
    pub fn read(bytes: Vec<u8>) -> Result<(Track, Scan), String> {
        let mut reader = Reader::open(bytes)?;
        let (rate, channels) = (reader.rate(), reader.channels());
        let mut track = Track::with_room(rate, channels, reader.frames());
        let mut scan = Scan::new(rate, channels)?;
        while let Some(piece) = reader.piece() {
            track.push(piece);
            scan.add(piece);
        }
        Ok((track, scan))
    }

    /// The sample rate it was made at.
    pub fn hertz(&self) -> u32 {
        self.rate
    }
}

/// How the sampler reads a track. It plays a track of any rate at the right speed on a device of any rate.
impl Source for Track {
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

#[cfg(test)]
mod tests {
    use scriptorium_codec::{SampleFormat, encode_wav};

    use super::*;

    fn wav(channels: &[Vec<f32>], rate: u32, format: SampleFormat) -> Vec<u8> {
        encode_wav(channels, rate, format).unwrap()
    }

    #[test]
    fn a_file_read_in_pieces_is_the_file() {
        let left: Vec<f32> = (0..30_001).map(|n| (n % 101) as f32 / 128.0).collect();
        let right: Vec<f32> = left.iter().map(|x| -0.5 * x).collect();
        let bytes = wav(&[left.clone(), right.clone()], 44_100, SampleFormat::F32);
        let (track, scan) = Track::read(bytes).unwrap();
        assert_eq!((track.hertz(), track.frames()), (44_100, 30_001));
        assert_eq!(track.channel(0), Some(&left[..]));
        assert_eq!(track.channel(1), Some(&right[..]));
        assert_eq!(scan.outline.len(), 30_001usize.div_ceil(OUTLINE));
        assert_eq!(scan.outline[0], [-50.0 / 128.0, 100.0 / 128.0]);
        assert_eq!(scan.peak, 100.0 / 128.0);
    }

    #[test]
    fn of_six_channels_the_first_two_are_kept() {
        let channels: Vec<Vec<f32>> = (0..6).map(|n| vec![n as f32 / 8.0; 100]).collect();
        let (track, _) = Track::read(wav(&channels, 48_000, SampleFormat::F32)).unwrap();
        assert_eq!(track.channel_count(), 2);
        assert_eq!(track.channel(1).unwrap()[50], 0.125);
    }

    #[test]
    fn even_loudness_turns_down_what_is_loud_and_never_lets_a_quiet_file_clip() {
        let wave = |level: f32| -> Vec<f32> {
            (0..96_000)
                .map(|n| if n / 48 % 2 == 0 { level } else { -level })
                .collect()
        };
        let gain = |samples: Vec<f32>| {
            let (_, scan) = Track::read(wav(&[samples], 48_000, SampleFormat::F32)).unwrap();
            (scan.even_gain(), scan)
        };
        let (down, loud) = gain(wave(0.9));
        assert!((20.0 * down.log10() + loud.loudness() + 16.0).abs() < 0.01);
        assert!(down < 0.5);
        // One loud click in a quiet file.
        let mut quiet = wave(0.02);
        quiet[50_000] = 0.6;
        let (up, _) = gain(quiet);
        assert!(up > 1.4 && up * 0.6 <= 0.8914);
        assert_eq!(gain(vec![0.0; 48_000]).0, 1.0);
    }

    #[test]
    fn what_cannot_be_played_is_refused_in_words() {
        let error = |bytes: Vec<u8>| Reader::open(bytes).unwrap_err();
        assert_eq!(
            error(b"not a sound at all, but text".into()),
            "not a WAV or AIFF file"
        );
        assert!(error(wav(&[vec![0.0; 9]], 4_000, SampleFormat::I16)).contains("4000 Hz"));
        assert!(error(wav(&[Vec::new()], 48_000, SampleFormat::I16)).contains("no sound"));
        let long = vec![0.0; 8_000 * 60 * 20 + 1];
        assert!(error(wav(&[long], 8_000, SampleFormat::I16)).contains("20 minutes"));
    }
}
