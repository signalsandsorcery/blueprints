//! Runepact's conformance kit through the command line: each of its songs is whole or refused as the kit says.
//!
//! The kit is generated and not stored. Make it as `conformance/README.md` in the `runepact-contract` repository
//! says, then run `SASPLAY_KIT=<kit folder> cargo test --release -p song-inspector -- --include-ignored`.
//!
//! The test is marked ignored because the kit has to be made first. Run without it, it fails: it never passes by
//! doing nothing.

use std::path::PathBuf;
use std::process::Command;

use song_inspector::{json, open};

/// The kit's folder, and for each of its songs the file and what a reader must give: `play`, or a code.
fn kit() -> (PathBuf, Vec<(String, String)>) {
    let folder = std::env::var_os("SASPLAY_KIT");
    let folder =
        PathBuf::from(folder.expect("SASPLAY_KIT names the folder of the conformance kit"));
    let list = std::fs::read_to_string(folder.join("expected.json")).unwrap();
    // The list is written one field to a line, sorted: a song's `expect` stands right before its `file`.
    let (_, songs) = list
        .split_once("\n \"songs\": [\n")
        .expect("the kit's list has songs");
    let value = |line: &str, field: &str| {
        let rest = line.trim().strip_prefix(&format!("\"{field}\": \""))?;
        Some(rest.strip_suffix("\",")?.to_owned())
    };
    let lines: Vec<&str> = songs.lines().collect();
    let pairs = lines.windows(2);
    let songs = pairs.filter_map(|pair| Some((value(pair[1], "file")?, value(pair[0], "expect")?)));
    (folder, songs.collect())
}

#[test]
#[ignore = "needs the conformance kit in SASPLAY_KIT"]
fn every_song_of_the_kit_is_whole_or_refused_as_it_says() {
    let (folder, songs) = kit();
    let (mut whole, mut refused) = (0, 0);
    for (file, expect) in &songs {
        let path = folder.join(file);
        let run = |json: bool| {
            let mut command = Command::new(env!("CARGO_BIN_EXE_song-inspector"));
            let output = command
                .arg(&path)
                .args(json.then_some("--json"))
                .output()
                .unwrap();
            (
                output.status.code().unwrap(),
                String::from_utf8(output.stdout).unwrap(),
            )
        };
        let (status, lines) = run(false);
        let (json_status, text) = run(true);
        let opened = open(&std::fs::read(&path).unwrap());
        assert_eq!(text, format!("{}\n", json::answer(&opened)), "{file}");
        match expect.as_str() {
            "play" => {
                whole += 1;
                assert_eq!((status, json_status), (0, 0), "{file}: {lines}");
                assert!(
                    lines.contains(": a whole song\n") && text.starts_with("{\"sound\":true,"),
                    "{file}: {lines}"
                );
                // Every sound has a length and a level that is a number.
                assert!(
                    !text.contains("NaN") && !text.contains("inf"),
                    "{file}: {text}"
                );
            }
            code => {
                refused += 1;
                assert_eq!((status, json_status), (1, 1), "{file}: {lines}");
                assert!(
                    lines.contains(&format!(" will not play: {code}\n")),
                    "{file}: {lines}"
                );
                assert!(
                    text.starts_with(&format!("{{\"sound\":false,\"code\":\"{code}\",")),
                    "{file}: {text}"
                );
            }
        }
    }
    assert_eq!((whole, refused), (8, 44), "kit 3 has 52 songs");
}
