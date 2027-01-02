# Signals & Sorcery blueprints

<p align="center">
  <img src="docs/images/blueprints.png" alt="Two mechanical arms assemble a drum machine above a blueprint" width="100%">
</p>

Signals & Sorcery is a platform for creating and playing interactive music. Its engine is a set of small Rust
crates on crates.io: a timeline sequencer, a sampler, an audio device layer, a realtime foundation and more.

A **blueprint** is a complete small app built from those crates and nothing else of ours. Read one to see how the
pieces fit, copy one to start your own, or run one to check the crates on your machine.

### In your browser

Each of these is one web page in one file, and works in a terminal too.

| Blueprint | What it is | Crates it shows |
| --- | --- | --- |
| [01: wave editor](blueprints/01-wave-editor/) | Cut, copy, paste, fade and repair a recording, down to the single sample, with an exact Undo. On the command line, and as [a web page in one file](blueprints/01-wave-editor/README.md#run-it-in-a-browser). [Tutorial](blueprints/01-wave-editor/TUTORIAL.md) | `scriptorium-codec`, `cantrips`, `aethergate`, `aethergate-cpal`, `aethergate-web`, `runecraft-core`, `runecraft-rt` |
| [03: media player](blueprints/03-media-player/) | Open some WAV or AIFF files. No gap between them, no click when you jump, and any stretch repeats. In a terminal, and as [a web page in one file](blueprints/03-media-player/README.md#run-it-in-a-browser). [Tutorial](blueprints/03-media-player/TUTORIAL.md) | `cantrips`, `scriptorium-codec`, `aethergate`, `aethergate-cpal`, `aethergate-web`, `runecraft-core`, `runecraft-rt` |
| [04: slow-downer](blueprints/04-slow-downer/) | Slow a song down and keep its pitch, or change its pitch and keep its speed. Drag across the hard part and it repeats, a little faster each time. In a web page and in a terminal. [Tutorial](blueprints/04-slow-downer/TUTORIAL.md) | `aethergate.workspace`, `cantrips.workspace`, `runecraft-core.workspace`, `scriptorium-codec.workspace`, `aethergate-cpal.workspace`, `runecraft-rt.workspace`, `aethergate-web.workspace` |
| [05: all-platform drum machine](blueprints/05-all-platform-drum-machine/) | Eight drums with eight samples each, Shuffle, sixteen steps, swing, 4/4, 3/4 or 6/8, changes while it plays. In a terminal, and as [a web page in one file](blueprints/05-all-platform-drum-machine/README.md#run-it-in-a-browser). [Tutorial](blueprints/05-all-platform-drum-machine/TUTORIAL.md) | `procession`, `orrery-time`, `cantrips`, `aethergate`, `aethergate-cpal`, `aethergate-web`, `runecraft-core`, `runecraft-rt`, `scriptorium-codec` |
| [07: looper](blueprints/07-looper/) | Play a few notes and they come round again. Play over them, layer on layer, and take the last one off while it sounds. A layer stays on its sample for a thousand rounds. In a browser and in a terminal. [Tutorial](blueprints/07-looper/TUTORIAL.md) | `aethergate.workspace`, `cantrips.workspace`, `cantrips-synth.workspace`, `orrery-time.workspace`, `runecraft-core.workspace`, `scriptorium-codec.workspace`, `aethergate-cpal.workspace`, `runecraft-rt.workspace`, `aethergate-web.workspace` |
| [08: pedalboard](blueprints/08-pedalboard/) | Four guitar pedals that change places while they sound: squeeze, drive, tone and echo. Hear what their order does to a riff or to your own recording. In a terminal and in a web page. [Tutorial](blueprints/08-pedalboard/TUTORIAL.md) | `aethergate.workspace`, `cantrips.workspace`, `leyline-audio-graph.workspace`, `runecraft-core.workspace`, `scriptorium-codec.workspace`, `aethergate-cpal.workspace`, `runecraft-rt.workspace`, `aethergate-web.workspace` |
| [12: music theory explorer](blueprints/12-music-theory-explorer/) | Press a chord, hear it, and see where it leads and why. Up to eight bars in a loop, each with its own chord and meter. In a terminal, and as [a web page in one file](blueprints/12-music-theory-explorer/README.md#run-it-in-a-browser). [Tutorial](blueprints/12-music-theory-explorer/TUTORIAL.md) | `procession`, `orrery-time`, `cantrips`, `aethergate`, `aethergate-cpal`, `aethergate-web`, `runecraft-core`, `runecraft-rt`, `scriptorium-codec` |
| [13: adaptive soundtrack](blueprints/13-adaptive-soundtrack/) | Walk across a map: every place has its own music, which changes on the bar over a bridge, and danger fades in when the wolf comes. In a terminal, and as [a web page in one file](blueprints/13-adaptive-soundtrack/README.md#run-it-in-a-browser). [Tutorial](blueprints/13-adaptive-soundtrack/TUTORIAL.md) | `runepact`, `wayfinder-music`, `leyline-audio-graph`, `orrery-time`, `cantrips`, `scriptorium-codec`, `aethergate`, `aethergate-cpal`, `aethergate-web`, `runecraft-core`, `runecraft-rt` |
| [17: sound check](blueprints/17-sound-check/) | How steady is the audio of this phone, browser or computer? Half a minute of a quiet tone, and a result to copy. As [a web page in one file](blueprints/17-sound-check/README.md#run-it-in-a-browser). [Tutorial](blueprints/17-sound-check/TUTORIAL.md) | `aethergate`, `aethergate-cpal`, `aethergate-web`, `cantrips`, `runecraft-rt` |
| [19: patch bay](blueprints/19-patch-bay/) | Oscillators, filters and echoes that you join with cables while they sound. No click, no stop, and a circle is refused in words. In a terminal and in a web page. [Tutorial](blueprints/19-patch-bay/TUTORIAL.md) | `aethergate.workspace`, `cantrips.workspace`, `cantrips-synth.workspace`, `leyline-audio-graph`, `aethergate-cpal.workspace`, `runecraft-rt.workspace`, `scriptorium-codec.workspace`, `aethergate-web.workspace` |
| [20: demo tape](blueprints/20-demo-tape/) | Record over a beat of four bars: one bar counts in, three takes, choose one, mix it, save a WAV file. A take lies where it was heard, to the frame, and input that is lost is silence of the same length. In a terminal and in a web page. [Tutorial](blueprints/20-demo-tape/TUTORIAL.md) | `aethergate.workspace`, `cantrips.workspace`, `cantrips-synth.workspace`, `orrery-time.workspace`, `runecraft-core.workspace`, `aethergate-cpal.workspace`, `runecraft-rt.workspace`, `scriptorium-codec.workspace`, `aethergate-web.workspace` |
| [21: song inspector](blueprints/21-song-inspector/) | Open a song that Lab has published: its scenes, transitions, lengths and levels, or the reason why it will not play. One changed bit is found. In a terminal and in a web page. [Tutorial](blueprints/21-song-inspector/TUTORIAL.md) | `runepact-reader.workspace` |
| [26: piano roll](blueprints/26-piano-roll/) | Draw notes, hear them, and change them while they sound. A drag is one step for Undo, and no key ever hangs. In a terminal and in a web page. [Tutorial](blueprints/26-piano-roll/TUTORIAL.md) | `aethergate.workspace`, `cantrips.workspace`, `orrery-time.workspace`, `procession.workspace`, `runecraft-core.workspace`, `scriptorium-midi.workspace`, `aethergate-cpal.workspace`, `runecraft-rt.workspace`, `scriptorium-codec.workspace`, `aethergate-web.workspace` |
| [27: sampler](blueprints/27-sampler/) | Play any sound over the keys, and let a part of it repeat so that nobody hears the join. In a terminal, and as [a web page in one file](blueprints/27-sampler/README.md#run-it-in-a-browser). [Tutorial](blueprints/27-sampler/TUTORIAL.md) | `cantrips`, `scriptorium-codec`, `aethergate`, `aethergate-cpal`, `aethergate-web`, `runecraft-core`, `runecraft-rt` |
| [28: mixer](blueprints/28-mixer/) | Eight tracks in a loop, each with a fader, pan, mute, solo and an effect that can be exchanged while it plays, an echo, a room, and meters. In a terminal and in a web page. [Tutorial](blueprints/28-mixer/TUTORIAL.md) | `aethergate.workspace`, `cantrips.workspace`, `leyline-audio-graph.workspace`, `aethergate-cpal.workspace`, `runecraft-rt.workspace`, `scriptorium-codec.workspace`, `aethergate-web.workspace` |
| [29: arranger](blueprints/29-arranger/) | Place sounds on a timeline, move, cut and repeat them, and pull one over the other so that they fade into each other, all while it plays. In a terminal and in a web page. [Tutorial](blueprints/29-arranger/TUTORIAL.md) | `aethergate.workspace`, `cantrips.workspace`, `runecraft-core.workspace`, `scriptorium-codec.workspace`, `aethergate-cpal.workspace`, `runecraft-rt.workspace`, `aethergate-web.workspace` |
| [30: clip launcher](blueprints/30-clip-launcher/) | A grid of loops. Press one while the others play, and it begins on the next bar, to the frame. A whole row starts with one press. In a browser and in a terminal. [Tutorial](blueprints/30-clip-launcher/TUTORIAL.md) | `aethergate.workspace`, `cantrips.workspace`, `orrery-time.workspace`, `runecraft-core.workspace`, `scriptorium-codec.workspace`, `aethergate-cpal.workspace`, `runecraft-rt.workspace`, `aethergate-web.workspace` |
| [31: automation](blueprints/31-automation/) | A loop, and curves that move its level, filter, pan and echo: steps, straight lines and bent ones, exact to the frame at any tempo. A hand on a knob takes over, and nothing clicks. In a terminal and in a web page. [Tutorial](blueprints/31-automation/TUTORIAL.md) | `aethergate.workspace`, `cantrips.workspace`, `cantrips-synth.workspace`, `orrery-time.workspace`, `procession.workspace`, `runecraft-core.workspace`, `aethergate-cpal.workspace`, `runecraft-rt.workspace`, `scriptorium-codec.workspace`, `aethergate-web.workspace` |
| [32: build your own synth](blueprints/32-build-your-own-synth/) | A classic synthesizer: oscillator, noise, filter, envelope and LFO, seventeen controls, sixteen notes. Its one voice is fifty lines that you can change. In a terminal and in a web page. [Tutorial](blueprints/32-build-your-own-synth/TUTORIAL.md) | `aethergate.workspace`, `cantrips-synth.workspace`, `runecraft-core.workspace`, `aethergate-cpal.workspace`, `runecraft-rt.workspace`, `scriptorium-codec.workspace`, `aethergate-web.workspace` |
| [33: play it in](blueprints/33-play-it-in/) | Play notes over a beat of four bars, hear them come round, and tighten their timing afterwards by as much as you like. A note lies where you heard it, and what you played is kept. A web page to play with your computer's keys, and a terminal app that takes key strokes from a file. [Tutorial](blueprints/33-play-it-in/TUTORIAL.md) | `aethergate.workspace`, `cantrips.workspace`, `cantrips-synth.workspace`, `orrery-time.workspace`, `procession.workspace`, `runecraft-core.workspace`, `scriptorium-midi.workspace`, `runecraft-rt.workspace`, `scriptorium-codec.workspace`, `aethergate-web.workspace` |
| [35: best take](blueprints/35-best-take/) | Three takes of the same few bars under each other: swipe across the good part of each, and they become one while you listen. No cut makes a click, wherever it is. In a web page and in a terminal. [Tutorial](blueprints/35-best-take/TUTORIAL.md) | `aethergate.workspace`, `cantrips.workspace`, `runecraft-core.workspace`, `scriptorium-codec.workspace`, `aethergate-cpal.workspace`, `runecraft-rt.workspace`, `aethergate-web.workspace` |
| [37: tempo track](blueprints/37-tempo-track/) | Draw the tempo over eight bars, with holds, jumps and ramps. A bass line follows it on the frame, and a drum loop follows within 6 ms and keeps its pitch. Drop in a loop of your own. A web page, and a terminal program that writes the song to a file. [Tutorial](blueprints/37-tempo-track/TUTORIAL.md) | `aethergate.workspace`, `cantrips.workspace`, `cantrips-synth.workspace`, `orrery-time.workspace`, `procession.workspace`, `runecraft-core.workspace`, `scriptorium-codec.workspace`, `runecraft-rt.workspace`, `aethergate-web.workspace` |

### On your computer

| Blueprint | What it is | Crates it shows |
| --- | --- | --- |
| [06: count-in recorder](blueprints/06-count-in-recorder/) | A metronome counts in, the input is recorded from the downbeat and lined up with what was heard; every missing frame counted and named. [Tutorial](blueprints/06-count-in-recorder/TUTORIAL.md) | `orrery-time`, `aethergate`, `aethergate-cpal`, `runecraft-core`, `runecraft-rt`, `cantrips`, `scriptorium-codec` |
| [15: mastering command line](blueprints/15-mastering-command-line/) | A folder of songs in, the same songs out at one loudness and under one peak level, with a page that switches between before and after while it plays. [Tutorial](blueprints/15-mastering-command-line/TUTORIAL.md) | `scriptorium-codec`, `cantrips` |
| [18: unbreakable sketchpad](blueprints/18-unbreakable-sketchpad/) | Tap in a tune, pull the plug in the middle of a save, open it again: the tune is there, and so is every step of Undo. [Tutorial](blueprints/18-unbreakable-sketchpad/TUTORIAL.md) | `tapestry-store`, `aethergate`, `aethergate-cpal`, `runecraft-core`, `runecraft-rt`, `cantrips`, `scriptorium-codec` |

### On a Raspberry Pi and other small devices

| Blueprint | What it is | Crates it shows |
| --- | --- | --- |
| [25: the box](blueprints/25-the-box/) | A drum box for a small computer with no screen. It plays when it is switched on, goes on for days, and starts again as it was after a power cut. Tested on a Mac and on Linux without a sound card, not yet on a Raspberry Pi. [Tutorial](blueprints/25-the-box/TUTORIAL.md) | `aethergate`, `aethergate-cpal`, `runecraft-rt`, and all of 05's |

More blueprints will be added here, each in its own folder under `blueprints/`.

## Try it

You need [Rust](https://rustup.rs). The toolchain version is pinned in `rust-toolchain.toml` and `rustup` installs
it for you. On Linux, also install a C linker and ALSA's headers:

```sh
sudo apt install build-essential pkg-config libasound2-dev   # Ubuntu or Debian
```

Then:

```sh
git clone https://github.com/signalsandsorcery/blueprints
cd blueprints

# Play the demo beat through your default output device. Type `help` for the commands.
cargo run --release -p all-platform-drum-machine

# No sound card? Prove it works anyway. This prints one line per check and exits 0 if all pass.
cargo run --release -p all-platform-drum-machine -- --self-test

# Or write the beat to a WAV file.
cargo run --release -p all-platform-drum-machine -- --render beat.wav --bars 4

# Test blueprints against local main checkouts of component repos without touching Cargo.lock:
python3 scripts/test-against-main.py --repos-dir .. --release --dry-run
```

Taking one web page for your own app? Its look is two files: the page's own `web/page/style.css`, and
[`more.css`](crates/blueprint-web/page/more.css), which the build puts into every page. The second one makes sliders,
knobs, lamps and pressed buttons visible for people who use a few high-contrast colours of their own, and keeps a page
in reach when it is enlarged fourfold. Take it along.

## The rules of this repository

1. **Published crates only.** A blueprint depends on Signals & Sorcery crates by version from crates.io. There is
   no path or git dependency on any other repository. If you can build a blueprint, you can build your own app the
   same way.
2. **Every blueprint proves itself.** Each has a `--self-test` that renders audio with no device and checks the
   result: every event on its exact frame, the audio equal to a reference, and no allocation while it plays. The
   shared checks are in [`crates/blueprint-testkit`](crates/blueprint-testkit/).
3. **A gap is written down, not worked around in silence.** When a blueprint needs something the crates do not
   give, its README lists it under "Gaps", so the crate's owner can decide.
4. **Code is written to be read.** A blueprint is documentation that compiles. It has no `unsafe` and no
   cleverness that a first reader has to decode.

## Ahead of a release: `next/`

A blueprint sometimes needs a component that is written and public but not yet released on crates.io. It does not
wait: it lives in [`next/`](next/), a second workspace with its own lock file, and names that component by a commit
on its public main branch. Everything else it takes by version, as above. When the component is released, the
blueprint moves up to `blueprints/` and rule 1 holds for it. You can build and run a blueprint in `next/` today;
what you cannot do yet is name its newest component by a version number.

## What every blueprint has

A blueprint shows the components at work, so its documents have the same parts everywhere:

- **The formula**, near the top of its README: each component it is built from, with its version and links, what it does
  here in one plain sentence, and the file to look at. Then the app's own part. Where the app has code of its own only
  because a component lacks something, it says so and names the component that could have it. A web page shows the same
  text under "How it is made".
- **The tutorial**, `TUTORIAL.md`: the app built in steps. Each step adds one component, shows the lines of the real
  source that use it, and ends with a command and something to hear or see.
- **Gaps**: what the crates do not give yet.
- **One test role.** Each blueprint tests a join between crates that no other one tests, and its README names it. Its
  self-test also breaks something on purpose and has to notice.
- **Pages that fit.** `node tests/pages-fit.js` opens every web page you have built, in Chrome and in WebKit, on a phone, on a
  tablet and enlarged fourfold, and is red if a script stops or a control cannot be reached. It needs Node and Playwright.
- **A test for all of it.** `tests/docs.rs` compares the formula with the `Cargo.toml` files and finds each piece of the
  tutorial's code in the source, so neither can go out of date unseen. The self-test proves the sound.

## What the crates need next

Each blueprint lists its own gaps. These are the ones that several of them met, or that a user of the app misses first:

| Missing | The crate it belongs to | Who needs it |
| --- | --- | --- |
| Reading FLAC files | `scriptorium-codec` | [01](blueprints/01-wave-editor/README.md#gaps), [03](blueprints/03-media-player/README.md#gaps), [15](blueprints/15-mastering-command-line/README.md#gaps) |
| Changing the length or the speed of a sound without changing its pitch | `cantrips` | [01](blueprints/01-wave-editor/README.md#gaps), [03](blueprints/03-media-player/README.md#gaps) |
| The outline of a file, for drawing its wave | `scriptorium-codec` | [01](blueprints/01-wave-editor/README.md#gaps), [03](blueprints/03-media-player/README.md#gaps), [15](blueprints/15-mastering-command-line/README.md#gaps) |
| A list of pieces over audio, counted in samples | `procession` | [01](blueprints/01-wave-editor/README.md#gaps) |
| A ready-made AudioWorklet with a clock of what is heard | `aethergate-web` | [01](blueprints/01-wave-editor/README.md#gaps), [03](blueprints/03-media-player/README.md#gaps), [05](blueprints/05-all-platform-drum-machine/README.md#gaps), [12](blueprints/12-music-theory-explorer/README.md#gaps) |

## Layout

```text
blueprints/
  01-wave-editor/                 a library, a command line and its self-test, and a web page
  03-media-player/                a library, a command line and its self-test, and a web page
  05-all-platform-drum-machine/   the app: a library, a command line and its self-test
  06-count-in-recorder/           the same shape: a library, a command line and its self-test
  12-music-theory-explorer/       the same shape, and a web page
  13-adaptive-soundtrack/         the same shape, and a web page
  15-mastering-command-line/      a library, a command line and its self-test
  17-sound-check/                 the same shape, and a web page
  18-unbreakable-sketchpad/       a library, a command line and its self-test
  25-the-box/                     the same shape, around the engine of 05
  27-sampler/                     a library, a command line and its self-test, and a web page
next/                             blueprints on a component at a named commit, a workspace of its own
crates/
  blueprint-testkit/              headless audio checks shared by every blueprint, and the check of its documents
  blueprint-web/                  what the web pages share, and the program that builds one into a single file
  signals-and-sorcery/            the crates as one dependency, in the versions the blueprints use, and the checks for sound
```

## Where the crates live

Each crate has its own repository under [github.com/signalsandsorcery](https://github.com/signalsandsorcery), and
its documentation is on docs.rs. The website is [signalsandsorcery.com](https://signalsandsorcery.com/).

## License

MIT. See [LICENSE](LICENSE).
