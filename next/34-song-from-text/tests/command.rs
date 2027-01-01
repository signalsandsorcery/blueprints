//! The command line as a script uses it: what it writes and prints, and its exit status.

use std::path::PathBuf;
use std::process::{Command, Output};

const TUNE: &str = "tempo 200\ntrack drums kit\nscene A 1 bar\ndrums k s\nscene B 1 bar\ndrums k h k s\n\
                    order A B A\n";

/// An empty folder for this test alone.
fn folder(name: &str) -> PathBuf {
    let folder = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(format!("song-from-text-{name}"));
    let _ = std::fs::remove_dir_all(&folder);
    std::fs::create_dir_all(&folder).unwrap();
    folder
}

fn run(folder: &PathBuf, args: &[&str]) -> (i32, String, String) {
    let Output {
        status,
        stdout,
        stderr,
    } = Command::new(env!("CARGO_BIN_EXE_song-from-text"))
        .current_dir(folder)
        .args(args)
        .output()
        .unwrap();
    let text = |bytes: Vec<u8>| String::from_utf8(bytes).unwrap();
    (status.code().unwrap(), text(stdout), text(stderr))
}

/// The names in a folder.
fn names(folder: &PathBuf) -> Vec<String> {
    let entries = std::fs::read_dir(folder).unwrap();
    let mut names: Vec<String> = entries
        .map(|entry| entry.unwrap().file_name().into_string().unwrap())
        .collect();
    names.sort();
    names
}

#[test]
fn a_tune_becomes_a_song() {
    let folder = folder("becomes");
    std::fs::write(folder.join("My tune.txt"), TUNE).unwrap();
    let (status, out, errors) = run(&folder, &["My tune.txt", "-o", "My song.sasplay"]);
    assert_eq!((status, errors.as_str()), (0, ""));
    assert_eq!(out, "My song.sasplay: 0:04, A, B, A\n");
    assert_eq!(names(&folder), ["My song.sasplay", "My tune.txt"]);
    let song = std::fs::read(folder.join("My song.sasplay")).unwrap();
    assert_eq!(runepact_reader::open(&song).unwrap().id, "my-song");
}

#[test]
fn a_mistake_is_named_and_the_song_that_is_there_stays() {
    let folder = folder("mistake");
    std::fs::write(folder.join("t.txt"), TUNE.replace("k h k s", "k h q s")).unwrap();
    std::fs::write(folder.join("s.sasplay"), "the old song").unwrap();
    let wrong = "t.txt: line 6, column 11: expected a drum: ";
    for args in [
        &["t.txt", "-o", "s.sasplay"][..],
        &["t.txt", "--check"],
        &["t.txt", "--play"],
    ] {
        let (status, out, errors) = run(&folder, args);
        assert_eq!((status, out.as_str()), (1, ""), "{args:?}");
        assert!(errors.starts_with(wrong), "{args:?}: {errors}");
    }
    assert_eq!(names(&folder), ["s.sasplay", "t.txt"]);
    assert_eq!(
        std::fs::read(folder.join("s.sasplay")).unwrap(),
        b"the old song"
    );
}

#[test]
fn a_check_writes_nothing() {
    let folder = folder("check");
    std::fs::write(folder.join("t.txt"), TUNE).unwrap();
    let (status, out, _) = run(&folder, &["--check", "t.txt"]);
    assert_eq!((status, out.as_str()), (0, "t.txt: nothing is wrong\n"));
    assert_eq!(names(&folder), ["t.txt"]);
}

#[test]
fn what_cannot_be_read_written_or_understood_is_status_2() {
    let folder = folder("status");
    std::fs::write(folder.join("t.txt"), TUNE).unwrap();
    std::fs::write(folder.join("bytes.txt"), [0xff, 0xfe, 0x00]).unwrap();
    // A folder is in the way: the song cannot be put there, and nothing is left beside it.
    std::fs::create_dir(folder.join("way.sasplay")).unwrap();
    std::fs::write(folder.join("way.sasplay").join("x"), "").unwrap();
    std::fs::write(folder.join("long.txt"), " ".repeat((1 << 20) + 1)).unwrap();
    for (args, why) in [
        (&[][..], "which tune?"),
        (&["long.txt", "--check"], "long.txt has 1048577 bytes"),
        (&["gone.txt", "--check"], "could not read gone.txt"),
        (
            &["bytes.txt", "--check"],
            "bytes.txt is not a text in UTF-8",
        ),
        (
            &["t.txt", "-o", "way.sasplay"],
            "could not write way.sasplay",
        ),
        (&["t.txt", "-o", "no/way.sasplay"], "could not write no/way"),
        (&["t.txt"], "say -o <song.sasplay>, --play or --check"),
        (&["t.txt", "-o"], "-o needs a file name"),
        (&["t.txt", "t.txt", "--check"], "one tune at a time"),
        (&["t.txt", "--check", "--play"], "--check writes and plays"),
        (&["t.txt", "--chek"], "unknown argument --chek"),
    ] {
        let (status, out, errors) = run(&folder, args);
        assert_eq!((status, out.as_str()), (2, ""), "{args:?}");
        assert!(errors.starts_with(why), "{args:?}: {errors}");
    }
    assert_eq!(
        names(&folder),
        ["bytes.txt", "long.txt", "t.txt", "way.sasplay"]
    );
    let (status, out, _) = run(&folder, &["--help"]);
    assert!(status == 0 && out.contains("EXIT STATUS"));
}
