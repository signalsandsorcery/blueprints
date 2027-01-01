//! The song inspector's command line: what a `.sasplay` song holds, or why it will not play.

#![forbid(unsafe_code)]

use std::ffi::OsString;

use song_inspector::{Code, Limits, Refusal, json, open, report, selftest};

const HELP: &str = "\
song-inspector: blueprint 21, the song inspector

USAGE
  song-inspector <song.sasplay>           its scenes, transitions, lengths and levels, or why it will not play
  song-inspector <song.sasplay> --json    the same as one JSON text, for another program
  song-inspector --self-test              run the checks; exit 0 if all pass

EXIT STATUS
  0  the song is whole
  1  the song is refused
  2  the file could not be read, or the command was not understood

The same in a page: cargo run --release -p song-inspector-web
";

fn run(args: impl Iterator<Item = OsString>) -> Result<i32, String> {
    let (mut path, mut as_json) = (None, false);
    for arg in args {
        // A file's name need not be text that can be read.
        match arg.to_string_lossy().as_ref() {
            "-h" | "--help" => {
                print!("{HELP}");
                return Ok(0);
            }
            "--self-test" => {
                let report = selftest::run();
                print!("{}", report.render());
                return Ok(report.exit_code());
            }
            "--json" => as_json = true,
            other if other.starts_with('-') => return Err(format!("unknown argument {other}")),
            _ if path.is_some() => return Err("one song at a time".into()),
            _ => path = Some(arg),
        }
    }
    let path = path.ok_or("which song? song-inspector <song.sasplay>, or --help")?;
    let name = path.to_string_lossy();
    let problem = |e: std::io::Error| format!("could not read {name}: {e}");
    // Before it is read: no memory is taken for a song that is refused anyway.
    let (size, most) = (
        std::fs::metadata(&path).map_err(problem)?.len(),
        Limits::default().stored_bytes,
    );
    let opened = if size > most {
        let message =
            format!("storedBytes: the song is {size} bytes; this player opens up to {most}");
        let code = Some(Code::SongOverPlayerLimit);
        Err(Refusal { code, message })
    } else {
        let bytes = std::fs::read(&path).map_err(problem)?;
        open(&bytes)
    };
    match as_json {
        true => println!("{}", json::answer(&opened)),
        false => print!("{}", report::text(&name, &opened)),
    }
    Ok(i32::from(opened.is_err()))
}

fn main() {
    std::process::exit(run(std::env::args_os().skip(1)).unwrap_or_else(|error| {
        eprintln!("{error}");
        2
    }));
}
