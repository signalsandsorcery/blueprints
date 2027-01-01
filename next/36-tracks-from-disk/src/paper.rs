//! A WAV file that is made up while it is read. It has any length and takes no room on a disk.

use scriptorium_codec::{DecodeError, SampleFormat, Source, WavStream};

/// What a file holds: the sample of each frame.
pub type Sound = Box<dyn Fn(u64) -> i16 + Send>;

/// One channel of 16 bits, with a true header in front of it.
pub struct Paper {
    header: Vec<u8>,
    frames: u64,
    sound: Sound,
    /// From this frame on nothing can be read, as on a disk with a bad place.
    bad: u64,
}

impl Paper {
    /// A file of this many frames.
    pub fn new(rate: u32, frames: u64, sound: Sound) -> Result<Paper, String> {
        let stream = WavStream::new(1, rate, SampleFormat::I16).map_err(|e| e.to_string())?;
        Ok(Paper {
            header: stream.header_for(frames).as_bytes().to_vec(),
            frames,
            sound,
            bad: u64::MAX,
        })
    }

    /// The same, and from this frame on every read fails.
    pub fn bad_from(self, frame: u64) -> Paper {
        Paper { bad: frame, ..self }
    }
}

impl Source for Paper {
    fn len(&self) -> u64 {
        self.header.len() as u64 + 2 * self.frames
    }

    fn read_exact_at(&mut self, offset: u64, buf: &mut [u8]) -> Result<(), DecodeError> {
        let end = offset.checked_add(buf.len() as u64);
        if end.is_none_or(|end| end > self.len()) {
            return Err(DecodeError::UnexpectedEof { offset });
        }
        let front = self.header.len() as u64;
        if end.is_some_and(|end| end > front && (end - front).div_ceil(2) > self.bad) {
            return Err(DecodeError::Read(std::io::ErrorKind::Other));
        }
        // The frame made last, because each one has two bytes.
        let mut last = (u64::MAX, [0; 2]);
        for (at, byte) in (offset..).zip(buf) {
            *byte = match at.checked_sub(front) {
                None => self.header[at as usize],
                Some(at) => {
                    if last.0 != at / 2 {
                        last = (at / 2, (self.sound)(at / 2).to_le_bytes());
                    }
                    last.1[(at % 2) as usize]
                }
            };
        }
        Ok(())
    }
}
