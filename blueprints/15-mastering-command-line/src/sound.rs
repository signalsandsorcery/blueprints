//! A file in memory, and a file made from what the limiter gives.

use scriptorium_codec::{SampleFormat, WavStream, decode};

/// The sample rates the meters and the limiter take.
pub const RATES: std::ops::RangeInclusive<u32> = 8_000..=192_000;

/// A song in memory.
#[derive(Clone, Debug, PartialEq)]
pub struct Sound {
    /// Frames a second.
    pub rate: u32,
    /// One or two channels of the same length.
    pub channels: Vec<Vec<f32>>,
}

impl Sound {
    /// Read a WAV or AIFF file. The error is a sentence for a person.
    pub fn read(bytes: &[u8]) -> Result<Sound, String> {
        let file = decode(bytes, 2).map_err(|e| e.to_string())?;
        let format = file.header.format;
        let rate = format.sample_rate.round() as u32;
        if !RATES.contains(&rate) {
            return Err(format!("{rate} Hz; 8000 to 192000 Hz can be mastered"));
        }
        // The first two of six channels would be another mix, and a meter has to know which speaker each channel is for.
        if format.channels > 2 {
            return Err(format!("{} channels; mono or stereo only", format.channels));
        }
        if file.frames == 0 {
            return Err("no sound in it".into());
        }
        Ok(Sound {
            rate,
            channels: (0..file.channels)
                .map(|c| file.channel(c).to_vec())
                .collect(),
        })
    }

    /// The length in frames.
    pub fn frames(&self) -> usize {
        self.channels[0].len()
    }

    /// The length in seconds.
    pub fn seconds(&self) -> f64 {
        self.frames() as f64 / f64::from(self.rate)
    }

    /// The largest sample.
    pub fn peak(&self) -> f32 {
        let samples = self.channels.iter().flatten();
        samples.fold(0.0, |most, x| most.max(x.abs()))
    }
}

/// A WAV file that grows block by block.
#[derive(Debug)]
pub struct Writer {
    stream: WavStream,
    /// The sound so far, without the header.
    data: Vec<u8>,
}

impl Writer {
    /// A file like `sound`, with samples of this format.
    pub fn new(sound: &Sound, format: SampleFormat) -> Result<Writer, String> {
        let stream = WavStream::new(sound.channels.len() as u16, sound.rate, format)
            .map_err(|e| e.to_string())?;
        let room = sound.frames() * stream.bytes_per_frame() + 1;
        Ok(Writer {
            stream,
            data: Vec::with_capacity(room),
        })
    }

    /// Add a block.
    pub fn add(&mut self, block: &[&[f32]]) -> Result<(), String> {
        let from = self.data.len();
        let bytes = block[0].len() * self.stream.bytes_per_frame();
        self.data.resize(from + bytes, 0);
        self.stream
            .encode(block, &mut self.data[from..])
            .map(|_| ())
            .map_err(|e| e.to_string())
    }

    /// The whole file.
    pub fn finish(self) -> Vec<u8> {
        let (header, closing) = self.stream.finish();
        [header.as_bytes(), &self.data, closing].concat()
    }
}
