//! The song inspector behind four exported functions, for a page. The page runs it in a worker, so that a long song
//! does not hold the page up.
//!
//! 1. [`room`] gives the place for the song's file, and the page writes the bytes there.
//! 2. [`open`] reads them. Its answer is a JSON text at [`text`]: the song, or why it is refused.
//! 3. [`peaks`] gives the wave of one of the song's sounds, for drawing.
//!
//! A browser gives a page less memory than a computer gives a program. Running out of it would stop the module in the
//! middle of a song. So [`open`] asks for the memory first, and a song that needs more than there is gets the
//! answer that it is too large for this page.

// Exporting a function under a fixed name is the only thing here that Rust calls unsafe. The names are fixed in the
// browser's build alone: on a computer `open` is already the system's function for files.
#![cfg_attr(
    target_family = "wasm",
    expect(unsafe_code, reason = "exported names; there is no unsafe block")
)]

use std::cell::RefCell;
use std::ptr;

use song_inspector::{Code, Limits, Refusal, Song, clip, json, open_with, outline};

/// How much sound is tried first, in frames: just under six minutes, 64 MiB when it is decoded. Most songs are
/// shorter, and for them the page asks the browser for no more than this.
const SHORT: u64 = 16 << 20;
/// Memory that reading needs besides the decoded sound, in bytes. The longest scene is there twice while it is
/// checked, 23 MiB each time.
const BESIDE: u64 = 64 << 20;
/// The most points of a wave that [`peaks`] gives.
const MOST_POINTS: u32 = 1 << 16;

#[derive(Default)]
struct Reader {
    /// The file that the page wrote, until [`open`] has read it.
    file: Vec<u8>,
    /// Why there was no room for the file.
    no_room: Option<Refusal>,
    song: Option<Song>,
    text: String,
    wave: Vec<f32>,
}

thread_local!(static READER: RefCell<Reader> = RefCell::new(Reader::default()));

fn reader<T>(f: impl FnOnce(&mut Reader) -> T) -> T {
    READER.with_borrow_mut(f)
}

fn too_large(message: String) -> Refusal {
    let code = Some(Code::SongOverPlayerLimit);
    Refusal { code, message }
}

/// Whether this much memory can be had now. What was asked for stays with the module, so the song gets it.
fn can_have(bytes: u64) -> bool {
    let Ok(bytes) = usize::try_from(bytes) else {
        return false;
    };
    Vec::<u8>::new().try_reserve_exact(bytes).is_ok()
}

/// Open a song with the default limits, but never ask for memory that `have` does not give. `steps` are the lengths
/// of sound to try, in frames, the last of them the default limit: a song that is over a step is read again with
/// the next one.
fn open_within(file: &[u8], steps: &[u64], have: impl Fn(u64) -> bool) -> Result<Song, Refusal> {
    let whole = Limits::default();
    let mut over = None;
    for &frames in steps {
        let frames = frames.min(whole.decoded_frames);
        // A frame is two samples of two bytes.
        if !have(4 * frames + BESIDE) {
            let message = "this page did not get the memory for a song of this length";
            return Err(over.unwrap_or_else(|| too_large(message.into())));
        }
        let limits = Limits {
            decoded_frames: frames,
            ..whole
        };
        match open_with(file, &limits) {
            Err(refusal) if refusal.code == Some(Code::SongOverPlayerLimit) => over = Some(refusal),
            answer => return answer,
        }
    }
    Err(over.unwrap_or_else(|| too_large("no length of sound was tried".into())))
}

/// Room for a song's file of `length` bytes: write the file there, then call [`open`]. The song that was open before
/// is let go.
///
/// Null if the file is larger than a player opens, or if the browser does not give the memory. Write nothing then,
/// and call [`open`] all the same: it says that the song is too large.
#[cfg_attr(target_family = "wasm", unsafe(no_mangle))]
pub extern "C" fn room(length: u32) -> *mut u8 {
    reader(|r| {
        *r = Reader::default();
        let most = Limits::default().stored_bytes;
        if u64::from(length) > most {
            let said =
                format!("storedBytes: the song is {length} bytes; this player opens up to {most}");
            r.no_room = Some(too_large(said));
        } else if r.file.try_reserve_exact(length as usize).is_err() {
            let said = format!("this page did not get the memory for a file of {length} bytes");
            r.no_room = Some(too_large(said));
        }
        if r.no_room.is_some() {
            return ptr::null_mut();
        }
        r.file.resize(length as usize, 0);
        r.file.as_mut_ptr()
    })
}

/// Read the file in [`room`]: check all of it and decode every sound. The file's bytes are let go, and the song is
/// kept for [`peaks`]. Returns the length in bytes of a JSON text, which [`text`] says the place of: the song, or
/// why it is refused. `song_inspector::json` describes it.
#[cfg_attr(target_family = "wasm", unsafe(no_mangle))]
pub extern "C" fn open() -> u32 {
    reader(|r| {
        let file = std::mem::take(&mut r.file);
        let opened = match r.no_room.take() {
            Some(refusal) => Err(refusal),
            None => open_within(&file, &[SHORT, u64::MAX], can_have),
        };
        drop(file);
        r.text = json::answer(&opened);
        r.song = opened.ok();
        r.text.len() as u32
    })
}

/// Where the text of the last [`open`] is, as UTF-8.
#[cfg_attr(target_family = "wasm", unsafe(no_mangle))]
pub extern "C" fn text() -> *const u8 {
    reader(|r| r.text.as_ptr())
}

/// The wave of one sound of the open song, for drawing: 2 × `points` numbers, for each of `points` equal parts the
/// lowest and the highest sample of both channels. 1 is full level. `clip` is the sound's number in the JSON text.
///
/// Null if no song is open, if it has no such sound, or for no points or more than 65,536.
#[cfg_attr(target_family = "wasm", unsafe(no_mangle))]
pub extern "C" fn peaks(clip_number: u32, points: u32) -> *const f32 {
    reader(|r| {
        let sound = r
            .song
            .as_ref()
            .and_then(|song| clip(song, clip_number as usize));
        let Some(sound) = sound.filter(|_| (1..=MOST_POINTS).contains(&points)) else {
            return ptr::null();
        };
        r.wave = outline(sound.samples(), points as usize);
        r.wave.as_ptr()
    })
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;

    use song_inspector::open as open_song;
    use song_inspector::selftest::EXAMPLE;

    use super::*;

    /// As the page does: ask for room, write the file there, open it, and read the text.
    fn ask(file: &[u8]) -> String {
        if !room(file.len() as u32).is_null() {
            reader(|r| r.file.copy_from_slice(file));
        }
        let length = open() as usize;
        let text = reader(|r| r.text.clone());
        assert!(text.len() == length && !super::text().is_null() && reader(|r| r.file.is_empty()));
        text
    }

    #[test]
    fn the_page_s_calls_in_their_order() {
        let whole = json::answer(&open_song(EXAMPLE));
        assert!(whole.starts_with("{\"sound\":true,") && ask(EXAMPLE) == whole);

        // The example has two scenes and six transitions: sounds 0 to 7.
        for (sound, points, numbers) in [(0, 1_000, 2_000), (7, 1, 2), (1, MOST_POINTS, 2 << 16)] {
            assert!(!peaks(sound, points).is_null(), "{sound} {points}");
            assert_eq!(reader(|r| r.wave.len()), numbers);
        }
        let high = reader(|r| r.wave.iter().fold(0f32, |most, x| most.max(*x)));
        assert_eq!(high, 0.25);
        for (sound, points) in [(8, 10), (u32::MAX, 10), (0, 0), (0, MOST_POINTS + 1)] {
            assert!(peaks(sound, points).is_null(), "{sound} {points}");
        }

        // Asking for room lets go of the song before, and a second `open` has no file to read.
        assert!(!room(4).is_null() && peaks(0, 10).is_null());
        let refused = "{\"sound\":false,\"code\":\"ARCHIVE_MALFORMED\",";
        assert!(reader(|r| r.text.clone()).is_empty() && ask(b"PK\x03\x04").starts_with(refused));
        assert!(peaks(0, 10).is_null() && open() > 0 && reader(|r| r.text.starts_with(refused)));

        // A changed bit, and the page goes on with the next song.
        let mut changed = EXAMPLE.to_vec();
        changed[EXAMPLE.len() / 2] ^= 1;
        assert_eq!(ask(&changed), json::answer(&open_song(&changed)));
        assert!(ask(&changed).contains("\"CHUNK_HASH_MISMATCH\"") && ask(EXAMPLE) == whole);
    }

    #[test]
    fn a_file_larger_than_a_player_opens_gets_no_room_and_is_too_large() {
        let most = Limits::default().stored_bytes as u32;
        assert!(room(most + 1).is_null() && reader(|r| r.file.capacity()) == 0);
        let length = open() as usize;
        let text = reader(|r| r.text.clone());
        assert!(text.starts_with(
            "{\"sound\":false,\"code\":\"SONG_OVER_PLAYER_LIMIT\",\"message\":\"storedBytes: "
        ));
        assert!(
            text.len() == length && text.contains("536870913 bytes"),
            "{text}"
        );
        // The refusal is said once. After it the next file is read as any other.
        assert!(ask(EXAMPLE).starts_with("{\"sound\":true,"));
    }

    /// `open_within` with memory up to `most` bytes: its answer as JSON, and what it asked for.
    fn within(file: &[u8], steps: &[u64], most: u64) -> (String, Vec<u64>) {
        let asked = RefCell::new(Vec::new());
        let have = |bytes| {
            asked.borrow_mut().push(bytes);
            bytes <= most
        };
        let answer = json::answer(&open_within(file, steps, have));
        (answer, asked.into_inner())
    }

    #[test]
    fn a_song_is_read_in_steps_and_the_answer_is_the_reader_s() {
        let whole = json::answer(&open_song(EXAMPLE));
        let hour = 4 * Limits::default().decoded_frames + BESIDE;
        // A short song asks for the memory of a short song, and no more.
        assert_eq!(
            within(EXAMPLE, &[SHORT, u64::MAX], u64::MAX),
            (whole.clone(), vec![4 * SHORT + BESIDE])
        );
        // One that is over the first step is read again with the next.
        assert_eq!(
            within(EXAMPLE, &[1, u64::MAX], u64::MAX),
            (whole.clone(), vec![4 + BESIDE, hour])
        );
        // The example is 770,880 frames of sound: at that step it is whole, one frame below it is not.
        assert_eq!(
            within(EXAMPLE, &[770_879, 770_880, u64::MAX], u64::MAX)
                .1
                .len(),
            2
        );

        // Damage that lies behind the first step is still found, with its own code.
        let mut changed = EXAMPLE.to_vec();
        changed[EXAMPLE.len() / 2] ^= 1;
        let answer = json::answer(&open_song(&changed));
        assert!(answer.contains("\"CHUNK_HASH_MISMATCH\""));
        assert_eq!(within(&changed, &[1, u64::MAX], u64::MAX).0, answer);
    }

    #[test]
    fn a_song_that_needs_more_memory_than_there_is_is_too_large_for_the_page() {
        let over = "{\"sound\":false,\"code\":\"SONG_OVER_PLAYER_LIMIT\",\"message\":\"";
        // No memory at all: nothing is read.
        let (answer, asked) = within(EXAMPLE, &[SHORT, u64::MAX], 0);
        assert!(
            answer.starts_with(&format!("{over}this page did not get the memory")),
            "{answer}"
        );
        assert_eq!(asked.len(), 1);
        // Memory for the first step and not for the next: the reader's own words for the step it was over.
        let (answer, asked) = within(EXAMPLE, &[1, u64::MAX], 4 + BESIDE);
        assert!(
            answer.starts_with(&format!("{over}decodedFrames: ")),
            "{answer}"
        );
        assert_eq!(asked.len(), 2);
        // The same file with the memory is whole.
        assert!(
            within(EXAMPLE, &[1, u64::MAX], u64::MAX)
                .0
                .starts_with("{\"sound\":true,")
        );
    }

    #[test]
    #[ignore = "needs the conformance kit in SASPLAY_KIT"]
    fn every_song_of_the_kit_gives_the_reader_s_answer_through_the_page_s_calls() {
        let folder = std::env::var_os("SASPLAY_KIT")
            .expect("SASPLAY_KIT names the folder of the conformance kit");
        let (mut whole, mut refused) = (0, 0);
        for entry in std::fs::read_dir(folder).unwrap() {
            let path = entry.unwrap().path();
            if path
                .extension()
                .is_some_and(|extension| extension == "sasplay")
            {
                let file = std::fs::read(&path).unwrap();
                let answer = ask(&file);
                assert_eq!(
                    answer,
                    json::answer(&open_song(&file)),
                    "{}",
                    path.display()
                );
                match answer.starts_with("{\"sound\":true,") {
                    true => whole += 1,
                    false => refused += 1,
                }
                // Every sound the answer names can be drawn, and the one after the last cannot.
                let sounds = answer.matches("\"clip\":").count() as u32;
                assert!(
                    (0..sounds).all(|sound| !peaks(sound, 100).is_null())
                        && peaks(sounds, 100).is_null()
                );
            }
        }
        assert_eq!((whole, refused), (8, 44), "kit 3 has 52 songs");
    }
}
