//! A sound for a person to keep: a WAV file that is made a piece at a time, so that a page can draw and be pressed
//! meanwhile.
//!
//! A page has the engine's module twice: in the worklet for the sound, and as its own instance. The second one makes the
//! file. It runs the same engine in the same blocks of [`BLOCK`] frames, only faster, so the samples are those of the
//! worklet. `page/save.js` collects the pieces.

use std::cell::RefCell;

use scriptorium_codec::{SampleFormat, WavStream};

/// Frames that an engine is asked for at once: as many as a browser asks a worklet for.
pub const BLOCK: usize = 128;
/// Blocks in one piece of the file: 85 ms at 48 000 Hz.
const BLOCKS: usize = 32;

/// The left and the right side of one block.
pub type Sides = [[f32; BLOCK]; 2];

/// A file on its way.
pub struct Saving {
    render: Box<dyn FnMut(&mut Sides)>,
    stream: Option<WavStream>,
    /// Frames that are rendered and not kept, and then those of the file.
    skip: u64,
    left: u64,
    bytes: Vec<u8>,
}

impl std::fmt::Debug for Saving {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Saving")
            .field("skip", &self.skip)
            .field("left", &self.left)
            .finish_non_exhaustive()
    }
}

impl Saving {
    /// A stereo file at `rate` of the `frames` frames that come after the first `skip` ones, with 24 bits, or 32 for
    /// floats. `render` gives the next block each time. `None` for a file of nothing, or at a rate that no file can have.
    pub fn new(
        rate: u32,
        skip: u64,
        frames: u64,
        bits: u32,
        render: impl FnMut(&mut Sides) + 'static,
    ) -> Option<Saving> {
        let format = if bits == 32 {
            SampleFormat::F32
        } else {
            SampleFormat::I24
        };
        let stream = WavStream::new(2, rate, format).ok()?;
        let bytes = stream.header_for(frames).as_bytes().to_vec();
        (frames > 0).then(|| Saving {
            render: Box::new(render),
            stream: Some(stream),
            skip,
            left: frames,
            bytes,
        })
    }

    /// The bytes that are ready: the header first, then what [`Saving::step`] made.
    pub fn bytes(&self) -> &[u8] {
        &self.bytes
    }

    /// Make the next bytes. There can be none, while the frames before the file are rendered. False when the file is
    /// complete.
    pub fn step(&mut self) -> bool {
        self.bytes.clear();
        let Some(mut stream) = self.stream.take().filter(|_| self.left > 0) else {
            return false;
        };
        let mut sides = [const { Vec::new() }; 2];
        for _ in 0..BLOCKS {
            let mut block = [[0.0; BLOCK]; 2];
            (self.render)(&mut block);
            let from = self.skip.min(BLOCK as u64) as usize;
            let count = self.left.min((BLOCK - from) as u64) as usize;
            for (side, block) in sides.iter_mut().zip(&block) {
                side.extend_from_slice(&block[from..from + count]);
            }
            self.skip -= from as u64;
            self.left -= count as u64;
            if self.left == 0 {
                break;
            }
        }
        self.bytes
            .resize(sides[0].len() * stream.bytes_per_frame(), 0);
        // Both sides are equally long and there is room for them, so it cannot refuse. If it did, the file would be shorter
        // than its header says, and the page looks at that.
        if stream.encode(&sides, &mut self.bytes).is_err() {
            self.bytes.clear();
            return false;
        }
        self.stream = Some(stream);
        true
    }
}

thread_local!(static SAVING: RefCell<Option<Saving>> = const { RefCell::new(None) });

/// Make this the file that the functions below are about. False if there is none.
pub fn begin(saving: Option<Saving>) -> bool {
    SAVING.set(saving);
    SAVING.with_borrow(Option::is_some)
}

/// What a page calls as `save_piece`: make the next bytes. False when the file is complete. Its engine is freed then.
pub fn piece() -> bool {
    let more = SAVING.with_borrow_mut(|saving| saving.as_mut().is_some_and(Saving::step));
    if !more {
        SAVING.set(None);
    }
    more
}

/// What a page calls as `saved`: where the bytes are that are ready.
pub fn at() -> *const u8 {
    SAVING.with_borrow(|saving| {
        saving
            .as_ref()
            .map_or(std::ptr::null(), |saving| saving.bytes().as_ptr())
    })
}

/// What a page calls as `saved_bytes`: how many there are.
pub fn count() -> usize {
    SAVING.with_borrow(|saving| saving.as_ref().map_or(0, |saving| saving.bytes().len()))
}

/// The whole file, as `wavInPieces()` in `page/save.js` collects it. For a test in Rust, which cannot read through a
/// pointer without unsafe code.
pub fn whole() -> Vec<u8> {
    let mut file = Vec::new();
    loop {
        SAVING.with_borrow(|saving| {
            if let Some(saving) = saving {
                file.extend_from_slice(saving.bytes());
            }
        });
        if !piece() {
            return file;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Blocks in which each sample says which frame it is.
    fn counting() -> impl FnMut(&mut Sides) {
        let mut frame = 0;
        move |sides| {
            let [left, right] = sides;
            for (left, right) in left.iter_mut().zip(right) {
                let now = frame as f32 / 65_536.0;
                (*left, *right) = (now, -now);
                frame += 1;
            }
        }
    }

    #[test]
    fn the_file_has_the_frames_that_were_asked_for_and_no_others() {
        // Around the edges of a block and of a piece.
        for skip in [0, 1, 127, 128, 129, 4_096, 5_000] {
            for frames in [1, 127, 128, 4_095, 4_096, 4_097, 10_000] {
                assert!(begin(Saving::new(48_000, skip, frames, 32, counting())));
                let file = whole();
                let sides: [Vec<f32>; 2] = [1.0, -1.0].map(|sign| {
                    (skip..skip + frames)
                        .map(|frame| sign * frame as f32 / 65_536.0)
                        .collect()
                });
                let mut stream = WavStream::new(2, 48_000, SampleFormat::F32).unwrap();
                let mut expected = stream.header_for(frames).as_bytes().to_vec();
                let header = expected.len();
                expected.resize(header + 8 * frames as usize, 0);
                stream.encode(&sides, &mut expected[header..]).unwrap();
                assert!(file == expected, "{frames} frames after {skip}");
                assert_eq!((count(), piece()), (0, false), "it is let go");
            }
        }
    }

    #[test]
    fn a_file_of_nothing_is_refused() {
        assert!(!begin(Saving::new(48_000, 0, 0, 24, counting())));
        assert!(!begin(Saving::new(0, 0, 100, 24, counting())));
        assert!(at().is_null() && whole().is_empty());
    }
}
