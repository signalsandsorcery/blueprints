# Build a pedalboard in nine steps

Each step is about one component and ends with something you can hear or see. The code is the app's own, cut to the lines that
matter; `// …` stands for lines left out. The commands run the finished app, so you need not type the code to hear a step.
Run them from the repository root. The [root README](../../README.md) says what to install.

The words used here: a **frame** is one sample of every channel, 48 000 of them a second. A **node** is a box in an audio
graph that sound goes through. The **callback** is the function the audio device calls whenever it needs the next frames.

## Step 1: four effects in boxes

Component: [`cantrips`](https://github.com/signalsandsorcery/cantrips-audio-dsp/tree/7b56e3a5dd43ae0b6cbf5ff5623dccac33933b03/crates/cantrips), effects.

A compressor, a drive, an equalizer and an echo have one thing in common here: they change a left and a right buffer in
place. So each fits into the same box.

From [`src/pedal.rs`](src/pedal.rs):

```rust
Effect::Squeeze(compressor) => compressor.process(&mut [left, right]).ok(),
Effect::Drive(processor) => processor.process(&mut [left, right]).ok(),
Effect::Tone(equalizer) => equalizer.process(&mut [left, right]).ok(),
```

The switch on the box fades between the sound and the effect:

From [`src/pedal.rs`](src/pedal.rs):

```rust
*sample = dry * (1.0 - open(n)) + *sample * open(n);
```

**Hear it.** One pedal alone, at two settings:

```sh
cargo run --release -p pedalboard -- lead --order drive --set drive.drive=10
cargo run --release -p pedalboard -- lead --order drive --set drive.drive=40
```

## Step 2: cables

Component: [`leyline-audio-graph`](https://crates.io/crates/leyline-audio-graph), an audio graph.

Each pedal becomes a node, and each cable a connection. An order is nothing but a list of connections:

From [`src/board.rs`](src/board.rs):

```rust
Some(from) => graph.connect(from.port(0), to.port(0)),
```

**Hear it.** The echo after the drive, and then before it. Before it, the repeats are clipped together with the next notes:

```sh
cargo run --release -p pedalboard -- lead --order drive,echo
cargo run --release -p pedalboard -- lead --order echo,drive
```

## Step 3: another order while it sounds

Component: [`leyline-audio-graph`](https://crates.io/crates/leyline-audio-graph) again.

A new order is a new graph, and the audio thread takes it over at the start of a block:

From [`src/engine.rs`](src/engine.rs):

```rust
let plan = self.graph.publish(graph, When::Asap);
```

A pedal must not begin afresh there. `leyline` keeps a node's state if its identity is the same and the new node says that it
fits the old one:

From [`src/board.rs`](src/board.rs):

```rust
(Part::Pedal(kind, _), Part::Pedal(old, _)) => kind == old,
```

Old cables fade out while new ones fade in. If the echo goes from behind the drive to before it, the two would form a circle.
So the app lifts the pedal first, and puts it down when the cables have faded:

From [`src/engine.rs`](src/engine.rs):

```rust
board::next(&self.now, &self.wanted)
```

**Hear it.** Every four seconds the last pedal goes to the front:

```sh
cargo run --release -p pedalboard -- lead --turns
```

## Step 4: a sound to play through it

Component: [`scriptorium-codec`](https://crates.io/crates/scriptorium-codec), audio files.

The header of a file says where the sound is and how it is stored. After that any stretch of it can be decoded.

From [`src/sound.rs`](src/sound.rs):

```rust
let header = parse_header(&mut SliceSource(&bytes)).map_err(|e| e.to_string())?;
```

**Hear it.** With a recording of your own:

```sh
cargo run --release -p pedalboard -- guitar.wav
```

## Step 5: to a thread that must not wait

Component: [`runecraft-core`](https://crates.io/crates/runecraft-core), a queue with no lock.

You press Play on one thread, and the sound is made on another that may never wait. A ring carries it there:

From [`src/engine.rs`](src/engine.rs):

```rust
let (order, orders) = ring::<Order>(WAITING);
```

**Hear it.** The chords, with a longer echo:

```sh
cargo run --release -p pedalboard -- chords --set echo.time=600
```

## Step 6: the callback

Component: [`aethergate`](https://crates.io/crates/aethergate), the audio callback.

The engine implements one trait, `Process`. It does not know what calls it: a loudspeaker, a browser, or a program that
writes a file as fast as it can.

From [`src/engine.rs`](src/engine.rs):

```rust
fn process(&mut self, io: &mut Io<'_>) {
```

**Hear it.** One round as a WAV file, made with no audio device:

```sh
cargo run --release -p pedalboard -- chords --save chords.wav
```

## Step 7: the loudspeaker

Component: [`aethergate-cpal`](https://crates.io/crates/aethergate-cpal), loudspeakers on a computer.

It opens the default output device and runs the engine in its callback.

From [`src/main.rs`](src/main.rs):

```rust
let stream = CpalHost::new()
    .open(&OpenRequest::new(Direction::Output), process)
```

**Hear it.**

```sh
cargo run --release -p pedalboard -- picking
```

## Step 8: a guard

Component: [`runecraft-rt`](https://crates.io/crates/runecraft-rt), a guard for the audio thread.

Asking for memory can take long, and so can freeing it. Then the sound breaks. With this allocator installed, the program
stops at once if the callback ever does either.

From [`src/main.rs`](src/main.rs):

```rust
#[global_allocator]
static GUARD: runecraft_rt::alloc_guard::GuardedAlloc = runecraft_rt::alloc_guard::GuardedAlloc;
```

**See it.** The last lines of the self-test move pedals for a minute and count what that allocates:

```sh
cargo run --release -p pedalboard -- --self-test
```

## Step 9: a web page

Component: [`aethergate-web`](https://crates.io/crates/aethergate-web), loudspeakers in a browser.

The browser's audio thread asks for 128 frames at a time. `WebRunner` takes the same `Process` and renders them.

From [`web/src/lib.rs`](web/src/lib.rs):

```rust
let runner = WebRunner::new(process, sample_rate, 2, MAX_FRAMES);
```

**Hear it.** This writes one HTML file and prints where. Open it, press Play, and carry the echo to the front:

```sh
cargo run --release -p pedalboard-web
```

## Where to go next

- The reasons behind the design, and the checks, are in the [README](README.md).
- What the components do not do yet, and what this app does about it, is under [Gaps](README.md#gaps).
- A fifth pedal is one more entry in [`src/pedal.rs`](src/pedal.rs): a name, its knobs, and the effect in the box.
