//! Audio that never changes: what a file held, in memory.
//!
//! [`Reader`] decodes a file a quarter of a second at a time, so that whoever calls it can do other work in between. The
//! result is a [`Sound`]. No edit ever writes to one.

use std::sync::Arc;

use cantrips::sampler::{Note, NoteId, NoteOn, Pool, SamplerConfig, Source};
use scriptorium_codec::{Header, SliceSource, decode_frames, parse_header};

/// Frames in one piece of a file.
pub const PIECE: usize = 12_000;
/// Frames each point of an outline stands for.
pub const OUTLINE: usize = 256;
/// The sample rates that can be edited. The sampler, which converts between them, has no others.
pub const RATES: std::ops::RangeInclusive<u32> = 8_000..=192_000;
/// The longest file, in frames: a little over ten minutes at 48 kHz. It is held in memory whole.
pub const LONGEST: usize = 30_000_000;

/// The lowest and the highest sample of a stretch.
pub type LowHigh = [f32; 2];

/// Samples in memory and their rate.
#[derive(Debug, PartialEq)]
pub struct Sound {
    /// The number the engine and the page know it by.
    pub id: u32,
    rate: u32,
    channels: Vec<Vec<f32>>,
    outline: Vec<Vec<LowHigh>>,
}

impl Sound {
    /// An empty sound with room for `frames` frames, so that [`Sound::push`] never has to move it.
    pub fn with_room(id: u32, rate: u32, channels: usize, frames: usize) -> Sound {
        let channel = || Vec::with_capacity(frames);
        Sound {
            id,
            rate,
            channels: (0..channels.clamp(1, 2)).map(|_| channel()).collect(),
            outline: Vec::new(),
        }
    }

    /// Add a piece at the end.
    pub fn push(&mut self, piece: [&[f32]; 2]) {
        for (channel, new) in self.channels.iter_mut().zip(piece) {
            channel.extend_from_slice(new);
        }
    }

    /// Work out the outline, for drawing. What only plays needs none.
    pub fn outlined(mut self) -> Sound {
        let low_high = |block: &[f32]| {
            block
                .iter()
                .fold([0.0f32; 2], |[low, high], x| [low.min(*x), high.max(*x)])
        };
        self.outline = self
            .channels
            .iter()
            .map(|c| c.chunks(OUTLINE).map(low_high).collect())
            .collect();
        self
    }

    /// Read a whole file.
    pub fn read(id: u32, bytes: Vec<u8>) -> Result<Sound, String> {
        let mut reader = Reader::open(bytes)?;
        let mut sound = Sound::with_room(id, reader.rate(), reader.channels(), reader.frames());
        while let Some(piece) = reader.piece() {
            sound.push(piece);
        }
        Ok(sound.outlined())
    }

    /// The sample rate.
    pub fn hertz(&self) -> u32 {
        self.rate
    }

    /// 1 or 2.
    pub fn channels(&self) -> usize {
        self.channels.len()
    }

    /// The length in frames.
    pub fn frames(&self) -> usize {
        self.channels[0].len()
    }

    /// The samples of a channel. A sound with one channel has it on both sides.
    pub fn samples(&self, channel: usize) -> &[f32] {
        &self.channels[channel.min(self.channels.len() - 1)]
    }

    /// The outline of a channel: a [`LowHigh`] for each [`OUTLINE`] frames. Empty before [`Sound::outlined`].
    pub fn outline(&self, channel: usize) -> &[LowHigh] {
        self.outline
            .get(channel.min(self.channels.len() - 1))
            .map_or(&[], Vec::as_slice)
    }

    /// The same sound at another sample rate and number of channels. The sampler plays it as one long note.
    pub fn converted(
        self: &Arc<Sound>,
        id: u32,
        rate: u32,
        channels: usize,
    ) -> Result<Sound, String> {
        const BLOCK: usize = 512;
        let frames =
            (self.frames() as u64 * u64::from(rate)).div_ceil(u64::from(self.rate)) as usize;
        let mut pool = Pool::new(rate, 1, SamplerConfig::default());
        let note = Note {
            one_shot: true,
            ..Note::DEFAULT
        };
        let started = pool.note_on(NoteId(0), AsSource(Arc::clone(self)), &note, 0);
        if !matches!(started, Ok(NoteOn::Started(_))) {
            return Err(format!("{} Hz cannot be made into {rate} Hz", self.rate));
        }
        let mut sound = Sound::with_room(id, rate, channels, frames);
        let (mut left, mut right) = ([0.0; BLOCK], [0.0; BLOCK]);
        while sound.frames() < frames {
            let count = BLOCK.min(frames - sound.frames());
            pool.process(&mut [&mut left[..count], &mut right[..count]])
                .map_err(|e| e.to_string())?;
            if channels == 1 {
                for (l, r) in left.iter_mut().zip(&right) {
                    *l = 0.5 * (*l + r);
                }
            }
            sound.push([&left[..count], &right[..count]]);
        }
        Ok(sound.outlined())
    }
}

/// How the sampler reads a sound.
struct AsSource(Arc<Sound>);

impl Source for AsSource {
    fn channel_count(&self) -> usize {
        self.0.channels.len()
    }

    fn channel(&self, index: usize) -> Option<&[f32]> {
        self.0.channels.get(index).map(Vec::as_slice)
    }

    fn rate(&self) -> Option<f64> {
        Some(f64::from(self.0.rate))
    }
}

/// Reads a WAV or AIFF file piece by piece.
#[derive(Debug)]
pub struct Reader {
    bytes: Vec<u8>,
    header: Header,
    rate: u32,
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
            return Err(format!("{rate} Hz; 8000 to 192000 Hz can be edited"));
        }
        if header.frames == 0 {
            return Err("there is no sound in it".into());
        }
        if header.frames > LONGEST as u64 {
            let minutes = LONGEST as f64 / f64::from(rate) / 60.0;
            return Err(format!(
                "longer than {minutes:.1} minutes, the most at {rate} Hz"
            ));
        }
        Ok(Reader {
            bytes,
            header,
            rate,
            done: 0,
            piece: [vec![0.0; PIECE], vec![0.0; PIECE]],
        })
    }

    /// The file's sample rate.
    pub fn rate(&self) -> u32 {
        self.rate
    }

    /// 1 or 2. Of more channels the first two are read, the front left and right.
    pub fn channels(&self) -> usize {
        self.header.kept_channels(2)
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
        decode_frames(
            &self.header.format,
            self.bytes.get(from..from + count * size)?,
            &mut [&mut left[..count], &mut right[..count]],
        );
        self.done += count;
        let [left, right] = &self.piece;
        Some([&left[..count], &right[..count]])
    }
}
