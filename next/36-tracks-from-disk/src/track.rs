//! A file becomes a track: a [`Reader`] for the audio thread and a [`Feeder`] for the thread that reads the disk.
//!
//! `scriptorium-stream` makes the two, joined by a buffer of two seconds. The reader never waits. When the disk is late its
//! sound goes in 5 ms, its clock runs on, and when there is something to play again it comes back where it should be by then.

use scriptorium_codec::{Header, Source, parse_header};
use scriptorium_stream::{Config, Feeder, FileFrames, Reader, stream};

/// The most tracks that play at once.
pub const MOST_TRACKS: usize = 24;
/// How much of a track is read ahead. There is room for this twice: a place to jump to is read while the old one plays.
pub const AHEAD_SECONDS: f64 = 2.0;
/// The parts in which that is read. The stream takes at most a quarter at a time.
const READS: usize = 4;
/// The sample rates that can be played.
const RATES: std::ops::RangeInclusive<f64> = 8_000.0..=192_000.0;

/// A file that is open. `B` is where its bytes come from.
pub struct Track<B: Source> {
    /// What it is called.
    pub name: String,
    /// Its sample rate.
    pub rate: u32,
    /// Its length.
    pub frames: u64,
    /// For the audio thread.
    pub reader: Reader,
    /// For the thread that reads the disk.
    pub feeder: Feeder<FileFrames<B>>,
}

/// How many frames are read from the disk at a time.
pub fn frames_of_a_read(rate: u32) -> usize {
    (AHEAD_SECONDS * f64::from(rate)) as usize / READS
}

/// How many bytes are read from this file at a time.
pub fn bytes_of_a_read(header: &Header) -> usize {
    // One read of the disk for each step of the stream. With another size the stream reads some of the file twice.
    frames_of_a_read(header.format.sample_rate as u32) * header.format.frame_bytes()
}

/// Read a file's header, and refuse what cannot be played.
pub fn look<B: Source>(name: &str, file: &mut B) -> Result<Header, String> {
    let header = parse_header(file).map_err(|e| format!("{name}: {e}"))?;
    let rate = header.format.sample_rate;
    if !RATES.contains(&rate) || rate.fract() != 0.0 {
        return Err(format!(
            "{name}: {rate} Hz; 8000 to 192000 Hz can be played"
        ));
    }
    Ok(header)
}

/// Open a WAV or AIFF file. Only its header is read. Of its channels the first two are played.
pub fn open<B: Source>(name: &str, mut file: B) -> Result<Track<B>, String> {
    let header = look(name, &mut file)?;
    let (rate, bytes) = (header.format.sample_rate, bytes_of_a_read(&header));
    let file = FileFrames::open(file, 2, bytes).map_err(|(_, e)| format!("{name}: {e}"))?;
    let config = Config {
        seconds: AHEAD_SECONDS,
        ..Config::default()
    };
    let (reader, feeder) = stream(file, config).map_err(|e| format!("{name}: {e}"))?;
    Ok(Track {
        name: name.into(),
        rate: rate as u32,
        frames: header.frames,
        reader,
        feeder,
    })
}
