//! Headless audio checks for the blueprints' self-tests.
//!
//! A blueprint's `--self-test` renders audio with no device and no speakers, then proves what it rendered. The
//! checks over sound are those of `signals-and-sorcery`, feature `testkit`, and are here under their own names. What is
//! added here is for the blueprints alone: writing files, counting allocations, and checking documents.

#![forbid(unsafe_code)]

pub mod docs;
#[cfg(feature = "made-up-input")]
pub mod made_up_input;

use std::fmt::Display;
use std::fs::{self, File};
use std::io;
use std::path::{Path, PathBuf};

pub use signals_and_sorcery::testkit::*;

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

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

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
}
