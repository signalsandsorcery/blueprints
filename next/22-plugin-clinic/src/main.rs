//! The plug-in clinic's command line: examine every plug-in in the folders you name, one line each.
#![forbid(unsafe_code)]

use std::io::{BufRead, Write};
use std::path::{Path, PathBuf};

use plugin_clinic::exam::{self, Exam};
use plugin_clinic::{files, selftest};
use plugin_host::selftest::Lab;
use plugin_host::stand_in;

const HELP: &str = "\
plugin-clinic: blueprint 22, how are your plug-ins?

USAGE
  plugin-clinic <folder or plug-in> [more]     examine every VST3 plug-in in them
  plugin-clinic --self-test                    run the checks, with no plug-in and no sound card

OPTIONS
  --host <program>     Summoner's host program (otherwise `summoner-host` beside this program)
  --report <file>      write the report to a new file too
  --plug-ins <folder>  for --self-test: check Summoner's lab plug-ins too (needs --host)

It never looks into a folder that you did not name. Nothing leaves this computer.
";

/// What every report ends with.
const ABOUT: &str =
    "A verdict is about this computer and this version of the plug-in, on one short phrase.";

#[derive(Default)]
struct Args {
    self_test: bool,
    help: bool,
    places: Vec<PathBuf>,
    host: Option<PathBuf>,
    report: Option<PathBuf>,
    plug_ins: Option<PathBuf>,
}

fn parse_args(mut args: impl Iterator<Item = String>) -> Result<Args, String> {
    let mut out = Args::default();
    while let Some(arg) = args.next() {
        let mut path = || {
            let value = args.next().ok_or_else(|| format!("{arg} needs a value"))?;
            whole(Path::new(&value)).map(Some)
        };
        match arg.as_str() {
            "--self-test" => out.self_test = true,
            "--help" | "-h" => out.help = true,
            "--host" => out.host = path()?,
            "--report" => out.report = path()?,
            "--plug-ins" => out.plug_ins = path()?,
            other if other.starts_with('-') => {
                return Err(format!("unknown option {other}; try --help"));
            }
            _ => out.places.push(whole(Path::new(&arg))?),
        }
    }
    Ok(out)
}

/// The path from the drive's root on: the plug-in's program has another working folder.
fn whole(path: &Path) -> Result<PathBuf, String> {
    std::path::absolute(path).map_err(|e| format!("{}: {e}", path.display()))
}

/// A program that is delivered beside this one.
fn beside(name: &str) -> PathBuf {
    let file = format!("{name}{}", std::env::consts::EXE_SUFFIX);
    std::env::current_exe()
        .map(|me| me.with_file_name(&file))
        .unwrap_or_else(|_| file.into())
}

fn main() {
    stand_in::be_it_if_asked();
    let code = match blueprint_testkit::args().and_then(parse_args) {
        Ok(args) if args.help => {
            print!("{HELP}");
            Ok(0)
        }
        Ok(args) if args.self_test => self_test(args),
        Ok(args) => examine(args),
        Err(error) => Err(error),
    };
    std::process::exit(code.unwrap_or_else(|error| {
        eprintln!("{error}");
        2
    }));
}

fn self_test(args: Args) -> Result<i32, String> {
    let lab = match (args.host, args.plug_ins) {
        (Some(host), Some(plug_ins)) => Some(Lab { host, plug_ins }),
        (None, None) => None,
        _ => return Err("--plug-ins and --host go together".into()),
    };
    let me = std::env::current_exe().map_err(|e| format!("Where is this program? {e}"))?;
    let report = selftest::run(&me, lab.as_ref());
    print!("{}", report.render());
    Ok(report.exit_code())
}

/// Asks for a folder. This program never chooses one by itself.
fn ask() -> Result<PathBuf, String> {
    print!("Which folder shall I look into? ");
    let _ = std::io::stdout().flush();
    let mut line = String::new();
    let _ = std::io::stdin().lock().read_line(&mut line);
    match line.trim() {
        "" => Err("No folder, so nothing was examined.".into()),
        path => whole(Path::new(path)),
    }
}

/// 0: all good. 1: at least one is not. 2: nothing could be examined.
fn examine(args: Args) -> Result<i32, String> {
    let host = args.host.unwrap_or_else(|| beside("summoner-host"));
    if !host.is_file() {
        return Err(format!(
            "Summoner's host program is not at {}. The README of blueprint 09 says how to build it; name it with --host.",
            host.display()
        ));
    }
    let places = if args.places.is_empty() {
        vec![ask()?]
    } else {
        args.places
    };
    let mut out = Out {
        text: String::new(),
    };
    let mut all = Vec::new();
    for place in &places {
        let (plug_ins, unread) = files::plug_ins(place);
        out.line(&format!(
            "{}: {} plug-in files",
            place.display(),
            plug_ins.len()
        ));
        for path in unread {
            out.line(&format!("not read {path}"));
        }
        for path in &plug_ins {
            for exam in exam::file(&host, path) {
                out.line(&exam.to_string());
                all.push(exam);
            }
        }
    }
    out.line(&counts(&all));
    out.line(ABOUT);
    if let Some(path) = args.report {
        let written = std::fs::File::create_new(&path)
            .and_then(|mut file| file.write_all(out.text.as_bytes()));
        written.map_err(|e| format!("{} cannot be written: {e}", path.display()))?;
        println!("The report is in {}.", path.display());
    }
    let good = |e: &Exam| e.verdict == exam::Verdict::Good;
    Ok(if all.is_empty() {
        2
    } else {
        i32::from(!all.iter().all(good))
    })
}

/// Everything said, on the terminal at once and in the report at the end.
struct Out {
    text: String,
}

impl Out {
    fn line(&mut self, line: &str) {
        println!("{line}");
        self.text.push_str(line);
        self.text.push('\n');
    }
}

/// `5 plug-ins: 3 good, 1 silent, 1 crashed.`
fn counts(all: &[Exam]) -> String {
    let mut words: Vec<(&str, usize)> = Vec::new();
    for exam in all {
        let word = exam.verdict.word();
        match words.iter_mut().find(|(w, _)| *w == word) {
            Some((_, n)) => *n += 1,
            None => words.push((word, 1)),
        }
    }
    let each: Vec<String> = words.iter().map(|(w, n)| format!("{n} {w}")).collect();
    let mut text = format!("{} plug-ins: {}.", all.len(), each.join(", "));
    let without = all
        .iter()
        .filter(|e| e.verdict == exam::Verdict::Good && !e.compared)
        .count();
    if without > 0 {
        text.push_str(&format!(
            " {without} of the good ones have no knob to compare after loading."
        ));
    }
    text
}
