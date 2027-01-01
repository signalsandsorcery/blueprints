//! The soundtrack's command line: walk across the map in a terminal, write a walk to a WAV file, write the song's files to
//! a folder, or run the self-test.

#![forbid(unsafe_code)]

use std::io::{BufRead, Write};
use std::path::Path;
use std::sync::{Arc, mpsc};
use std::time::{Duration, Instant};

use adaptive_soundtrack::engine::{self, Control, Mixer, Report};
use adaptive_soundtrack::song::{Song, Sound};
use adaptive_soundtrack::world::{LAIR, SITES, World};
use adaptive_soundtrack::{music, selftest};
use aethergate::{Direction, Host, OpenRequest};
use aethergate_cpal::CpalHost;

/// Every allocation goes through `runecraft-rt`'s guarded allocator. If the audio callback ever allocates or frees, the
/// program stops at once and says so.
#[global_allocator]
static GUARD: runecraft_rt::alloc_guard::GuardedAlloc = runecraft_rt::alloc_guard::GuardedAlloc;

const HELP: &str = "\
adaptive-soundtrack: blueprint 13, the adaptive soundtrack

USAGE
  adaptive-soundtrack                       walk across the map and hear its music
  adaptive-soundtrack --render walk.wav     write a walk through all places to a WAV file; no audio device
  adaptive-soundtrack --tour \"camp:12 keep:10! forest:9\" --render walk.wav
                                            another walk: seconds in each place, ! wakes the wolf there
  adaptive-soundtrack --export folder       write the song: soundtrack.json and its 20 WAV files
  adaptive-soundtrack --self-test           run the headless checks; exit 0 if all pass

OPTIONS
  --folder folder    play the song in this folder. Change its files or soundtrack.json and hear it here
  --plain            mix by hand and not with the graph. It sounds the same
  --replace          write over a file that is there already

WHILE IT PLAYS, type a letter and Enter
  c f r k            walk to the camp, the forest, the ravine, the keep
  w                  wake the wolf, or call it off
  p                  pause, or play on
  q                  quit
";

/// The walk that `--render` writes when no other is asked for.
const TOUR: &str = "camp:10 forest:11 ravine:9 keep:9 keep:8! camp:12";

#[derive(Default)]
struct Args {
    help: bool,
    self_test: bool,
    replace: bool,
    plain: bool,
    render: Option<String>,
    tour: Option<String>,
    export: Option<String>,
    folder: Option<String>,
}

fn parse_args(mut args: impl Iterator<Item = String>) -> Result<Args, String> {
    let mut out = Args::default();
    while let Some(arg) = args.next() {
        let mut value = |what: &str| args.next().ok_or(format!("{arg} needs {what}"));
        match arg.as_str() {
            "--help" | "-h" => out.help = true,
            "--self-test" => out.self_test = true,
            "--replace" => out.replace = true,
            "--plain" => out.plain = true,
            "--render" => out.render = Some(value("a file name")?),
            "--tour" => out.tour = Some(value("a walk, as in \"camp:12 keep:10!\"")?),
            "--export" => out.export = Some(value("a folder")?),
            "--folder" => out.folder = Some(value("a folder")?),
            other => return Err(format!("unknown option {other}; try --help")),
        }
    }
    Ok(out)
}

/// One part of a walk.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Stay {
    place: usize,
    seconds: f64,
    wolf: bool,
}

fn parse_tour(text: &str) -> Result<Vec<Stay>, String> {
    let stay = |word: &str| {
        let (name, rest) = word.split_once(':')?;
        let (seconds, wolf) = match rest.strip_suffix('!') {
            Some(rest) => (rest, true),
            None => (rest, false),
        };
        Some(Stay {
            place: SITES.iter().position(|site| site.name == name)?,
            seconds: seconds.parse().ok().filter(|s| (0.1..=600.0).contains(s))?,
            wolf,
        })
    };
    text.split_whitespace()
        .map(|word| {
            stay(word).ok_or(format!(
                "{word} is not a part of a walk, as in camp:12 or keep:10!"
            ))
        })
        .collect()
}

fn main() {
    let done = blueprint_testkit::args()
        .and_then(parse_args)
        .and_then(|args| {
            if args.help {
                print!("{HELP}");
                return Ok(0);
            }
            if args.self_test {
                let report = selftest::run();
                print!("{}", report.render());
                return Ok(report.exit_code());
            }
            if let Some(folder) = &args.export {
                return export(Path::new(folder), args.replace).map(|()| 0);
            }
            let mixer = if args.plain {
                Mixer::Plain
            } else {
                Mixer::Graph
            };
            let tour = parse_tour(args.tour.as_deref().unwrap_or(TOUR))?;
            let (song, sounds) = read(args.folder.as_deref().map(Path::new))?;
            match &args.render {
                Some(path) => render(mixer, song, &sounds, &tour, path, args.replace)?,
                None => play(mixer, &song, &sounds)?,
            }
            Ok(0)
        });
    std::process::exit(done.unwrap_or_else(|error| {
        eprintln!("{error}");
        1
    }));
}

/// The song in a folder, or the app's own, with every file it names.
fn read(folder: Option<&Path>) -> Result<(Song, Vec<Arc<Sound>>), String> {
    let load = |path: &Path| std::fs::read(path).map_err(|e| format!("{}: {e}", path.display()));
    let manifest = match folder {
        Some(folder) => {
            let bytes = load(&folder.join("soundtrack.json"))?;
            String::from_utf8(bytes).map_err(|_| "soundtrack.json is not text")?
        }
        None => music::MANIFEST.into(),
    };
    let song = Song::parse(&manifest)?;
    for site in &SITES {
        if !song.places.iter().any(|place| place.name == site.name) {
            return Err(format!(
                "the map has a place {}, and the song has none",
                site.name
            ));
        }
    }
    let begin = Instant::now();
    let mut sounds = Vec::new();
    for name in &song.files {
        let bytes = match folder {
            Some(folder) => {
                // A song names files beside its manifest and none elsewhere.
                if Path::new(name).components().count() != 1 || name.starts_with('.') {
                    return Err(format!("{name} is not a file in the song's folder"));
                }
                load(&folder.join(name))?
            }
            None => {
                let made = name.strip_suffix(".wav").and_then(music::file);
                made.ok_or(format!("{name} was not made"))?
            }
        };
        let sound = Sound::read(&bytes).map_err(|e| format!("{name}: {e}"))?;
        sounds.push(Arc::new(sound));
    }
    println!(
        "{}: {} places, {} files, ready in {:.1} s",
        song.title,
        song.places.len(),
        sounds.len(),
        begin.elapsed().as_secs_f64()
    );
    Ok((song, sounds))
}

fn export(folder: &Path, replace: bool) -> Result<(), String> {
    let write = |name: &str, bytes: &[u8]| {
        let path = folder.join(name);
        blueprint_testkit::save(path, replace, |file| file.write_all(bytes))
    };
    std::fs::create_dir_all(folder).map_err(|e| format!("{}: {e}", folder.display()))?;
    write("soundtrack.json", music::MANIFEST.as_bytes())?;
    let song = Song::parse(music::MANIFEST)?;
    for name in &song.files {
        let made = name.strip_suffix(".wav").and_then(music::file);
        write(name, &made.ok_or(format!("{name} was not made"))?)?;
    }
    println!(
        "{}: soundtrack.json and {} files",
        folder.display(),
        song.files.len()
    );
    Ok(())
}

/// The song's number for each place on the map.
fn on_the_map(song: &Song) -> [usize; SITES.len()] {
    SITES.map(|site| {
        let named = |place: &adaptive_soundtrack::song::Place| place.name == site.name;
        song.places.iter().position(named).unwrap_or_default()
    })
}

/// Tell the engine what the map says.
struct Ears {
    places: [usize; SITES.len()],
    asked: Option<usize>,
    danger: f32,
}

impl Ears {
    fn new(song: &Song) -> Ears {
        Ears {
            places: on_the_map(song),
            asked: None,
            danger: 0.0,
        }
    }

    fn listen(&mut self, world: &World, control: &mut Control) {
        if self.asked != Some(world.place) {
            self.asked = Some(world.place);
            control.go(self.places[world.place]);
        }
        let danger = world.danger();
        // A step nobody can hear is not worth an order.
        if (danger - self.danger).abs() > 0.01 || (danger == 0.0) != (self.danger == 0.0) {
            self.danger = danger;
            control.danger(danger);
        }
    }
}

/// Write a walk to a WAV file with no audio device: the same engine, run by `aethergate`'s offline renderer.
fn render(
    mixer: Mixer,
    song: Song,
    sounds: &[Arc<Sound>],
    tour: &[Stay],
    path: &str,
    replace: bool,
) -> Result<(), String> {
    const RATE: u32 = 48_000;
    const BLOCK: usize = 256;
    let (mut renderer, mut control) = engine::offline(mixer, RATE, BLOCK as u32)?;
    let mut ears = Ears::new(&song);
    let names: Vec<String> = song.places.iter().map(|p| p.name.clone()).collect();
    let mut world = World::default();
    if let Some(first) = tour.first() {
        // The walk begins in its first place and does not walk there.
        (world.walker, world.goal, world.place) =
            (SITES[first.place].at, SITES[first.place].at, first.place);
    }
    let mut song = song;
    song.first = ears.places[world.place];
    control.load(song, sounds)?;
    control.play();
    let mut channels = [Vec::new(), Vec::new()];
    let mut block = [0.0f32; 2 * BLOCK];
    for stay in tour {
        world.walk_to(SITES[stay.place].at);
        world.awake = stay.wolf;
        if stay.wolf {
            // On a walk that is written down the wolf does not take its time.
            world.wolf = LAIR;
        }
        for _ in 0..(stay.seconds * f64::from(RATE)) as usize / BLOCK {
            world.pass(BLOCK as f64 / f64::from(RATE));
            ears.listen(&world, &mut control);
            control.tick();
            renderer.render(&mut block);
            for frame in block.as_chunks::<2>().0 {
                channels[0].push(frame[0]);
                channels[1].push(frame[1]);
            }
            while let Some(report) = control.report() {
                tell(&names, &report, RATE);
            }
        }
    }
    // The end fades out over a second.
    let count = channels[0].len();
    for channel in &mut channels {
        for (left, x) in channel.iter_mut().rev().enumerate().take(RATE as usize) {
            *x *= left as f32 / RATE as f32;
        }
    }
    let bytes =
        scriptorium_codec::encode_wav(&channels, RATE, scriptorium_codec::SampleFormat::I24)
            .map_err(|e| format!("could not encode the WAV: {e:?}"))?;
    blueprint_testkit::save(path, replace, |file| file.write_all(&bytes))?;
    println!("{path}: {}", clock(count as u64, RATE));
    Ok(())
}

fn clock(frames: u64, rate: u32) -> String {
    let seconds = frames as f64 / f64::from(rate);
    format!("{}:{:04.1}", seconds as u64 / 60, seconds % 60.0)
}

fn tell(names: &[String], report: &Report, rate: u32) {
    let at = clock(report.frame, rate);
    match (report.playing, report.leaving) {
        (false, _) => println!("{at}  paused"),
        (true, Some((to, when))) if !report.bridge => {
            let when = clock(when, rate);
            println!(
                "{at}  {}, and at {when} on to {}",
                names[report.place], names[to]
            );
        }
        _ if report.bridge => println!("{at}  the bridge to {}", names[report.place]),
        _ => println!("{at}  {}", names[report.place]),
    }
}

/// Play on the default output device until `q` is typed.
fn play(mixer: Mixer, song: &Song, sounds: &[Arc<Sound>]) -> Result<(), String> {
    let (process, ready) = engine::deferred(mixer);
    let stream = CpalHost::new()
        .open(&OpenRequest::new(Direction::Output), process)
        .map_err(|e| format!("could not open the default output device: {e:?}"))?;
    let mut control = ready
        .recv_timeout(Duration::from_secs(5))
        .map_err(|_| "the device opened but the engine was never prepared".to_string())??;
    let begin = |control: &mut Control| {
        control.load(song.clone(), sounds)?;
        control.play();
        Ok::<(), String>(())
    };
    begin(&mut control)?;
    println!("\nwalk to the camp c, forest f, ravine r, keep k; wolf w; pause p; quit q");

    let (lines, line) = mpsc::channel();
    std::thread::spawn(move || {
        for text in std::io::stdin().lock().lines().map_while(Result::ok) {
            let _ = lines.send(text);
        }
    });
    let names: Vec<String> = song.places.iter().map(|p| p.name.clone()).collect();
    let mut world = World::default();
    let mut ears = Ears::new(song);
    let mut playing = true;
    let mut last = Instant::now();
    while !stream.is_stopped() {
        // The device can be granted again at another rate. Then there is a new engine, and it needs the song.
        if let Ok(fresh) = ready.try_recv() {
            control = fresh?;
            begin(&mut control)?;
            (ears, playing) = (Ears::new(song), true);
        }
        if playing {
            world.pass(last.elapsed().as_secs_f64().min(0.1));
        }
        last = Instant::now();
        ears.listen(&world, &mut control);
        control.tick();
        while let Some(report) = control.report() {
            tell(&names, &report, control.rate());
        }
        let Ok(text) = line.recv_timeout(Duration::from_millis(10)) else {
            continue;
        };
        let mut letters = SITES.iter().map(|site| &site.name[..1]);
        match text.trim() {
            "q" => break,
            "w" => {
                world.awake = !world.awake;
                println!(
                    "the wolf {}",
                    if world.awake { "is awake" } else { "goes home" }
                );
            }
            "p" if playing => control.pause(),
            "p" => control.play(),
            other => match letters.position(|letter| letter == other) {
                Some(place) => world.walk_to(SITES[place].at),
                None => println!("c, f, r, k, w, p, q"),
            },
        }
        playing ^= text.trim() == "p";
    }
    stream.close();
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn options_are_understood_or_refused() {
        let args = |line: &str| parse_args(line.split_whitespace().map(String::from));
        let some = args("--plain --folder song --render out.wav").unwrap();
        assert!(some.plain && some.folder.as_deref() == Some("song"));
        assert_eq!(some.render.as_deref(), Some("out.wav"));
        for line in ["--render", "--loud", "song"] {
            assert!(args(line).is_err(), "{line}");
        }
    }

    #[test]
    fn a_walk_is_understood_or_refused() {
        let tour = parse_tour("camp:12 keep:9.5!").unwrap();
        let stay = |place, seconds, wolf| Stay {
            place,
            seconds,
            wolf,
        };
        assert_eq!(tour, [stay(0, 12.0, false), stay(3, 9.5, true)]);
        assert!(parse_tour(TOUR).is_ok());
        for wrong in ["camp", "moon:3", "camp:-1", "camp:NaN"] {
            assert!(parse_tour(wrong).is_err(), "{wrong}");
        }
    }

    #[test]
    fn every_place_on_the_map_has_music() {
        let song = Song::parse(music::MANIFEST).unwrap();
        let places = on_the_map(&song);
        for (site, place) in SITES.iter().zip(places) {
            assert_eq!(song.places[place].name, site.name);
        }
    }
}
