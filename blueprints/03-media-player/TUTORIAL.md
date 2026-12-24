# Build a media player in seven steps

Each step adds one component and ends with something you can hear or see. The code is the app's own, cut to the lines that
matter; `// …` stands for lines left out. The commands run the finished app, so you need not type the code to hear a step.
Run them from the repository root. The [root README](../../README.md) says what to install.

The words used here: a **frame** is one sample of every channel, 48 000 of them a second on most devices. The **callback**
is the function the audio device calls whenever it needs the next frames.

## Step 1: read a file

Component: [`scriptorium-codec`](https://crates.io/crates/scriptorium-codec), audio files.

The header says where the sound is and how it is stored. After that any stretch of it can be decoded, so the app takes a
quarter of a second at a time and can do other work in between.

From [`src/track.rs`](src/track.rs):

```rust
let header = parse_header(&mut SliceSource(&bytes)).map_err(|e| e.to_string())?;
```

Each piece goes into two channels of plain numbers:

From [`src/track.rs`](src/track.rs):

```rust
decode_frames(
    &self.header.format,
    self.bytes.get(from..from + count * size)?,
    outs,
);
```

**See it.** With no file named, the app makes three. It prints what it read, and `--render` writes them as one file:

```sh
cargo run --release -p media-player -- --render all.wav
```

## Step 2: a file is one long note

Component: [`cantrips`](https://crates.io/crates/cantrips), the sampler.

A sampler plays a recorded sound from an exact frame, at the right speed whatever its sample rate. A drum hit and a
symphony are the same to it. So a file that plays is one note, and `region` says from which of its frames.

From [`src/engine.rs`](src/engine.rs):

```rust
let note = Note {
    gain: cue.gain,
    region: Region {
        start: self.from,
        end: None,
    },
    one_shot: true,
    ..Note::DEFAULT
};
```

**A jump** is a second note at the new place while the first one fades. Both fades have the same length and shape, so one
rises exactly as the other falls and there is no click.

From [`src/engine.rs`](src/engine.rs):

```rust
const FADES: SamplerConfig = SamplerConfig {
    edge_fade_ms: FADE_MS,
    steal_fade_ms: FADE_MS,
```

**No gap** needs no fade at all. The app works out the frame on which the file is over, and starts the next note there:

From [`src/engine.rs`](src/engine.rs):

```rust
let due = self.due().saturating_sub(self.frame);
if due >= frames as u64 {
    break;
}
self.turn(due as usize);
```

**Hear it.** The first two pieces are one recording, cut in the middle of a chord. Try to hear where, at 0:19. Then type
`s 5`, `s 12` and `l 5 7`, each with Enter:

```sh
cargo run --release -p media-player
```

## Step 3: the callback

Component: [`aethergate`](https://crates.io/crates/aethergate), the audio callback.

The engine implements one trait, `Process`: prepare for a sample rate, then fill each block. It does not know what calls it.

From [`src/engine.rs`](src/engine.rs):

```rust
fn process(&mut self, io: &mut Io<'_>) {
```

So the same engine runs with no device, as fast as it can:

From [`src/engine.rs`](src/engine.rs):

```rust
let renderer = Offline::new(rate, 2, max_frames, process);
```

**See it.** That is how the self-test compares the output with the files, sample by sample:

```sh
cargo run --release -p media-player -- --self-test
```

## Step 4: orders to a thread that must not wait

Component: [`runecraft-core`](https://crates.io/crates/runecraft-core), a queue with no lock.

You press a key on one thread, and the sound is made on another that may never wait for the first. A ring carries the
orders, and a second one carries back what plays from which frame on.

From [`src/engine.rs`](src/engine.rs):

```rust
let (order, orders) = ring::<Order>(ORDERS);
let (report, reports) = ring::<Report>(REPORTS);
```

A whole file fits into an order, because only a handle to it travels. The control side keeps a handle as well. So when the
audio thread lets go of a file, no memory is freed there. The control side does that later:

From [`src/engine.rs`](src/engine.rs):

```rust
// One handle left is this one.
self.leaving.retain(|track| Arc::strong_count(track) > 1);
```

**Hear it.** Name some files of your own, and type `n`, `b` and `p` while they play:

```sh
cargo run --release -p media-player -- one.wav two.wav
```

## Step 5: the loudspeaker

Component: [`aethergate-cpal`](https://crates.io/crates/aethergate-cpal), loudspeakers on a computer.

It opens the default output device and runs the engine in its callback. If the device changes, it can grant another sample
rate; then a new engine arrives through the same channel.

From [`src/main.rs`](src/main.rs):

```rust
let stream = CpalHost::new()
    .open(&OpenRequest::new(Direction::Output), process)
```

**Hear it.** The same files, all equally loud:

```sh
cargo run --release -p media-player -- --even
```

## Step 6: a guard

Component: [`runecraft-rt`](https://crates.io/crates/runecraft-rt), a guard for the audio thread.

Asking for memory can take long, and then the sound breaks. With this allocator installed, the program stops at once if the
callback ever does it.

From [`src/main.rs`](src/main.rs):

```rust
#[global_allocator]
static GUARD: runecraft_rt::alloc_guard::GuardedAlloc = runecraft_rt::alloc_guard::GuardedAlloc;
```

**See it.** The last lines of the self-test give a minute of orders and count what they allocate:

```sh
cargo run --release -p media-player -- --self-test
```

## Step 7: a web page

Component: [`aethergate-web`](https://crates.io/crates/aethergate-web), loudspeakers in a browser.

The browser's audio thread asks for 128 frames at a time. `WebRunner` takes the same `Process` and renders them.

From [`web/src/lib.rs`](web/src/lib.rs):

```rust
let runner = WebRunner::new(process, sample_rate, 2, MAX_FRAMES);
```

The page starts the module a second time to read files, so decoding does not hold up the sound. The samples arrive on the
audio thread in pieces and are only copied:

From [`web/src/lib.rs`](web/src/lib.rs):

```rust
let frames = frames.min(PIECE);
track.push([&m.piece[0][..frames], &m.piece[1][..frames]]);
```

**Hear it.** This writes one HTML file and prints where. Open it, press Play, and drag across the wave:

```sh
cargo run --release -p media-player-web
```

## Where to go next

- The reasons behind the design, and the checks, are in the [README](README.md).
- What the components do not do yet, and what this app does about it, is under [Gaps](README.md#gaps).
- To play another kind of file, make a `Track` from it in [`src/track.rs`](src/track.rs). Nothing else has to change.
