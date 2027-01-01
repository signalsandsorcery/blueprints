//! Headless audio checks for the blueprints' self-tests.
//!
//! A blueprint's `--self-test` renders audio with no device and no speakers, then proves what it rendered. The
//! checks here are plain functions over `f32` slices. Each returns `Ok` with what it measured or `Err` with what went
//! wrong, and a [`Report`] collects them, prints them and gives the process its exit code.
//!
//! The strongest check is the **null test** ([`check_null`]): build the expected signal by the simplest means
//! possible, subtract it from what the app rendered, and measure what is left. A hit one frame late, a wrong gain or
//! a click all leave a residual tens of decibels above rounding noise.

#![forbid(unsafe_code)]

pub mod docs;
#[cfg(feature = "made-up-input")]
pub mod made_up_input;

use std::fmt::{Debug, Display};
use std::fs::{self, File};
use std::io;
use std::ops::Range;
use std::path::{Path, PathBuf};

/// What the program was started with, without its own name.
///
/// Rust's own `std::env::args` ends the program with a crash when one of them is not text, and a file's name need not be:
/// old discs and archives have such names. This says which one it is instead.
pub fn args() -> Result<std::vec::IntoIter<String>, String> {
    readable(std::env::args_os().skip(1))
}

fn readable(
    args: impl Iterator<Item = std::ffi::OsString>,
) -> Result<std::vec::IntoIter<String>, String> {
    let read = |arg: std::ffi::OsString| {
        arg.into_string().map_err(|arg| {
            let shown = arg.to_string_lossy();
            format!("{shown}: this name has characters that cannot be read. Rename the file, and try again")
        })
    };
    let args: Vec<String> = args.map(read).collect::<Result<_, _>>()?;
    Ok(args.into_iter())
}

/// Whether a program may write a file of this name, as far as can be seen now. Ask it where there is something to lose, before
/// a recording for example. It holds nothing: [`save`] is what keeps a file from being written over.
pub fn may_write(path: impl AsRef<Path>, replace: bool) -> Result<(), String> {
    let path = path.as_ref();
    if !path.is_dir() && (replace || path.symlink_metadata().is_err()) {
        return Ok(());
    }
    Err(exists(path))
}

fn exists(path: &Path) -> String {
    if path.is_dir() {
        return format!("could not write {}: it is a folder", path.display());
    }
    format!("{} exists; --replace writes over it", path.display())
}

fn failed(path: &Path, why: &dyn Display) -> String {
    format!("could not write {}: {why}", path.display())
}

/// Why the system made no file. What is there says more than the error: with a folder of that name in the way Unix says that
/// the name is taken, and Windows that access is denied.
fn not_made(path: &Path, replace: bool, error: &io::Error) -> String {
    if !replace && path.symlink_metadata().is_ok() {
        return exists(path);
    }
    failed(path, error)
}

/// Windows lets nobody take the place of a file that another program has open: a player, or a virus scanner for a moment.
/// Here the folder can be written and the file is not write-protected, so that is what a refusal means.
fn is_open_elsewhere(error: &io::Error) -> bool {
    cfg!(windows) && matches!(error.raw_os_error(), Some(5 | 32))
}

/// Gives `new` the name of `place`. A program that has the old file open only for a moment is waited for, about a second.
fn take_place(new: &Path, place: &Path) -> io::Result<()> {
    let mut waits = [50, 100, 200, 300, 400].into_iter();
    loop {
        match fs::rename(new, place) {
            Err(error) if is_open_elsewhere(&error) => match waits.next() {
                Some(ms) => std::thread::sleep(std::time::Duration::from_millis(ms)),
                None => return Err(error),
            },
            done => return done,
        }
    }
}

/// Writes a file, and never over one that is there unless `replace` says so: a name typed twice must not cost a song.
///
/// It does not look first and write then: the system itself makes the file or refuses, so that another program cannot come in
/// between. `write` gets the open file. If it fails, nothing is left of the new file, and one that was there is as it was: its place
/// is taken only when the new one is whole.
pub fn save<E: Display>(
    path: impl AsRef<Path>,
    replace: bool,
    write: impl FnOnce(&mut File) -> Result<(), E>,
) -> Result<(), String> {
    let path = path.as_ref();
    let failed = |why: &dyn Display| failed(path, why);
    // Where a link leads, so that the link stays one.
    let place = fs::canonicalize(path).unwrap_or_else(|_| path.into());
    let (file, new): (io::Result<File>, Option<PathBuf>) = match place.metadata() {
        _ if !replace => (File::create_new(path), Some(path.into())),
        Ok(there) if there.is_dir() => return Err(exists(path)),
        Ok(there) if there.permissions().readonly() => {
            return Err(failed(&"it is write-protected"));
        }
        Ok(there) if there.is_file() => {
            let mut beside = place.clone().into_os_string();
            beside.push(format!(".part-{}", std::process::id()));
            (File::create_new(&beside), Some(beside.into()))
        }
        // A device: there is nothing in it to lose.
        Ok(_) => (File::options().write(true).open(&place), None),
        Err(_) => (File::create_new(&place), Some(place.clone())),
    };
    let mut file = file.map_err(|e| not_made(path, replace, &e))?;
    let written = write(&mut file).map_err(|e| failed(&e));
    drop(file);
    let Some(new) = new else { return written };
    written
        .and_then(|()| match replace && new != place {
            true => take_place(&new, &place).map_err(|e| match is_open_elsewhere(&e) {
                true => {
                    failed(&"it is open in another program. Close it there, or take another name")
                }
                false => failed(&e),
            }),
            false => Ok(()),
        })
        .inspect_err(|_| {
            let _ = fs::remove_file(&new);
        })
}

/// What a check measured, or what went wrong.
pub type Outcome = Result<String, String>;

/// The checks of one self-test run.
#[derive(Debug, Default)]
pub struct Report {
    lines: Vec<(String, Outcome)>,
}

impl Report {
    /// An empty report.
    pub fn new() -> Report {
        Report::default()
    }

    /// Record one check under `name`.
    pub fn check(&mut self, name: impl Into<String>, outcome: Outcome) {
        self.lines.push((name.into(), outcome));
    }

    /// Record a note that is neither a pass nor a failure (a measurement, a skipped step and why).
    pub fn note(&mut self, name: impl Into<String>, text: impl Into<String>) {
        self.lines.push((name.into(), Ok(text.into())));
    }

    /// Whether every check passed.
    pub fn passed(&self) -> bool {
        self.lines.iter().all(|(_, o)| o.is_ok())
    }

    /// How many checks failed.
    pub fn failures(&self) -> usize {
        self.lines.iter().filter(|(_, o)| o.is_err()).count()
    }

    /// The report as text, one line per check, then one summary line.
    pub fn render(&self) -> String {
        let mut text = String::new();
        for (name, outcome) in &self.lines {
            let (mark, detail) = match outcome {
                Ok(d) => ("PASS", d),
                Err(d) => ("FAIL", d),
            };
            text.push_str(&format!("{mark}  {name}: {detail}\n"));
        }
        let total = self.lines.len();
        let failed = self.failures();
        text.push_str(&format!(
            "{}: {} of {total} checks passed\n",
            if failed == 0 {
                "SELF-TEST PASSED"
            } else {
                "SELF-TEST FAILED"
            },
            total - failed
        ));
        text
    }

    /// The process exit code: 0 when every check passed, 1 otherwise.
    pub fn exit_code(&self) -> i32 {
        i32::from(!self.passed())
    }
}

/// The largest magnitude in `x`. NaN counts as infinite, so a NaN never passes a ceiling.
pub fn peak(x: &[f32]) -> f32 {
    x.iter().fold(0.0f32, |m, s| {
        if s.is_nan() {
            f32::INFINITY
        } else {
            m.max(s.abs())
        }
    })
}

/// The root mean square of `x`, 0 for an empty slice.
pub fn rms(x: &[f32]) -> f64 {
    if x.is_empty() {
        return 0.0;
    }
    let sum: f64 = x.iter().map(|s| f64::from(*s) * f64::from(*s)).sum();
    (sum / x.len() as f64).sqrt()
}

/// A ratio in decibels. A ratio of 0 is negative infinity.
pub fn db(ratio: f64) -> f64 {
    if ratio <= 0.0 {
        f64::NEG_INFINITY
    } else {
        20.0 * ratio.log10()
    }
}

/// A decibel value as a linear ratio.
pub fn from_db(decibels: f64) -> f64 {
    10f64.powf(decibels / 20.0)
}

/// `actual − reference`, sample by sample, over the shorter of the two.
pub fn residual(actual: &[f32], reference: &[f32]) -> Vec<f32> {
    actual.iter().zip(reference).map(|(a, r)| a - r).collect()
}

/// How far below the reference the residual lies, in decibels (RMS of `actual − reference` over RMS of
/// `reference`). Negative infinity when the two are equal sample for sample.
pub fn null_depth_db(actual: &[f32], reference: &[f32]) -> f64 {
    let left = rms(&residual(actual, reference));
    let whole = rms(reference);
    if left == 0.0 {
        f64::NEG_INFINITY
    } else if whole == 0.0 {
        f64::INFINITY
    } else {
        db(left / whole)
    }
}

/// A deliberate break: the same check on something made wrong on purpose. It passes if the check finds the fault, so a
/// check that has stopped looking is seen.
pub fn check_noticed(check: Outcome) -> Outcome {
    match check {
        Ok(text) => Err(format!("not noticed: {text}")),
        Err(text) => Ok(text),
    }
}

/// The null test: `actual` equals `reference` to within `limit_db` (a negative number such as −90).
///
/// On failure it names the first frame whose difference is above the limit, which is usually where the bug is.
pub fn check_null(actual: &[f32], reference: &[f32], limit_db: f64) -> Outcome {
    if actual.len() != reference.len() {
        return Err(format!(
            "{} frames rendered, {} expected",
            actual.len(),
            reference.len()
        ));
    }
    if peak(reference) == 0.0 {
        return Err("the reference is silent: the check would prove nothing".into());
    }
    let depth = null_depth_db(actual, reference);
    if depth <= limit_db {
        return Ok(format!(
            "residual {} below the reference (limit {limit_db:.0} dB)",
            show_db(depth)
        ));
    }
    let tolerance = f64::from(peak(reference)) * from_db(limit_db);
    let first = actual
        .iter()
        .zip(reference)
        .position(|(a, r)| f64::from((a - r).abs()) > tolerance || a.is_nan());
    Err(match first {
        Some(i) => format!(
            "residual {} (limit {limit_db:.0} dB); first difference at frame {i}: rendered {}, expected {}",
            show_db(depth),
            actual[i],
            reference[i]
        ),
        None => format!("residual {} (limit {limit_db:.0} dB)", show_db(depth)),
    })
}

/// `a` and `b` are the same signal, sample for sample (`−0.0` equals `0.0`).
pub fn check_identical(a: &[f32], b: &[f32]) -> Outcome {
    if a.len() != b.len() {
        return Err(format!("{} frames against {}", a.len(), b.len()));
    }
    match a.iter().zip(b).position(|(x, y)| x != y) {
        None => Ok(format!("{} frames, identical", a.len())),
        Some(i) => Err(format!(
            "first difference at frame {i}: {} against {}",
            a[i], b[i]
        )),
    }
}

/// Every sample of `x` in `range` is exactly zero.
pub fn check_silent(x: &[f32], range: Range<usize>) -> Outcome {
    let Some(part) = x.get(range.clone()) else {
        return Err(format!(
            "frames {}..{} are outside the {} rendered",
            range.start,
            range.end,
            x.len()
        ));
    };
    match part.iter().position(|s| *s != 0.0) {
        None => Ok(format!("frames {}..{} are silent", range.start, range.end)),
        Some(i) => Err(format!(
            "frame {} is {}, expected silence",
            range.start + i,
            part[i]
        )),
    }
}

/// The first frame of `x` that is not exactly zero.
pub fn first_sound(x: &[f32]) -> Option<usize> {
    x.iter().position(|s| *s != 0.0)
}

/// No sample of `x` is above `ceiling` (linear), allowing one part in a million for rounding. NaN fails.
pub fn check_ceiling(x: &[f32], ceiling: f32) -> Outcome {
    let p = peak(x);
    if p <= ceiling * (1.0 + 1e-6) {
        Ok(format!(
            "peak {} against a ceiling of {}",
            show_db(db(f64::from(p))),
            show_db(db(f64::from(ceiling)))
        ))
    } else {
        Err(format!(
            "peak {p} ({}) is above the ceiling {ceiling} ({})",
            show_db(db(f64::from(p))),
            show_db(db(f64::from(ceiling)))
        ))
    }
}

/// The largest jump between neighbouring samples of `x`, and the frame it lands on.
pub fn largest_step(x: &[f32]) -> (f32, usize) {
    let mut best = (0.0f32, 0usize);
    for (i, pair) in x.windows(2).enumerate() {
        let step = (pair[1] - pair[0]).abs();
        if step > best.0 || step.is_nan() {
            best = (if step.is_nan() { f32::INFINITY } else { step }, i + 1);
        }
    }
    best
}

/// A click is a jump the material does not contain. This passes when `actual` has no jump that `reference` lacks:
/// the largest step of `actual − reference` is at most `limit` (linear).
///
/// A drum hit is itself a fast jump, so the check compares against the reference instead of looking for steepness.
pub fn check_no_clicks(actual: &[f32], reference: &[f32], limit: f32) -> Outcome {
    if actual.len() != reference.len() {
        return Err(format!(
            "{} frames rendered, {} expected",
            actual.len(),
            reference.len()
        ));
    }
    let (step, at) = largest_step(&residual(actual, reference));
    if step <= limit {
        Ok(format!(
            "largest jump the reference does not have: {step:e} (limit {limit:e})"
        ))
    } else {
        Err(format!(
            "a jump of {step:e} at frame {at} that the reference does not have (limit {limit:e})"
        ))
    }
}

/// Two lists are equal, item for item. On failure it shows the first place they differ.
pub fn check_same<T: PartialEq + Debug>(what: &str, actual: &[T], expected: &[T]) -> Outcome {
    if actual == expected {
        return Ok(format!("{} {what}, each where expected", actual.len()));
    }
    let first = actual
        .iter()
        .zip(expected)
        .position(|(a, e)| a != e)
        .unwrap_or_else(|| actual.len().min(expected.len()));
    Err(format!(
        "{} {what} against {} expected; first difference at index {first}: got {:?}, expected {:?}",
        actual.len(),
        expected.len(),
        actual.get(first),
        expected.get(first)
    ))
}

/// A count that must be zero (stolen voices, dropped events, late events).
pub fn check_zero(what: &str, count: u64) -> Outcome {
    if count == 0 {
        Ok(format!("no {what}"))
    } else {
        Err(format!("{count} {what}"))
    }
}

/// Split interleaved frames into one `Vec` per channel.
pub fn deinterleave(interleaved: &[f32], channels: usize) -> Vec<Vec<f32>> {
    let channels = channels.max(1);
    (0..channels)
        .map(|c| {
            interleaved
                .iter()
                .skip(c)
                .step_by(channels)
                .copied()
                .collect()
        })
        .collect()
}

fn show_db(value: f64) -> String {
    if value == f64::NEG_INFINITY {
        "-inf dB".into()
    } else if value == f64::INFINITY {
        "+inf dB".into()
    } else {
        format!("{value:.1} dB")
    }
}

/// Counts heap allocations between two points, through `runecraft-rt`'s guarded allocator.
///
/// The count only moves in a binary that installed the allocator:
///
/// ```ignore
/// #[global_allocator]
/// static GUARD: runecraft_rt::alloc_guard::GuardedAlloc = runecraft_rt::alloc_guard::GuardedAlloc;
/// ```
///
/// With it installed, an allocation or a free inside the audio callback also ends the process at once with a message
/// on stderr. So a self-test that finishes has already shown the callback allocated nothing; the count adds the
/// control side (compiling events, feeding the queue) over the window measured.
#[cfg(feature = "alloc-watch")]
#[derive(Clone, Copy, Debug)]
pub struct AllocWatch {
    start: u64,
}

#[cfg(feature = "alloc-watch")]
impl AllocWatch {
    /// Whether this binary installed the guarded allocator (found by allocating once and reading the count).
    pub fn installed() -> bool {
        let before = runecraft_rt::alloc_guard::allocation_count();
        let probe = std::hint::black_box(Box::new(0u8));
        let after = runecraft_rt::alloc_guard::allocation_count();
        drop(probe);
        after > before
    }

    /// Start counting from now.
    pub fn start() -> AllocWatch {
        AllocWatch {
            start: runecraft_rt::alloc_guard::allocation_count(),
        }
    }

    /// Allocations in the whole process since [`AllocWatch::start`].
    pub fn allocations(&self) -> u64 {
        runecraft_rt::alloc_guard::allocation_count().saturating_sub(self.start)
    }

    /// No allocation happened since [`AllocWatch::start`]. Fails when the allocator is not installed, because a
    /// count that cannot move proves nothing.
    pub fn check_none(&self) -> Outcome {
        let seen = self.allocations();
        if !AllocWatch::installed() {
            return Err(
                "the guarded allocator is not installed in this binary, so nothing was counted"
                    .into(),
            );
        }
        if seen == 0 {
            Ok("0 allocations in the window, on any thread".into())
        } else {
            Err(format!(
                "{seen} allocations in a window that must have none"
            ))
        }
    }
}

/// Runs `f` as the audio callback. With the guarded allocator installed, asking for memory in it or freeing any ends the
/// process at once. A count alone, as [`AllocWatch`] keeps it, does not see memory that is freed.
#[cfg(feature = "alloc-watch")]
pub fn as_callback<T>(f: impl FnOnce() -> T) -> T {
    runecraft_rt::alloc_guard::prime_thread();
    let _callback = runecraft_rt::alloc_guard::RealtimeScope::enter();
    f()
}

/// A number made from the samples' bits (64-bit FNV-1a), to compare one platform's render with another's.
pub fn fingerprint(samples: &[f32]) -> u64 {
    let mut hash = 0xcbf2_9ce4_8422_2325u64;
    for sample in samples {
        // −0.0 and 0.0 are the same sound.
        let bits = if *sample == 0.0 { 0 } else { sample.to_bits() };
        for byte in bits.to_le_bytes() {
            hash = (hash ^ u64::from(byte)).wrapping_mul(0x0000_0100_0000_01b3);
        }
    }
    hash
}

/// The samples are the very ones that every other platform renders.
pub fn check_fingerprint(samples: &[f32], expected: u64) -> Outcome {
    let found = fingerprint(samples);
    let text = format!("{found:016x} over {} frames", samples.len());
    if found == expected {
        Ok(text)
    } else {
        Err(format!("{text}, not {expected:016x}"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    fn tone(frames: usize) -> Vec<f32> {
        (0..frames).map(|i| (i as f32 * 0.05).sin() * 0.5).collect()
    }

    #[test]
    fn a_name_that_is_no_text_is_said_and_no_crash() {
        #[cfg(unix)]
        let odd = std::os::unix::ffi::OsStringExt::from_vec(vec![b'a', 0xff]);
        #[cfg(windows)]
        let odd = std::os::windows::ffi::OsStringExt::from_wide(&[u16::from(b'a'), 0xd800]);
        #[cfg(any(unix, windows))]
        {
            let error = readable(["--save".into(), odd].into_iter()).unwrap_err();
            assert!(error.starts_with("a\u{fffd}: this name has"), "{error}");
        }
        let good = readable(["--save".into(), "Übung 1.wav".into()].into_iter()).unwrap();
        assert_eq!(good.collect::<Vec<_>>(), ["--save", "Übung 1.wav"]);
    }

    #[cfg(windows)]
    #[test]
    fn a_file_that_another_program_has_open_is_waited_for_and_then_named() {
        use std::os::windows::fs::OpenOptionsExt;
        let path = std::env::temp_dir().join(format!("testkit-open-{}.txt", std::process::id()));
        fs::write(&path, "old").unwrap();
        // As a player has it: others may read and write, and may not take its place.
        let open = || {
            File::options()
                .read(true)
                .share_mode(3)
                .open(&path)
                .unwrap()
        };
        let put = || save(&path, true, |file| file.write_all(b"new"));
        let held = open();
        let said = put().unwrap_err();
        assert!(
            said.ends_with("it is open in another program. Close it there, or take another name"),
            "{said}"
        );
        assert_eq!(fs::read(&path).unwrap(), b"old");
        drop(held);
        let held = open();
        let player = std::thread::spawn(move || {
            std::thread::sleep(std::time::Duration::from_millis(300));
            drop(held);
        });
        put().unwrap();
        player.join().unwrap();
        assert_eq!(fs::read(&path).unwrap(), b"new");
        fs::remove_file(&path).unwrap();
    }

    #[test]
    fn a_file_is_replaced_only_when_asked_and_only_by_a_whole_one() {
        let folder = std::env::temp_dir().join(format!("testkit-save-{}", std::process::id()));
        fs::create_dir(&folder).unwrap();
        let song = folder.join("song.wav");
        let put = |words: &'static str, replace| {
            save(&song, replace, |file| file.write_all(words.as_bytes()))
        };
        let there = || fs::read_to_string(&song).unwrap();
        // A program that stops half way.
        let half = |replace| {
            save(&song, replace, |file| {
                file.write_all(b"ha").unwrap();
                Err("the disk is full")
            })
        };
        let error = half(false).unwrap_err();
        assert!(error.ends_with("song.wav: the disk is full"), "{error}");
        assert!(!song.exists());

        // The name is free when it is asked, and another program takes it before the file is written.
        assert_eq!(may_write(&song, false), Ok(()));
        fs::write(&song, "another's").unwrap();
        let error = put("mine", false).unwrap_err();
        assert!(error.ends_with("song.wav exists; --replace writes over it"));
        assert_eq!(there(), "another's");
        fs::remove_file(&song).unwrap();

        put("the first", false).unwrap();
        let error = put("the second", false).unwrap_err();
        assert!(error.ends_with("song.wav exists; --replace writes over it"));
        assert_eq!(may_write(&song, false), Err(error));
        assert_eq!(there(), "the first");
        half(true).unwrap_err();
        assert_eq!(there(), "the first");
        put("the second", true).unwrap();
        assert_eq!(there(), "the second");
        assert_eq!(may_write(folder.join("new.wav"), false), Ok(()));

        // Whatever the system calls it: what is in the way is named, and only then.
        for kind in [
            io::ErrorKind::AlreadyExists,
            io::ErrorKind::PermissionDenied,
        ] {
            let said = |path: &Path, replace| not_made(path, replace, &kind.into());
            assert!(said(&folder, false).ends_with(": it is a folder"));
            assert!(said(&song, false).ends_with("song.wav exists; --replace writes over it"));
            for (path, replace) in [(&song, true), (&folder.join("free.wav"), false)] {
                assert_eq!(said(path, replace), failed(path, &io::Error::from(kind)));
            }
        }

        // A folder is not written over, whatever is said.
        let inner = folder.join("songs");
        fs::create_dir(&inner).unwrap();
        for replace in [false, true] {
            let error = save(&inner, replace, |file| file.write_all(b"x")).unwrap_err();
            assert!(error.ends_with("songs: it is a folder"), "{error}");
            assert_eq!(may_write(&inner, replace), Err(error));
        }
        fs::remove_dir(&inner).unwrap();

        #[cfg(unix)]
        {
            // A link that leads nowhere is a name that is taken, and one that leads to a song stays a link.
            let link = folder.join("link.wav");
            std::os::unix::fs::symlink("nowhere.wav", &link).unwrap();
            assert!(may_write(&link, false).is_err());
            fs::remove_file(&link).unwrap();
            std::os::unix::fs::symlink("song.wav", &link).unwrap();
            save(&link, true, |file| file.write_all(b"the third")).unwrap();
            assert!(link.is_symlink());
            assert_eq!(there(), "the third");
            fs::remove_file(&link).unwrap();
        }
        // One that is write-protected is there like any other, and stays with --replace too.
        let mut protected = fs::metadata(&song).unwrap().permissions();
        let before = protected.clone();
        protected.set_readonly(true);
        fs::set_permissions(&song, protected).unwrap();
        let error = put("the fourth", false).unwrap_err();
        assert!(
            error.ends_with("song.wav exists; --replace writes over it"),
            "{error}"
        );
        let error = put("the fourth", true).unwrap_err();
        assert!(
            error.ends_with("song.wav: it is write-protected"),
            "{error}"
        );
        fs::set_permissions(&song, before).unwrap();
        assert_ne!(there(), "the fourth");
        assert_eq!(fs::read_dir(&folder).unwrap().count(), 1, "nothing is left");
        fs::remove_dir_all(&folder).unwrap();
    }

    #[test]
    fn a_fingerprint_ignores_the_sign_of_zero_and_nothing_else() {
        let expected = fingerprint(&[0.0, 0.5]);
        assert!(check_fingerprint(&[-0.0, 0.5], expected).is_ok());
        assert!(check_fingerprint(&[0.0, 0.500_000_06], expected).is_err());
    }

    #[test]
    fn a_signal_nulls_against_itself() {
        let x = tone(1000);
        assert_eq!(null_depth_db(&x, &x), f64::NEG_INFINITY);
        assert!(check_null(&x, &x, -90.0).is_ok());
        assert!(check_identical(&x, &x).is_ok());
    }

    #[test]
    fn a_one_frame_shift_fails_the_null_test_and_names_a_frame() {
        let x = tone(1000);
        let mut late = vec![0.0];
        late.extend_from_slice(&x[..999]);
        let failed = check_null(&late, &x, -90.0).unwrap_err();
        assert!(failed.contains("first difference at frame"), "{failed}");
    }

    #[test]
    fn a_silent_reference_proves_nothing() {
        let zeros = vec![0.0; 100];
        assert!(check_null(&zeros, &zeros, -90.0).is_err());
    }

    #[test]
    fn a_cut_is_a_click_and_a_copy_is_not() {
        let x = tone(1000);
        assert!(check_no_clicks(&x, &x, 1e-6).is_ok());
        let mut cut = x.clone();
        cut[500..].fill(0.0);
        let failed = check_no_clicks(&cut, &x, 1e-6).unwrap_err();
        assert!(failed.contains("frame 500"), "{failed}");
    }

    #[test]
    fn silence_and_ceiling() {
        let mut x = vec![0.0; 100];
        x[40] = 0.25;
        assert!(check_silent(&x, 0..40).is_ok());
        assert!(check_silent(&x, 0..41).unwrap_err().contains("frame 40"));
        assert!(check_silent(&x, 0..101).is_err());
        assert_eq!(first_sound(&x), Some(40));
        assert!(check_ceiling(&x, 0.25).is_ok());
        assert!(check_ceiling(&x, 0.2).is_err());
        x[41] = f32::NAN;
        assert!(check_ceiling(&x, 1.0).is_err(), "NaN never passes");
    }

    #[test]
    fn lists_are_compared_item_for_item() {
        assert!(check_same("hits", &[1, 2, 3], &[1, 2, 3]).is_ok());
        let failed = check_same("hits", &[1, 9, 3], &[1, 2, 3]).unwrap_err();
        assert!(failed.contains("index 1"), "{failed}");
        let short = check_same("hits", &[1, 2], &[1, 2, 3]).unwrap_err();
        assert!(short.contains("index 2"), "{short}");
    }

    #[test]
    fn channels_come_apart_in_order() {
        let both = deinterleave(&[1.0, -1.0, 2.0, -2.0], 2);
        assert_eq!(both, vec![vec![1.0, 2.0], vec![-1.0, -2.0]]);
    }

    #[test]
    fn a_report_fails_when_one_check_fails() {
        let mut r = Report::new();
        r.check("one", Ok("fine".into()));
        assert_eq!(r.exit_code(), 0);
        r.check("two", Err("broken".into()));
        assert_eq!((r.failures(), r.exit_code()), (1, 1));
        assert!(
            r.render()
                .contains("SELF-TEST FAILED: 1 of 2 checks passed")
        );
    }

    #[test]
    fn decibels_round_trip() {
        assert!((db(from_db(-6.0)) + 6.0).abs() < 1e-9);
        assert_eq!(db(0.0), f64::NEG_INFINITY);
    }
}
