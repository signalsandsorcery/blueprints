//! Saving: the arrangement, read once more from its beginning, as a WAV file.

use std::sync::Arc;

pub use scriptorium_codec::SampleFormat;
use scriptorium_codec::{EncodeError, WavStream};

use crate::arrangement::Arrangement;

/// Frames in one piece of the file.
const PIECE: usize = 12_000;
/// The loudest sample of a file that would be louder than full level: −0.1 dB.
const LOUDEST: f32 = 0.988_553_1;

/// Writes the file piece by piece, so that whoever calls it can do other work in between.
#[derive(Debug)]
pub struct Saving {
    song: Arc<Arrangement>,
    gain: f32,
    stream: Option<WavStream>,
    at: usize,
    samples: [Vec<f32>; 2],
    bytes: Vec<u8>,
}

impl Saving {
    /// Begin. Clips on many tracks can add up to more than a file can hold. Then all of it is turned down, just enough.
    pub fn new(
        song: Arc<Arrangement>,
        rate: u32,
        format: SampleFormat,
    ) -> Result<Saving, EncodeError> {
        let stream = WavStream::new(2, rate, format)?;
        let bytes = stream.header_for(song.frames() as u64).as_bytes().to_vec();
        let mut samples = [vec![0.0; PIECE], vec![0.0; PIECE]];
        let [left, right] = &mut samples;
        let mut peak = 0.0f32;
        for at in (0..song.frames()).step_by(PIECE) {
            song.read(at, left, right);
            for x in left.iter().chain(right.iter()) {
                peak = peak.max(x.abs());
            }
        }
        Ok(Saving {
            song,
            gain: if peak > 1.0 { LOUDEST / peak } else { 1.0 },
            stream: Some(stream),
            at: 0,
            samples,
            bytes,
        })
    }

    /// How much it was turned down. 1 is not at all.
    pub fn gain(&self) -> f32 {
        self.gain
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
        let count = PIECE.min(self.song.frames() - self.at);
        if count == 0 {
            // A file with an odd number of bytes gets one more.
            let (_, closing) = stream.finish();
            self.bytes.extend_from_slice(closing);
            return !closing.is_empty();
        }
        let [left, right] = &mut self.samples;
        self.song
            .read(self.at, &mut left[..count], &mut right[..count]);
        if self.gain != 1.0 {
            for x in left[..count].iter_mut().chain(&mut right[..count]) {
                *x *= self.gain;
            }
        }
        self.at += count;
        self.bytes.resize(count * stream.bytes_per_frame(), 0);
        let channels = [&left[..count], &right[..count]];
        // It fails only on a wrong number of channels or too little room, and both are right here.
        let written = stream.encode(&channels, &mut self.bytes);
        self.stream = Some(stream);
        written.is_ok()
    }
}

/// The whole file at once.
pub fn wav(song: &Arc<Arrangement>, rate: u32, format: SampleFormat) -> Result<Vec<u8>, String> {
    let mut saving = Saving::new(Arc::clone(song), rate, format).map_err(|e| format!("{e:?}"))?;
    let mut out = saving.bytes().to_vec();
    while saving.step() {
        out.extend_from_slice(saving.bytes());
    }
    Ok(out)
}
