//! Saving: the edit, read once more from its beginning, as a WAV file.

pub use scriptorium_codec::SampleFormat;
use scriptorium_codec::{EncodeError, WavStream};

use crate::edit::Edit;

/// Frames in one piece of the file.
const PIECE: usize = 12_000;

/// Writes the file piece by piece, so that whoever calls it can do other work in between.
#[derive(Debug)]
pub struct Saving {
    edit: Edit,
    stream: Option<WavStream>,
    at: usize,
    samples: [Vec<f32>; 2],
    bytes: Vec<u8>,
}

impl Saving {
    /// Begin. A file of 32-bit floats holds exactly what is heard. One of 24 or 16 bits rounds each sample to the nearest
    /// step and cuts what is louder than full level.
    pub fn new(edit: &Edit, format: SampleFormat) -> Result<Saving, EncodeError> {
        let stream = WavStream::new(edit.channels() as u16, edit.rate(), format)?;
        let bytes = stream.header_for(edit.frames() as u64).as_bytes().to_vec();
        Ok(Saving {
            edit: edit.clone(),
            stream: Some(stream),
            at: 0,
            samples: [vec![0.0; PIECE], vec![0.0; PIECE]],
            bytes,
        })
    }

    /// The bytes that are ready: the header first, then what [`Saving::step`] made.
    pub fn bytes(&self) -> &[u8] {
        &self.bytes
    }

    /// Make the next bytes. False when the file is complete.
    pub fn step(&mut self) -> bool {
        self.bytes.clear();
        let Some(mut stream) = self.stream.take() else {
            return false;
        };
        let count = PIECE.min(self.edit.frames() - self.at);
        if count == 0 {
            // A file with an odd number of bytes gets one more.
            let (_, closing) = stream.finish();
            self.bytes.extend_from_slice(closing);
            return !closing.is_empty();
        }
        let [left, right] = &mut self.samples;
        self.edit
            .read(self.at, &mut left[..count], &mut right[..count]);
        self.at += count;
        self.bytes.resize(count * stream.bytes_per_frame(), 0);
        let channels = [&left[..count], &right[..count]];
        // It fails only on a wrong number of channels or too little room, and both are right here.
        let written = stream.encode(&channels[..self.edit.channels()], &mut self.bytes);
        self.stream = Some(stream);
        written.is_ok()
    }
}

/// The whole file at once.
pub fn wav(edit: &Edit, format: SampleFormat) -> Result<Vec<u8>, String> {
    let mut saving = Saving::new(edit, format).map_err(|e| format!("{e:?}"))?;
    let mut out = saving.bytes().to_vec();
    while saving.step() {
        out.extend_from_slice(saving.bytes());
    }
    Ok(out)
}

/// The format for a number of bits: 16 or 24, and floats for every other.
pub fn format(bits: u32) -> SampleFormat {
    match bits {
        16 => SampleFormat::I16,
        24 => SampleFormat::I24,
        _ => SampleFormat::F32,
    }
}
