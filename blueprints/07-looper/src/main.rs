//! The looper's command line: type phrases and record them, or play the demo, or save it. The pads to press with a finger
//! are on the page in `web/`.

#![forbid(unsafe_code)]

use std::io::{BufRead, Write};
use std::sync::mpsc;
use std::time::Duration;

use aethergate::{Direction, Host, OpenRequest, Stream, Want};
use aethergate_cpal::CpalHost;
use looper::clock::{Clock, STEPS};
use looper::demo::{self, DEMO, Do, Player, RATE, SampleFormat};
use looper::engine::{self, Act, Control, TEMPO};
use looper::looper::{LAYERS, What};
use looper::selftest;
use looper::voice::Sound;

/// Every allocation goes through `runecraft-rt`'s guarded allocator. If the audio callback ever allocates or frees, the
/// program stops at once and says so.
#[global_allocator]
static GUARD: runecraft_rt::alloc_guard::GuardedAlloc = runecraft_rt::alloc_guard::GuardedAlloc;

const HELP: &str = "\
looper: blueprint 07, the looper

USAGE
  looper                    play by hand: type what to do, and Enter
  looper --demo             play a performance that comes with it
  looper --save <file.wav>  write that performance to a 24-bit WAV file, with no audio device
  looper --self-test        run the headless checks; exit 0 if all pass

OPTIONS
  --tempo <beats a minute>  60 to 200; 97 if you say nothing
  --replace                 write over a file that is there already
";

const BY_HAND: &str = "\
A phrase plays from the next bar on: 16 letters a bar, 1 to 8 a pad, - holds it, . lets go. Try these:
  r 1                   record one bar, from the next bar on
  1--.1.4-..3-..2.      the phrase that goes into it
  undo  redo            take the last layer off, bring it back
  drums bass keys strings     what the pads play
  play  stop  clear  beat     and: mute 1, level 1 0.5, tempo 120, q";

#[derive(Debug, Default, PartialEq)]
struct Args {
    help: bool,
    self_test: bool,
    replace: bool,
    demo: bool,
    tempo: Option<f64>,
    save: Option<String>,
}

fn parse_args(mut args: impl Iterator<Item = String>) -> Result<Args, String> {
    let mut out = Args::default();
    while let Some(arg) = args.next() {
        let mut value = || args.next().ok_or_else(|| format!("{arg} needs a value"));
        match arg.as_str() {
            "--help" | "-h" => out.help = true,
            "--self-test" => out.self_test = true,
            "--replace" => out.replace = true,
            "--demo" => out.demo = true,
            "--save" => out.save = Some(value()?),
            "--tempo" => {
                let text = value()?;
                let tempo = text.parse();
                out.tempo = Some(tempo.map_err(|_| format!("--tempo takes a number, not {text}"))?);
            }
            other => return Err(format!("unknown option {other}; try --help")),
        }
    }
    Ok(out)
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
            let tempo = args.tempo.unwrap_or(TEMPO);
            if let Some(path) = &args.save {
                let bytes = demo::wav(tempo, SampleFormat::I24)?;
                blueprint_testkit::save(path, args.replace, |file| file.write_all(&bytes))?;
                println!("saved {path}");
            } else {
                play(tempo, args.demo)?;
            }
            Ok(0)
        });
    std::process::exit(done.unwrap_or_else(|error| {
        eprintln!("{error}");
        1
    }));
}

/// The engine that a device has begun, and what belongs to it.
struct Playing {
    control: Control,
    sound: Sound,
    beat: bool,
    mutes: [bool; LAYERS],
    /// The bar that plays, from 0. `None` while nothing does.
    bar: Option<u64>,
    /// A phrase that waits for the loop to run.
    phrase: Option<String>,
}

impl Playing {
    fn new(mut control: Control, tempo: f64) -> Result<Playing, String> {
        control.tempo(tempo)?;
        Ok(Playing {
            control,
            sound: Sound::Bass,
            beat: true,
            mutes: [false; LAYERS],
            bar: None,
            phrase: None,
        })
    }

    /// Read what has happened, and say it. True when everything is silent after a Stop.
    fn listen(&mut self) -> bool {
        let mut rest = false;
        while let Some(report) = self.control.report() {
            match report.what {
                What::Step(step, _) => self.bar = Some(step / STEPS),
                What::Waits => println!("  recording begins on a bar"),
                What::Records(layer, _) => {
                    self.mutes[layer] = false;
                    println!(
                        "bar {:>3}  layer {} is recorded",
                        self.bar.unwrap_or(0) + 1,
                        layer + 1
                    );
                }
                What::Thrown(layer) => println!("  layer {} is thrown away", layer + 1),
                What::Undone(layer) => {
                    println!("  layer {} is off; redo brings it back", layer + 1)
                }
                What::Redone(layer) => println!("  layer {} is back", layer + 1),
                What::Left => println!("  nothing is recorded"),
                What::Cleared => println!("  all layers are gone"),
                What::Nothing => println!("  that changes nothing now"),
                What::Rest => (rest, self.bar) = (true, None),
                What::Begins | What::Round(..) => {}
            }
        }
        if let (Some(bar), Some(phrase)) = (self.bar, self.phrase.take_if(|_| self.bar.is_some())) {
            let notes = [Do::Notes(bar + 2, self.sound, &phrase)];
            if let Err(error) = Player::new(&notes).now(&mut self.control) {
                println!("{error}");
            }
        }
        rest
    }

    /// Do what a line says.
    fn line(&mut self, line: &str) -> Result<(), String> {
        let line = line.to_lowercase();
        let mut words = line.split_whitespace();
        let Some(first) = words.next() else {
            return Ok(());
        };
        if first.starts_with(|c: char| c.is_ascii_digit() || c == '-' || c == '.') {
            demo::check(&line)?;
            self.phrase = Some(line);
            return Ok(());
        }
        let mut number = |what: &str| -> Result<f64, String> {
            let word = words.next().ok_or(format!("{first} needs {what}"))?;
            word.parse().map_err(|_| format!("{word} is not {what}"))
        };
        let place = |n: f64| match n as usize {
            n @ 1..=LAYERS => Ok(n - 1),
            _ => Err(format!("the layers are 1 to {LAYERS}")),
        };
        match first {
            "r" | "record" => {
                let bars = number("1, 2 or 4 bars")? as u32;
                self.control.act(Act::Record(bars))
            }
            "u" | "undo" => self.control.act(Act::Undo),
            "redo" => self.control.act(Act::Redo),
            "play" => self.control.act(Act::Play),
            "stop" => self.control.act(Act::Stop),
            "clear" => self.control.act(Act::Clear),
            "beat" => {
                self.beat = !self.beat;
                self.control.beat(self.beat)
            }
            "mute" => {
                let layer = place(number("a layer")?)?;
                self.mutes[layer] = !self.mutes[layer];
                self.control.mute(layer, self.mutes[layer])
            }
            "level" => {
                let layer = place(number("a layer")?)?;
                self.control
                    .level(layer, number("a level, 1 is as it was played")? as f32)
            }
            "tempo" => self.control.tempo(number("beats a minute")?),
            name => {
                let sound = Sound::ALL
                    .into_iter()
                    .find(|sound| sound.name().eq_ignore_ascii_case(name));
                self.sound = sound.ok_or(format!("{name} is nothing that can be done here"))?;
                Ok(())
            }
        }
    }
}

/// Play through the default output device: the demo, or what is typed.
fn play(tempo: f64, demo: bool) -> Result<(), String> {
    // Refused before a device is opened.
    Clock::new(RATE, tempo)?;
    let (process, ready) = engine::deferred();
    let mut request = OpenRequest::new(Direction::Output);
    request.rate = Want::Prefer(RATE);
    let stream = CpalHost::new()
        .open(&request, process)
        .map_err(|e| format!("could not open the default output device: {e:?}"))?;
    let typed = (!demo).then(typed);
    if typed.is_some() {
        println!("{BY_HAND}");
    }
    let mut playing: Option<Playing> = None;
    let mut player = Player::new(&[]);
    let mut wait = Duration::from_secs(5);
    while !stream.is_stopped() {
        // The device can be granted again at another rate. Then there is a new engine, and it begins again.
        if let Ok(fresh) = ready.recv_timeout(wait) {
            playing = Some(Playing::new(fresh, tempo)?);
            player = Player::new(if demo { DEMO } else { &[] });
        }
        let playing = playing
            .as_mut()
            .ok_or("the device opened but the engine was never prepared")?;
        wait = Duration::from_millis(5);
        let rest = playing.listen();
        player.tend(&mut playing.control)?;
        if let Some(typed) = &typed {
            loop {
                match typed.try_recv() {
                    Ok(line) if line.trim() == "q" => return finish(stream),
                    Ok(line) => {
                        if let Err(error) = playing.line(&line) {
                            println!("{error}");
                        }
                    }
                    Err(mpsc::TryRecvError::Empty) => break,
                    Err(mpsc::TryRecvError::Disconnected) => return finish(stream),
                }
            }
        } else if rest && player.next(&playing.control).is_none() {
            return finish(stream);
        }
    }
    Err("the device stopped".into())
}

/// The lines that are typed. Reading them waits, so it has a thread of its own.
fn typed() -> mpsc::Receiver<String> {
    let (line, lines) = mpsc::channel();
    std::thread::spawn(move || {
        for text in std::io::stdin().lock().lines().map_while(Result::ok) {
            if line.send(text).is_err() {
                break;
            }
        }
    });
    lines
}

fn finish(stream: Stream) -> Result<(), String> {
    // What was rendered last is still on its way to the loudspeaker.
    std::thread::sleep(Duration::from_millis(300));
    stream.close();
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn args(line: &str) -> Result<Args, String> {
        parse_args(line.split_whitespace().map(String::from))
    }

    #[test]
    fn options_are_read_and_nonsense_is_refused() {
        let good = args("--tempo 97.3 --demo --save a.wav").unwrap();
        assert_eq!(good.tempo, Some(97.3));
        assert!(good.demo);
        assert_eq!(good.save.as_deref(), Some("a.wav"));
        for line in ["--tempo fast", "--tempo", "--save", "--play", "r"] {
            assert!(args(line).is_err(), "{line}");
        }
    }

    /// The keyboard's side of it, with no device.
    #[test]
    fn what_is_typed_is_played_and_recorded() {
        let (mut renderer, control) = engine::offline(48_000, 480).unwrap();
        let mut playing = Playing::new(control, 120.0).unwrap();
        let mut second = |playing: &mut Playing| {
            let mut rest = false;
            for _ in 0..100 {
                renderer.render(&mut [0.0; 960]);
                rest |= playing.listen();
            }
            rest
        };
        for line in ["r 1", "keys", "1--.5--.8--.5--.", "", "beat"] {
            playing.line(line).unwrap();
        }
        for _ in 0..5 {
            assert!(!second(&mut playing));
        }
        assert_eq!(playing.bar, Some(2));
        let drawn = (0..96)
            .filter(|n| playing.control.pictures().column(0, *n) > 0.01)
            .count();
        assert!(drawn > 30, "{drawn} columns");
        for line in [
            "r",
            "r 3",
            "r x",
            "mute 5",
            "mute",
            "level 1",
            "level 0 1",
            "tempo 300",
            "123x",
            "9",
            "tune",
        ] {
            assert!(playing.line(line).is_err(), "{line}");
        }
        for line in [
            "mute 1",
            "level 1 0.5",
            "undo",
            "redo",
            "clear",
            "tempo 100",
            "stop",
        ] {
            playing.line(line).unwrap();
        }
        assert!(second(&mut playing));
        assert_eq!(playing.control.lost(), 0);
    }
}
