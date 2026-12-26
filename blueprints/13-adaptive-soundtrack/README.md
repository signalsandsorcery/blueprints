# Blueprint 13: the adaptive soundtrack

Walk across a small map. Every place has its own music, and the music follows you: it changes on the bar, over a bridge
that was written for the place you enter. Wake the wolf, and a layer of danger fades in as it comes near. It is built only
from Signals & Sorcery crates on crates.io.

- **Four places:** a camp in 4/4 at 84 beats a minute, a forest in 3/4 at 108, a ravine in 4/4 at 150, a keep in 7/8 at 120.
- **No bar is cut.** You can change your mind as often as you like: the last wish before the bar counts.
- **To the frame.** A change begins on the very sample that the page counts down to.
- **All music is made by the app,** from plain arithmetic. You can write it to a folder, change it and play your own.
- The audio callback never allocates. The app would stop if it did.

## The formula

Song contract + music director + musical time + audio graph + sampler, filter, echo and limiter + audio files + audio
callback + loudspeakers + lock-free queue + **the app's own part** = a soundtrack that follows a game. Every component is a
Rust crate that you can use in your own app.

| Component | It gives | What it does here | Where |
| --- | --- | --- | --- |
| [`runepact`](https://crates.io/crates/runepact) 0.1.0 ([source](https://github.com/signalsandsorcery/runepact-contract)) | The contract for a song with scenes | Reads `soundtrack.json`: the places, their layers, and the bridges between them. It refuses one that makes no sense. | [`src/song.rs`](src/song.rs) |
| [`wayfinder-music`](https://crates.io/crates/wayfinder-music) 0.2.0 ([source](https://github.com/signalsandsorcery/wayfinder-interactive-music)) | The music director | Decides on which frame a place is left, which bridge follows, and where the next place begins. Turns the danger dial into the layers it moves. | [`src/score.rs`](src/score.rs) |
| [`orrery-time`](https://crates.io/crates/orrery-time) 0.4.1 ([source](https://github.com/signalsandsorcery/orrery-musical-time)) | Musical time | Says on which frame a bar begins, at any tempo and in 7/8 as well. | [`src/song.rs`](src/song.rs) |
| [`leyline-audio-graph`](https://crates.io/crates/leyline-audio-graph) 0.6.0 ([source](https://github.com/signalsandsorcery/leyline-audio-graph)) | An audio graph | Runs 20 layers, four filters with echoes and a limiter in the right order, and delivers each cue early enough to be **heard** on its frame. | [`src/graph.rs`](src/graph.rs) |
| [`cantrips`](https://crates.io/crates/cantrips) 0.6.0 ([source](https://github.com/signalsandsorcery/cantrips-audio-dsp)) | Sampler, filter, echo, limiter | Plays the layers and lets them ring on, gives each place its air, and keeps the whole below the ceiling. | [`src/mix.rs`](src/mix.rs) |
| [`scriptorium-codec`](https://crates.io/crates/scriptorium-codec) 0.3.0 ([source](https://github.com/signalsandsorcery/scriptorium-audio-media)) | Audio files | Reads the song's sounds, and writes them and a whole walk to WAV files. | [`src/song.rs`](src/song.rs) |
| [`aethergate`](https://crates.io/crates/aethergate) 0.2.0 ([source](https://github.com/signalsandsorcery/aethergate-audio-platform)) | The audio callback | Is the one interface the engine is written for. It also runs the engine with no device, for WAV files and tests. | [`src/engine.rs`](src/engine.rs) |
| [`aethergate-cpal`](https://crates.io/crates/aethergate-cpal) 0.2.0 ([source](https://github.com/signalsandsorcery/aethergate-audio-platform)) | Loudspeakers on a computer | Plays the engine on Windows, macOS and Linux. | [`src/main.rs`](src/main.rs) |
| [`aethergate-web`](https://crates.io/crates/aethergate-web) 0.2.0 ([source](https://github.com/signalsandsorcery/aethergate-audio-platform)) | Loudspeakers in a browser | Plays the same engine in a web page. | [`web/src/lib.rs`](web/src/lib.rs) |
| [`runecraft-core`](https://crates.io/crates/runecraft-core) 0.4.1 ([source](https://github.com/signalsandsorcery/runecraft-audio-core)) | A queue with no lock | Carries the cues of the second mixer, the one without a graph, that the self-test holds against the graph. | [`src/plain.rs`](src/plain.rs) |
| [`runecraft-rt`](https://crates.io/crates/runecraft-rt) 0.4.1 ([source](https://github.com/signalsandsorcery/runecraft-audio-core)) | A guard for the audio thread | Stops the program if the audio callback ever asks for memory. | [`src/main.rs`](src/main.rs) |

`runepact` reads JSON with `serde` and `serde_json`. They are not ours, and they are the only other libraries that this
blueprint brings into the page.

### The app's own part

- **The game:** the map, walking, the wolf, and whose music should play: [`src/world.rs`](src/world.rs). It knows nothing of
  sound, so a game of your own can take its place.
- **The music:** its notes in [`src/music.rs`](src/music.rs), and its instruments from plain arithmetic in
  [`src/sound.rs`](src/sound.rs).
- **A wish that waits.** The director is asked for a new place only when the bar is about to come, because it cannot take a
  request back, and version 0.1.0 drops one that is made on a bridge. The countdown is worked out here too:
  [`src/score.rs`](src/score.rs). Both are candidates for `wayfinder-music`.
- **Dials that move smoothly:** the graph says when a dial turns and for how long, and each part does the moving:
  `Dial` in [`src/mix.rs`](src/mix.rs).
- **Running an engine inside a browser's audio thread, and the clock of what is heard**:
  [`web/src/lib.rs`](web/src/lib.rs) and the shared page scripts. A candidate for `aethergate-web`.

More on these under [Gaps](README.md#gaps). To build it step by step, read the [tutorial](TUTORIAL.md).

## Run it

From the repository root (see the [root README](../../README.md) for what to install):

```sh
cargo run --release -p adaptive-soundtrack                          # walk about in a terminal
cargo run --release -p adaptive-soundtrack -- --render walk.wav     # a walk through all places; no audio device needed
cargo run --release -p adaptive-soundtrack -- --tour "keep:9 camp:12 camp:10!" --render walk.wav --replace
cargo run --release -p adaptive-soundtrack -- --self-test           # no audio device needed
```

A file that is there already is left alone; `--replace` writes over it.

While it plays, type a letter and Enter: `c`, `f`, `r` and `k` walk to the camp, the forest, the ravine and the keep, `w`
wakes the wolf or calls it off, `p` pauses, `q` quits. In a tour each word is a place and how many seconds you stay, and `!`
wakes the wolf there.

It plays on Windows, macOS and Linux through the system's default output device.

### Your own music

```sh
cargo run --release -p adaptive-soundtrack -- --export song         # soundtrack.json and 20 WAV files
cargo run --release -p adaptive-soundtrack -- --folder song         # play what is in the folder
```

Replace a WAV file, or change `soundtrack.json`: another tempo, another number of layers, `beat` where it says `bar`, a
crossfade in place of a bridge. Up to eight places with eight layers each are played. A layer whose role is `danger` is
silent until the wolf comes. The map needs places with the names `camp`, `forest`, `ravine` and `keep`.

The web page plays the app's own music only. **Songs made with Signals & Sorcery Studio (`.sasplay`) cannot be opened
here:** see [Gaps](README.md#gaps).

## Run it in a browser

[`web/`](web/) is the same engine in a web page, and the best way to use it.

```sh
rustup target add wasm32-unknown-unknown        # once
cargo run --release -p adaptive-soundtrack-web  # writes web/dist/adaptive-soundtrack.html
```

The result is one HTML file of about 1.1 MB with everything in it. Put it on any web host that serves `https`, or
double-click it. It loads nothing from anywhere and sends nothing.

- Press Play, then tap anywhere on the map, or lead the walker with a finger. The names of the places are buttons.
- Space plays and pauses, the arrow keys walk, `1` to `4` go to a place, `W` wakes the wolf.

| Browser | Checked |
| --- | --- |
| Chrome 159 on macOS | All of `test.html`, and playing from a double-clicked file |
| WebKit 26 on macOS (Playwright's build, not the Safari app) | All of `test.html`, and playing from a double-clicked file |
| Firefox, Safari itself, Edge, a real phone | Not yet. If a browser refuses the sound, the page says so. |

### How the page works

The engine runs in an AudioWorklet, as in [blueprint 05](../05-all-platform-drum-machine/README.md#how-the-page-works),
with the same shared parts from [`crates/blueprint-web`](../../crates/blueprint-web/).

**The music is composed on the page's thread.** It starts the same WebAssembly module a second time, makes the 20 sounds
there (in about a second on an Apple laptop) and hands them over in pieces. The map lives in that second module too.

**Both halves of the graph run on the audio thread.** `leyline-audio-graph` has a control half and an audio half. In a
worklet there is one thread, so the control half takes its turn right before each block, inside the browser's audio
callback. There it asks for no memory and frees none. What the graph gives back is freed between two callbacks, when a
press on the page reaches the worklet as a message.

Compiled to WebAssembly, a test graph gave the same samples as on a computer, bit for bit over 20 seconds. That was
compared in Node. In the browsers of the table above the whole page runs on the graph.

**The volume slider is [Glyphwork](https://github.com/signalsandsorcery/glyphwork-audio-ui)'s,** our component for audio
controls. A double press sets it back, and a screen reader speaks its value.

**What you see is what you hear.** The engine reports each beginning with its frame. The page draws from that and the
browser's own clock, so a ring beats when the drum is at the loudspeaker.

### The page's proof

`cargo test` runs the worklet's functions natively under the guarded allocator, for two minutes with 30 wishes and the dial
in motion. A callback that asks for memory or frees any ends the test at once.

The build also writes `web/dist/test.html`, the same page with one more button. It works the real page and measures what
the worklet put out; the loudspeaker stays silent.

| Check | What it proves |
| --- | --- |
| Exact frames | At 48 and 44.1 kHz, with a click for each sound: every place and bridge is heard on the frame the page is told, and a bar, a bridge and a round are as long as arithmetic says. |
| The page | Play, a tap on a place, the countdown, the bridge, the place, a change of mind, the arrow keys, the wolf, Space. |
| After a lock | If the browser stops the sound, the page shows it, and one press begins again. |
| Speed | A minute of the fullest music takes about 1 % of one core in Chrome, on an Apple laptop. |

## How it works

```text
 the game         control side                             audio thread (the device's callback)
 ────────         ────────────                             ───────────────────────────────────
 World ─ wish ──► Score ──► cues, each with its frame ───► graph: layers ► air ► out ──► device
       ─ danger ► (director)                                 │
                      ▲                                      │
                      └──────── frames rendered so far ◄─────┘
```

1. **The game says two things:** which place it is in, and how near the wolf is. It says them whenever it likes.
2. **The control side looks a tenth of a second ahead.** It lets the director decide everything up to there, and sends each
   decision with the frame it is for. So it does not matter exactly when the control side runs.
3. **A wish is kept to the last moment.** Only when the bar lies within that tenth of a second does the director hear of it.
4. **A layer is one long note** of the `cantrips` sampler. When it is stopped, it rings on under the bridge.
5. **The graph counts back.** The limiter looks 5 ms ahead, which makes the sound late. A cue says when it should be heard,
   and the graph gives it to its layer that much earlier.

| File | What it holds | Crates |
| --- | --- | --- |
| [`src/world.rs`](src/world.rs) | The map, walking, the wolf | |
| [`soundtrack.json`](soundtrack.json) | The song: places, layers, bridges | |
| [`src/song.rs`](src/song.rs) | Reading a song | `runepact`, `scriptorium-codec`, `orrery-time`, `wayfinder-music` |
| [`src/score.rs`](src/score.rs) | What plays when | `wayfinder-music`, `orrery-time` |
| [`src/mix.rs`](src/mix.rs) | A layer, the air of a place, the way out | `cantrips` |
| [`src/plan.rs`](src/plan.rs) | Which parts a song needs | |
| [`src/graph.rs`](src/graph.rs) | The mixer as a graph | `leyline-audio-graph` |
| [`src/plain.rs`](src/plain.rs) | The same mixer by hand | `runecraft-core` |
| [`src/engine.rs`](src/engine.rs) | The control side and the audio side | `aethergate` |
| [`src/music.rs`](src/music.rs), [`src/sound.rs`](src/sound.rs) | The notes, the instruments | `scriptorium-codec` |
| [`src/selftest.rs`](src/selftest.rs) | The headless checks | `aethergate` (offline), `blueprint-testkit` |
| [`src/main.rs`](src/main.rs) | The terminal, the real device, the WAV files | `aethergate-cpal`, `runecraft-rt` |
| [`web/`](web/) | The web page | `aethergate-web` |

### A decision worth copying

**Ask late.** The obvious way is to tell the director at once, and then to take it back when the listener turns round. The
other way is to keep the wish in the app until the last moment. Then nothing ever has to be taken back, and there is no
wrong moment for a new wish. It costs one line of arithmetic: which bar comes next.

## The self-test

`--self-test` builds the same engine, renders with no device and checks what came out. It prints one line per check and
exits 0 only if all pass. `cargo test` runs it too.

**Its role among the blueprints:** this one tests the join between a director, a graph and a sampler. Wishes compete within
one bar, and the result has to be heard on the right frame, natively and inside a browser's audio thread. No other blueprint
tests that.

| Scenario | What it proves |
| --- | --- |
| On the frame | Every file is one click. In three minutes with 30 wishes each click is on the frame that was reported and announced, and all of them are bars, counted with whole numbers. **The deliberate break:** one bridge of four clicks a single frame late, and the same check has to notice. |
| A thousand changes of mind | Wishes at any time, also on bridges and right before a bar: no bar is cut, and the director leaves on the frame that the app counted. |
| No click | With a steady tone in every layer, five changes and the danger dial make no step larger than the tones' own. |
| Danger | The layer is silent without danger, half as loud at half, and goes again. |
| Pause | Silence, and then the music goes on bit for bit, over the next change too. |
| The music | The 20 files are the same on every platform. Each place is below the ceiling, and danger adds to it. |
| Two mixers | The graph gives the same sound as the same parts called by hand, and blocks of any size give the same samples. |
| Allocations | Two minutes of walking about ask for no memory, on either side of the engine. The audio callback frees none either. |

## Gaps

What this app needed and does not have. The first part is for the crates' owners, the second is the app's own limits.

| Gap | What the app does instead |
| --- | --- |
| `wayfinder-music` 0.1.0 answers a request that is made while a bridge plays with "Ok", and drops it. Its main branch has answered with an error since 24 December 2026; the next release brings that. | [`src/score.rs`](src/score.rs) keeps the wish and asks when the bridge is over. |
| `wayfinder-music` 0.1.0 cannot take a request back, and does not say on which frame a place will be left. | The same file asks at the last moment and works the frame out itself. The self-test holds the two against each other. |
| Songs from Studio (`.sasplay`) cannot be opened: the crates that read the present format are not on crates.io. `runepact` 0.1.0 reads the first draft of it, a manifest with loose files. | The app has a song of its own in that first form. |
| That form has no tempo for a bridge. | A bridge is played in the tempo of the place it leads to. |
| No published crate plays a file from the disk while it is read. | The whole song is in memory: 71 MB. |
| `cantrips` has a filter but nothing that moves it smoothly. | The filter is worked out again every 32 frames while it moves. |
| `aethergate-web` has no worklet that runs a `Process`, no way to hand it a file's samples, and no clock for what is heard. | [`crates/blueprint-web`](../../crates/blueprint-web/) and `web/src/lib.rs`. |

| Limit | Why |
| --- | --- |
| The web page cannot open a folder with a song of your own. | The terminal can. A page would first need a way to choose twenty files that is not a chore. |
| A place that you enter is heard for at least one bar, even if you leave at once. | The next change needs a bar to end on. |
| If the browser gives the sound to another app, the music begins again and does not go on. | The audio thread has the only copy of it. |

## License

MIT. See [LICENSE](../../LICENSE).
