//! From a file's bytes to a sound in memory.
//!
//! [`Reader`] decodes a quarter of a second at a time, so that whoever calls it can do other work in between. It fills a
//! [`Sound`]. Clips point into it, and it never changes.

use cantrips::sampler::{Note, NoteId, NoteOn, Pool, SamplerConfig, Source};
use scriptorium_codec::{Header, SliceSource, decode_frames, parse_header};

/// Frames in one piece of a file.
pub const PIECE: usize = 12_000;
/// Frames each point of the outline stands for.
const OUTLINE: usize = 512;
/// The sample rates that can be played.
const RATES: std::ops::RangeInclusive<u32> = 8_000..=192_000;
/// The longest file. A sound is held in memory whole, at eight bytes a frame.
pub const LONGEST_MINUTES: u64 = 20;

/// Samples in memory, ready to play.
#[derive(Clone, Debug, PartialEq)]
pub struct Sound {
    /// The number it is known by.
    pub id: u32,
    /// Its name, for people.
    pub name: String,
    rate: u32,
    channels: Vec<Vec<f32>>,
    /// For each [`OUTLINE`] frames the lowest and the highest sample of all channels.
    outline: Vec<[f32; 2]>,
}

impl Sound {
    /// An empty sound with room for `frames` frames, so that [`Sound::push`] never has to move it. It has the number 0
    /// and no name.
    pub fn with_room(rate: u32, channels: usize, frames: usize) -> Sound {
        Sound {
            id: 0,
            name: String::new(),
            rate,
            channels: (0..channels.clamp(1, 2))
                .map(|_| Vec::with_capacity(frames))
                .collect(),
            outline: Vec::with_capacity(frames.div_ceil(OUTLINE)),
        }
    }

    /// Add a piece at the end.
    pub fn push(&mut self, piece: [&[f32]; 2]) {
        let from = self.channels[0].len();
        for (channel, new) in self.channels.iter_mut().zip(piece) {
            channel.extend_from_slice(new);
        }
        for at in from..self.channels[0].len() {
            if at.is_multiple_of(OUTLINE) {
                self.outline.push([0.0; 2]);
            }
            if let Some(point) = self.outline.last_mut() {
                self.channels.iter().for_each(|c| widen(point, c[at]));
            }
        }
    }

    /// Read a whole file.
    pub fn read(bytes: Vec<u8>) -> Result<Sound, String> {
        let mut reader = Reader::open(bytes)?;
        while reader.piece() {}
        Ok(reader.sound)
    }

    /// The same sound at another sample rate. The sampler plays it as one long note.
    pub fn converted(&self, rate: u32) -> Result<Sound, String> {
        const BLOCK: usize = 512;
        let (from, long) = (u64::from(self.rate), self.frames() as u64);
        let frames = (long * u64::from(rate)).div_ceil(from) as usize;
        let mut pool = Pool::new(rate, 1, SamplerConfig::default());
        let note = Note {
            one_shot: true,
            ..Note::DEFAULT
        };
        let started = pool.note_on(NoteId(0), self, &note, 0);
        if !matches!(started, Ok(NoteOn::Started(_))) {
            return Err(format!("{} Hz cannot be made into {rate} Hz", self.rate));
        }
        let mut sound = Sound::with_room(rate, self.channels.len(), frames);
        (sound.id, sound.name) = (self.id, self.name.clone());
        let (mut left, mut right) = ([0.0; BLOCK], [0.0; BLOCK]);
        while sound.frames() < frames {
            let count = BLOCK.min(frames - sound.frames());
            pool.process(&mut [&mut left[..count], &mut right[..count]])
                .map_err(|e| e.to_string())?;
            sound.push([&left[..count], &right[..count]]);
        }
        Ok(sound)
    }

    /// The sample rate it was made at.
    pub fn hertz(&self) -> u32 {
        self.rate
    }

    /// The samples, one list for each channel.
    pub fn samples(&self) -> &[Vec<f32>] {
        &self.channels
    }

    /// Look at the frames from `from` up to `to`: into each column its lowest and its highest sample.
    pub fn view(&self, from: usize, to: usize, columns: &mut [[f32; 2]]) {
        let to = to.min(self.channels[0].len());
        let from = from.min(to);
        let count = columns.len().max(1);
        let edge = |n: usize| from + ((to - from) as u64 * n as u64 / count as u64) as usize;
        for (n, column) in columns.iter_mut().enumerate() {
            let (first, last) = (edge(n), edge(n + 1));
            *column = [0.0; 2];
            if last - first >= 2 * OUTLINE {
                // So many frames in one column: what was noted while reading is exact enough, and far faster.
                for point in &self.outline[first / OUTLINE..last / OUTLINE] {
                    point.iter().for_each(|x| widen(column, *x));
                }
            } else {
                // Closer than one frame to a column, neighbours show the same one.
                let last = last.max(first + 1).min(to);
                for channel in &self.channels {
                    let samples = channel.get(first..last).unwrap_or_default();
                    samples.iter().for_each(|x| widen(column, *x));
                }
            }
        }
    }
}

fn widen([low, high]: &mut [f32; 2], x: f32) {
    *low = low.min(x);
    *high = high.max(x);
}

/// How `cantrips` reads a sound.
impl Source for Sound {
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

/// Reads a WAV or AIFF file piece by piece.
#[derive(Debug)]
pub struct Reader {
    bytes: Vec<u8>,
    header: Header,
    piece: [Vec<f32>; 2],
    sound: Sound,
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
        // Of more than two channels, the first two are the front left and right.
        let sound = Sound::with_room(rate, header.kept_channels(2), header.frames as usize);
        Ok(Reader {
            bytes,
            header,
            piece: [vec![0.0; PIECE], vec![0.0; PIECE]],
            sound,
        })
    }

    /// Read the next piece. False when the sound is complete.
    pub fn piece(&mut self) -> bool {
        let done = self.sound.frames();
        let count = PIECE.min(self.header.frames as usize - done);
        let size = self.header.format.frame_bytes();
        let from = self.header.data_offset as usize + done * size;
        let Some(bytes) = self.bytes.get(from..from + count * size) else {
            return false;
        };
        let [left, right] = &mut self.piece;
        let outs = &mut [&mut left[..count], &mut right[..count]];
        decode_frames(&self.header.format, bytes, outs);
        self.sound
            .push([&self.piece[0][..count], &self.piece[1][..count]]);
        count > 0
    }

    /// What has been read. After the last piece it is the sound.
    pub fn into_sound(self) -> Sound {
        self.sound
    }
}

#[cfg(test)]
mod tests {
    use scriptorium_codec::{SampleFormat, encode_wav};

    use super::*;

    #[test]
    fn a_file_read_in_pieces_is_the_file_and_every_view_shows_its_peaks() {
        let mut left: Vec<f32> = (0..90_001).map(|n| (n % 101) as f32 / 512.0).collect();
        let right: Vec<f32> = left.iter().map(|x| -0.5 * x).collect();
        left[70_000] = 0.75;
        let bytes = encode_wav(&[left.clone(), right.clone()], 44_100, SampleFormat::F32);
        let sound = Sound::read(bytes.unwrap()).unwrap();
        assert_eq!((sound.hertz(), sound.frames()), (44_100, 90_001));
        assert_eq!(sound.samples(), [left, right]);
        // From far away and from close by, the loud sample is in the column it belongs to.
        for (from, to, columns, column) in [
            (0, 90_001, 10, 7),
            (0, 90_001, 1_000, 777),
            (69_990, 70_010, 20, 10),
            (69_999, 70_003, 40, 10),
        ] {
            let mut view = vec![[0.0; 2]; columns];
            sound.view(from, to, &mut view);
            assert_eq!(view[column][1], 0.75, "{from} to {to} in {columns}");
            assert_eq!(view[column - 2][1].max(0.2), 0.2);
        }
    }

    #[test]
    fn what_cannot_be_played_is_refused_in_words() {
        let error = |bytes: Vec<u8>| Sound::read(bytes).unwrap_err();
        let wav = |samples: Vec<f32>, rate| encode_wav(&[samples], rate, SampleFormat::I16);
        assert_eq!(
            error(b"not a sound at all, but text".into()),
            "not a WAV or AIFF file"
        );
        assert!(error(wav(vec![0.0; 9], 4_000).unwrap()).contains("4000 Hz"));
        assert!(error(wav(Vec::new(), 48_000).unwrap()).contains("no sound"));
        let long = vec![0.0; 8_000 * 60 * LONGEST_MINUTES as usize + 1];
        assert!(error(wav(long, 8_000).unwrap()).contains("20 minutes"));
    }
}
