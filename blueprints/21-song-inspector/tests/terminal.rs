//! The command line as a script uses it: what it prints, and its exit status.

use std::process::{Command, Output};

use song_inspector::selftest::EXAMPLE;
use song_inspector::{Limits, json, open, open_with};

fn run(args: &[&str]) -> (i32, String, String) {
    let program = env!("CARGO_BIN_EXE_song-inspector");
    let Output {
        status,
        stdout,
        stderr,
    } = Command::new(program).args(args).output().unwrap();
    let text = |bytes: Vec<u8>| String::from_utf8(bytes).unwrap();
    (status.code().unwrap(), text(stdout), text(stderr))
}

/// A file for this test alone, and its path.
fn file(name: &str, bytes: &[u8]) -> String {
    let path = std::path::Path::new(env!("CARGO_TARGET_TMPDIR")).join(name);
    std::fs::write(&path, bytes).unwrap();
    path.to_str().unwrap().to_owned()
}

#[test]
fn a_whole_song_is_listed_and_the_status_is_0() {
    let path = file("whole.sasplay", EXAMPLE);
    let (status, out, errors) = run(&[&path]);
    assert_eq!((status, errors.as_str()), (0, ""));
    assert!(out.starts_with(&format!("{path}: a whole song\n")), "{out}");
    for line in [
        "length    0:16.2 when it plays by itself",
        "order     Loop A, Loop B",
        "stay      a listener can stay in Loop A from 0:02.0 to 0:04.0",
        "Loop A  0:08.0   120 bpm    -12.0 dB   -15.1 dB",
        "silence to Loop A  10 ms    -12.8 dB   heard",
        "silence to Loop B  10 ms    -12.6 dB\n",
    ] {
        assert!(out.contains(line), "no line {line:?} in\n{out}");
    }

    // For a program: the same text as the page gets, and one line.
    let (status, out, errors) = run(&["--json", &path]);
    assert_eq!((status, errors.as_str()), (0, ""));
    assert_eq!(out, format!("{}\n", json::answer(&open(EXAMPLE))));
    assert!(out.starts_with("{\"sound\":true,\"format\":3,"));
}

#[test]
fn a_refused_song_is_named_with_its_code_and_the_status_is_1() {
    let mut changed = EXAMPLE.to_vec();
    changed[EXAMPLE.len() / 2] ^= 1;
    let path = file("changed.sasplay", &changed);
    let (status, out, errors) = run(&[&path]);
    assert_eq!((status, errors.as_str()), (1, ""));
    assert!(
        out.starts_with(&format!("{path} will not play: CHUNK_HASH_MISMATCH\n")),
        "{out}"
    );

    let (status, out, _) = run(&[&path, "--json"]);
    assert_eq!(status, 1);
    assert!(
        out.starts_with("{\"sound\":false,\"code\":\"CHUNK_HASH_MISMATCH\",\"message\":\""),
        "{out}"
    );

    let (status, out, _) = run(&[&file("empty.sasplay", &[])]);
    assert!(
        status == 1 && out.contains("will not play: ARCHIVE_MALFORMED"),
        "{out}"
    );
}

/// By its size alone, and with the reader's own code and words.
#[test]
fn a_song_over_the_limit_is_refused_as_the_reader_would() {
    let path = file("large.sasplay", &[]);
    let large = std::fs::File::options().write(true).open(&path).unwrap();
    large.set_len(Limits::default().stored_bytes + 1).unwrap();
    let (status, out, errors) = run(&["--json", &path]);
    std::fs::remove_file(&path).unwrap();
    assert_eq!((status, errors.as_str()), (1, ""));
    let tiny = Limits {
        stored_bytes: 1,
        ..Limits::default()
    };
    let own = json::answer(&open_with(EXAMPLE, &tiny))
        .replace(&format!("is {} bytes", EXAMPLE.len()), "is 536870913 bytes")
        .replace("up to 1\"", "up to 536870912\"");
    assert_eq!(out.trim_end(), own);
}

#[test]
fn what_is_no_song_at_all_is_status_2_and_prints_nothing() {
    let path = file("other.sasplay", EXAMPLE);
    let missing = file("gone.sasplay", &[]);
    std::fs::remove_file(&missing).unwrap();
    let cases = [
        (vec![], "which song?"),
        (vec![missing.as_str()], "could not read"),
        (vec![&path, &path], "one song at a time"),
        (vec![&path, "--jsn"], "unknown argument --jsn"),
    ];
    for (args, why) in cases {
        let (status, out, errors) = run(&args);
        assert_eq!((status, out.as_str()), (2, ""), "{args:?}");
        assert!(errors.contains(why), "{args:?}: {errors}");
    }
    // A name that is no text, as old discs have them, is a name.
    #[cfg(unix)]
    let odd: std::ffi::OsString = std::os::unix::ffi::OsStringExt::from_vec(vec![b'a', 0xff]);
    #[cfg(windows)]
    let odd: std::ffi::OsString =
        std::os::windows::ffi::OsStringExt::from_wide(&[u16::from(b'a'), 0xd800]);
    let program = env!("CARGO_BIN_EXE_song-inspector");
    let output = Command::new(program).arg(odd).output().unwrap();
    let errors = String::from_utf8(output.stderr).unwrap();
    assert_eq!(output.status.code(), Some(2), "{errors}");
    assert!(errors.contains("could not read a\u{fffd}"), "{errors}");

    let (status, out, _) = run(&["--help"]);
    assert!(status == 0 && out.contains("EXIT STATUS"));
}
