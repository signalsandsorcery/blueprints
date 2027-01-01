# Blueprint 08: the pedalboard

Four guitar pedals in a row: Squeeze, Drive, Tone and Echo. Drag one to another place while the music plays, and hear why the
order matters. Nothing clicks, and an echo goes on ringing while you carry its pedal. It is built only from Signals & Sorcery
crates.

- Three riffs come with it. Your own WAV and AIFF files up to 20 minutes, at any sample rate.
- **The echo before the drive** clips its repeats together with the next notes. **After it** they stay clear. One press each.
- **Every knob glides**, and a pedal that is switched off lets the sound through unchanged.
- Your files stay on your device, and are never changed.
- The audio callback never allocates. The app would stop if it did.

## The formula

Effects + audio graph + audio files + audio callback + loudspeakers + lock-free queue + **the app's own part** = a
pedalboard to play with. Every component is a Rust crate that you can use in your own app.

| Component | It gives | What it does here | Where |
| --- | --- | --- | --- |
| [`cantrips`](https://crates.io/crates/cantrips) 0.6.0 ([source](https://github.com/signalsandsorcery/cantrips-audio-dsp)) | Effects, a sampler and a limiter | Is in each of the four pedals, repeats the riff, and keeps the sum below full level. | [`src/pedal.rs`](src/pedal.rs), [`src/engine.rs`](src/engine.rs) |
| [`leyline-audio-graph`](https://crates.io/crates/leyline-audio-graph) 0.6.0 ([source](https://github.com/signalsandsorcery/leyline-audio-graph)) | An audio graph | Runs the pedals in the order of the cables, fades each cable that changes, and keeps what a pedal has heard. | [`src/board.rs`](src/board.rs) |
| [`scriptorium-codec`](https://crates.io/crates/scriptorium-codec) 0.3.0 ([source](https://github.com/signalsandsorcery/scriptorium-audio-media)) | Audio files | Reads WAV and AIFF a quarter of a second at a time, so that a page can draw in between, and writes the result. | [`src/sound.rs`](src/sound.rs), [`src/main.rs`](src/main.rs) |
| [`aethergate`](https://crates.io/crates/aethergate) 0.2.0 ([source](https://github.com/signalsandsorcery/aethergate-audio-platform)) | The audio callback | Is the one interface the engine is written for. It also runs the engine with no device, for WAV files and tests. | [`src/engine.rs`](src/engine.rs) |
| [`aethergate-cpal`](https://crates.io/crates/aethergate-cpal) 0.2.0 ([source](https://github.com/signalsandsorcery/aethergate-audio-platform)) | Loudspeakers on a computer | Plays the engine on Windows, macOS and Linux. | [`src/main.rs`](src/main.rs) |
| [`aethergate-web`](https://crates.io/crates/aethergate-web) 0.2.0 ([source](https://github.com/signalsandsorcery/aethergate-audio-platform)) | Loudspeakers in a browser | Plays the same engine in a web page. | [`web/src/lib.rs`](web/src/lib.rs) |
| [`runecraft-core`](https://crates.io/crates/runecraft-core) 0.4.1 ([source](https://github.com/signalsandsorcery/runecraft-audio-core)) | A queue with no lock | Carries Play, Stop and sounds to the audio thread, and back where in the sound it is. | [`src/engine.rs`](src/engine.rs) |
| [`runecraft-rt`](https://crates.io/crates/runecraft-rt) 0.4.1 ([source](https://github.com/signalsandsorcery/runecraft-audio-core)) | A guard for the audio thread | Stops the program if the audio callback ever asks for memory. | [`src/main.rs`](src/main.rs) |

### The app's own part

- **Lifting a pedal before it is put down**, so that a new order never needs a cable that goes round in a circle:
  [`src/board.rs`](src/board.rs).
- **What a pedal is:** which knobs it has, what they do to its effect, and a switch that fades:
  [`src/pedal.rs`](src/pedal.rs).
- **Three riffs** on plucked strings, from plain arithmetic: [`src/demo.rs`](src/demo.rs).
- **Running an engine inside a browser's audio thread, the clock of what is heard, and handing sounds to it**:
  [`web/src/lib.rs`](web/src/lib.rs) and the shared page scripts. A candidate for `aethergate-web`.

To build it step by step, read the [tutorial](TUTORIAL.md).

## Run it

From the repository root (see the [root README](../../README.md) for what to install):

```sh
cargo run --release -p pedalboard                                            # the lead riff through all four pedals
cargo run --release -p pedalboard -- lead --turns                            # every four seconds a pedal goes to the front
cargo run --release -p pedalboard -- guitar.wav --order echo,drive --set drive.level=-20
cargo run --release -p pedalboard -- chords --save out.wav                   # no audio device needed
cargo run --release -p pedalboard -- --self-test                             # no audio device needed
```

A file that is there already is left alone; `--replace` writes over it.

It plays on Windows, macOS and Linux through the system's default output device.

## Run it in a browser

[`web/`](web/) is the same engine with pedals to drag.

```sh
rustup target add wasm32-unknown-unknown     # once
cargo run --release -p pedalboard-web        # writes web/dist/pedalboard.html
```

The result is one HTML file of about 1.2 MB with everything in it. Put it on any web host that serves `https`, or
double-click it. It loads nothing from anywhere and sends nothing.

- Drag a pedal by its name, or move it one place with its arrows. While you carry it, you hear the board without it.
- Press **On** to switch a pedal. The keys 1 to 4 do the same, counted from the left. Space plays and stops.
- Press a slider twice to set it back. The page remembers your board. **Start over** sets all of it back, and
  **Undo** takes back the last change, Start over too, up to 200 of them.
- **Save** gives the sound once through the board as it stands, as a WAV file with 24 bits at the sound's own sample rate, and
  two seconds more for an echo to ring out. The volume is not in it. As with `--save` in a terminal, the cables are in
  before the sound begins. When you press Play for the first time they fade in with its first notes.

| Browser | Checked |
| --- | --- |
| Chrome 159 on macOS | All of `test.html`, and playing from a double-clicked file |
| WebKit 26 on macOS (Playwright's build, not the Safari app) | All of `test.html`, and playing from a double-clicked file |
| Firefox, Safari itself, Edge, a real phone | Not yet. If a browser refuses the sound, the page says so. |

### How the page works

The engine runs in an AudioWorklet, as in
[blueprint 05](../../blueprints/05-all-platform-drum-machine/README.md#how-the-page-works), with the same shared parts from
[`crates/blueprint-web`](../../crates/blueprint-web/).

**A new order asks for memory**, because a new graph is built. The page therefore sends it as a message, which the browser
handles between two callbacks. The same goes for its second step.

**The sliders are [Glyphwork](https://github.com/signalsandsorcery/glyphwork-audio-ui)'s,** our component for audio controls.
A double press sets one back, and a screen reader speaks its value with the unit.

### The page's proof

`cargo test` runs the worklet's functions natively under the guarded allocator: no allocation in a minute. The build also
writes `web/dist/test.html`, the same page with one more button. It works the real page and measures what the worklet put
out; the loudspeaker stays silent.

## How it works

```text
 control thread                             audio thread (the device's callback)
 ──────────────                             ───────────────────────────────────
 file ──► Sound ──► Control ─── ring ────►  sampler voice, repeating
 knobs, order ─────►       ─── leyline ──►       │
                                                 ▼
                                            pedal ──► pedal ──► pedal ──► pedal ──► limiter ──► device
```

1. **Each pedal is a node of the graph.** Its identity stays the same wherever it stands, so `leyline` keeps its state: the
   echo's repeats, the compressor's level.
2. **A new order is a new graph.** `leyline` fades the old cables out and the new ones in, over 10 ms, while the pedals run
   once and not twice.
3. **It takes two steps.** First the pedals that are in the way are lifted off, as few as possible. When their cables have
   faded, they are put down where they belong. In between they run on with no input, so an echo does not forget.
4. **The switch is a crossfade of 5 ms** around the effect. A pedal that is off costs nothing and changes no sample.
5. **Knobs travel through `leyline`** to their node. The effects of `cantrips` glide to the new value.

| File | What it holds | Crates |
| --- | --- | --- |
| [`src/pedal.rs`](src/pedal.rs) | The four pedals and their knobs | `cantrips` |
| [`src/board.rs`](src/board.rs) | The graph, and the steps to a new order | `leyline-audio-graph`, `cantrips` |
| [`src/engine.rs`](src/engine.rs) | The control side, the audio side and the queues between them | `cantrips`, `runecraft-core`, `aethergate` |
| [`src/sound.rs`](src/sound.rs) | Reading files, a sound in memory | `scriptorium-codec`, `cantrips` |
| [`src/demo.rs`](src/demo.rs) | Three riffs | |
| [`src/selftest.rs`](src/selftest.rs) | The headless checks | `aethergate` (offline), `blueprint-testkit` |
| [`src/main.rs`](src/main.rs) | The terminal, the real device, the WAV file | `aethergate-cpal`, `runecraft-rt`, `scriptorium-codec` |
| [`web/`](web/) | The web page | `aethergate-web` |

### A decision worth copying

**Do as the hand does.** To change two places at once, a graph would need old and new cables together, and for a moment they
can form a circle. A hand cannot do that either: it lifts the pedal first. Two simple steps are easier to get right than one
clever one, and you hear them as one.

## The self-test

`--self-test` builds the same engine, renders with no device and checks what came out. It prints one line per check and
exits 0 only if all pass. `cargo test` runs it too.

**Its role among the blueprints:** this one tests a graph whose nodes change places while they sound and keep their state. No
other blueprint tests that. **The deliberate break** is in the first scenario: the same two hundred orders with all cables
changed in one step click, and that has to be noticed.

| Scenario | What it proves |
| --- | --- |
| Moving | Two hundred new orders while a tone sounds, some before the last one is finished. No step in the sound is larger than half as much again as in boards that stand still, and no cable is cut. |
| The echo | Moved between a note and its repeats, it still repeats it, to −80 dB. |
| The order | The graph sounds like the pedals called by hand one after the other, bit for bit, in four orders. The echo before the drive is another sound than after it. |
| Hands | 300 turns of a knob, and switches, make no click. With every pedal off the sound goes through bit for bit. |
| Loud | With every knob at its end it stays below full level. |
| Block sizes | Blocks of 128, 256 and ragged sizes give the same audio, bit for bit. |
| The riffs | A fingerprint of the three. |
| Allocations | A minute with hands on everything allocates nothing in the callback. |

## Gaps

What this app needed and does not have. The first part is for the crates' owners, the second is the app's own limits.

| Gap | What the app does instead |
| --- | --- |
| `leyline-audio-graph` 0.2.0 cuts a cable with no fade if the order is turned round in one step. The smallest case: two nodes, `A → B`, and then `B → A` in one `publish`. The old cable would close a circle with the new one, so it is cut. `PlanInfo::cut_connections` says so. | Two steps: [`src/board.rs`](src/board.rs). The self-test takes the one step as its break. |
| `aethergate-web` has no input, so you cannot plug in your guitar. | A riff or a file. |
| `aethergate-web` has no worklet that runs a `Process`, no way to hand it a sound's samples, and no clock for what is heard. | [`crates/blueprint-web`](../../crates/blueprint-web/) and `web/src/lib.rs`. |
| No crate reads a file in pieces into memory. | `Reader` and `Sound` in `sound.rs`, much as in blueprint 03. |
| No crate has a switch around an effect that fades. | `Pedal::pass` in `pedal.rs`. |
| `scriptorium-codec` 0.1.0 reads WAV and AIFF, not FLAC, MP3 or AAC. | Other files are refused by name. |

| Limit | Why |
| --- | --- |
| In the page a file can have at most 1 GiB. | The page asks for the size first, so a larger file is never read. |
| Four pedals, one of each. | They are enough to hear what an order does. |
| No amplifier and no loudspeaker cabinet. | A recording with a real one, or the Tone pedal after the drive, comes close. |
| Of files with more than two channels, the first two are used. | They are the front left and right. A true mixdown needs the file's channel layout. |

## License

MIT. See [LICENSE](../../LICENSE).
