# Build a mixer in seven steps

Each step adds one component and ends with something you can hear or see. The code is the app's own, cut to the lines that
matter; `// …` stands for lines left out. Run the commands from the folder [`next/`](../). The [root README](../../README.md) says
what to install.

The words used here: a **frame** is one sample of every channel. The **callback** is the function the audio device calls
whenever it needs the next frames. A **node** is one part of the graph, such as a track or an echo.

## Step 1: a strip

Component: [`cantrips`](https://github.com/signalsandsorcery/cantrips-audio-dsp/tree/b5a6abf9b870975451c5b6f2e52d2167bf1e9650/crates/cantrips), small effects that work on plain buffers.

A strip is a fader, then the pan, then a meter. Each is a processor that is called with the next frames. Set a new value and
it glides there by itself.

From [`src/graph.rs`](src/graph.rs):

```rust
let _ = strip.fader.process(&mut [&mut *mono]);
```

**See it.** The eight strips as they are set:

```sh
cargo run --release -p mixer
```

## Step 2: connect the nodes

Component: [`leyline-audio-graph`](https://crates.io/crates/leyline-audio-graph), an audio graph.

You say which nodes there are and what is connected. The graph finds the order, adds up what arrives at the same input, and
keeps every way through it equally late. An empty insert is no node at all: the track goes straight to its strip.

From [`src/graph.rs`](src/graph.rs):

```rust
match settings.strips[number].insert {
    Insert::Nothing => graph.connect(track.port(0), strip.port(0)),
```

To exchange an effect, describe everything again and publish it. The graph asks each node whether it is still the same. Only
an insert with another effect says no, and that one is faded over.

From [`src/graph.rs`](src/graph.rs):

```rust
match (self, older) {
    (Part::Insert(new), Part::Insert(old)) => new == old,
    _ => true,
}
```

**Prove it.** Sixty exchanges, and the other tracks do not lose a sample:

```sh
cargo run --release -p mixer -- --self-test
```

## Step 3: one engine, with or without a device

Component: [`aethergate`](https://crates.io/crates/aethergate), the audio callback.

The engine is written for one interface. A device calls it, and so does the offline renderer, as fast as the computer can.
So a program with no loudspeaker can prove what you would hear.

From [`src/engine.rs`](src/engine.rs):

```rust
let (process, arrives) = deferred(fades);
let renderer = Offline::new(rate, 2, max_frames, process);
```

**Prove it.** Every check in the list runs on this renderer:

```sh
cargo run --release -p mixer -- --self-test
```

## Step 4: write it to a file

Component: [`scriptorium-codec`](https://crates.io/crates/scriptorium-codec), WAV files.

The offline renderer gives plain samples. One call makes a WAV file with 24 bits a sample of them.

From [`src/main.rs`](src/main.rs):

```rust
let bytes = scriptorium_codec::encode_wav(&sides, RATE, scriptorium_codec::SampleFormat::I24)
```

**Hear it.** Open the file in any player:

```sh
cargo run --release -p mixer -- --render mix.wav
```

## Step 5: out of the loudspeaker

Component: [`aethergate-cpal`](https://crates.io/crates/aethergate-cpal), Windows, macOS and Linux.

Opening the device calls `prepare` once, with the rate that was granted. There the engine is built, and its control side is
sent back.

From [`src/main.rs`](src/main.rs):

```rust
let stream = CpalHost::new()
    .open(&OpenRequest::new(Direction::Output), process)
```

**Hear it.** Three of the eight tracks:

```sh
cargo run --release -p mixer -- --play --solo kick,bass,keys
```

## Step 6: prove that the callback asks for no memory

Component: [`runecraft-rt`](https://crates.io/crates/runecraft-rt), a guard for the audio thread.

A callback must never ask for memory, because that can take long. The guard sees every request in the program, and stops it
at one from the callback.

From [`src/main.rs`](src/main.rs):

```rust
static GUARD: runecraft_rt::alloc_guard::GuardedAlloc = runecraft_rt::alloc_guard::GuardedAlloc;
```

**Prove it.** The last check of the self-test counts the requests while knobs and effects change:

```sh
cargo run --release -p mixer -- --self-test
```

## Step 7: faders in a browser

Component: [`aethergate-web`](https://crates.io/crates/aethergate-web), loudspeakers in a browser.

The same engine runs as WebAssembly on the browser's audio thread. The page writes the eight strips and then says that they
count.

From [`web/src/lib.rs`](web/src/lib.rs):

```rust
pub extern "C" fn apply(master: f32) {
    with(|m| {
        m.draft.master_db = master;
        m.control.set(&m.draft);
```

**Prove it.** Build the page and open it:

```sh
cargo run --release -p mixer-web
```

It writes `28-mixer/web/dist/mixer.html`. Press Play and move a fader: its meter follows. Beside it is `test.html`, the
same page with a button that works the controls and reports. A test calls the same functions in the order the page does
and counts that the callback asks for no memory:

```sh
cargo test --release -p mixer-web
```

## Where to go from here

- **Another effect:** add it to `Insert` in [`src/settings.rs`](src/settings.rs) and to `Effect` in
  [`src/graph.rs`](src/graph.rs).
- **Your own tracks:** `Control::load` takes any eight sounds of the same length.
