# Build a sampler in seven steps

Each step adds one component and ends with something you can hear or see. The code is the app's own, cut to the lines that
matter; `// …` stands for lines left out. The commands run the finished app, so you need not type the code to hear a step.
Run them from the repository root. The [root README](../../README.md) says what to install.

The words used here: a **frame** is one sample of every channel, 48 000 of them a second. A **loop** is a part of the sound
that repeats while a key is held. The **callback** is the function the audio device calls whenever it needs the next frames.

## Step 1: a sound in memory

Component: [`scriptorium-codec`](https://crates.io/crates/scriptorium-codec), audio files.

The header says where the sound is and how it is stored. After that any stretch of it can be decoded.

From [`src/sound.rs`](src/sound.rs):

```rust
let header = parse_header(&mut SliceSource(&bytes)).map_err(|e| e.to_string())?;
```

The sound tells the sampler how to read it, with three short functions. This is the one that matters:

From [`src/sound.rs`](src/sound.rs):

```rust
fn channel(&self, index: usize) -> Option<&[f32]> {
    self.channels.get(index).map(Vec::as_slice)
}
```

**Hear it.** With no file named, the app makes a sound itself:

```sh
cargo run --release -p sampler -- bell
```

## Step 2: a key for every pitch

Component: [`cantrips`](https://crates.io/crates/cantrips), the sampler.

A `Note` says which key is played, and on which key the sound is as it was recorded. The sampler does the rest.

From [`src/patch.rs`](src/patch.rs):

```rust
key: f32::from(key),
root_key: self.root as f32,
cents: self.cents as f32,
```

The pool finds a free voice and plays the note on its frame:

From [`src/engine.rs`](src/engine.rs):

```rust
.note_on(NoteId(id), Arc::clone(sound), &note, offset);
```

**Hear it.** The same tune with a file of your own. `--root` is the note that was recorded, 57 for the A below middle C:

```sh
cargo run --release -p sampler -- voice.wav --root 57
```

### A loop that nobody hears

The same component repeats a part of the sound and fades the join.

From [`src/patch.rs`](src/patch.rs):

```rust
let looping = Loop {
    start: self.loop_start,
    end: self.loop_end,
    crossfade: self.crossfade,
```

Where the loop ends decides whether you hear it. The app compares the wave before both ends:

From [`src/patch.rs`](src/patch.rs):

```rust
both += 2.0 * x * y;
each += x * x + y * y;
```

and takes the end where they are most alike:

From [`src/patch.rs`](src/patch.rs):

```rust
let best = (from..=to).max_by(|a, b| score(*a).total_cmp(&score(*b)));
```

**Hear it.** First a loop at a place that was not looked for, then the same with `--find`:

```sh
cargo run --release -p sampler -- reed --loop 1 2.0003 --crossfade 0
cargo run --release -p sampler -- reed --loop 1 2.0003 --crossfade 0 --find
```

Forty keys at once are louder than a loudspeaker can be. The limiter of `cantrips` turns them down:

From [`src/engine.rs`](src/engine.rs):

```rust
let _ = self.limiter.process(&mut [&mut *l, &mut *r]);
```

## Step 3: the callback

Component: [`aethergate`](https://crates.io/crates/aethergate), the audio callback.

The engine implements one trait, `Process`. It does not know what calls it: a loudspeaker, a browser, or a program that
writes a file as fast as it can.

From [`src/engine.rs`](src/engine.rs):

```rust
fn process(&mut self, io: &mut Io<'_>) {
```

**Hear it.** The tune as a WAV file, made with no audio device:

```sh
cargo run --release -p sampler -- bell --save tune.wav
```

## Step 4: keys to a thread that must not wait

Component: [`runecraft-core`](https://crates.io/crates/runecraft-core), a queue with no lock.

You press a key on one thread, and the sound is made on another that may never wait. A ring carries the key there:

From [`src/engine.rs`](src/engine.rs):

```rust
let (order, orders) = ring::<Order>(ORDERS);
```

A new sound goes the same way. The old one is still played by notes that ring on, so it is kept until none of them is left:

From [`src/engine.rs`](src/engine.rs):

```rust
self.held.retain(|held| Arc::strong_count(held) > 1);
```

**See it.** The self-test plays with everything for a minute and measures what comes out:

```sh
cargo run --release -p sampler -- --self-test
```

## Step 5: the loudspeaker

Component: [`aethergate-cpal`](https://crates.io/crates/aethergate-cpal), loudspeakers on a computer.

It opens the default output device and runs the engine in its callback.

From [`src/main.rs`](src/main.rs):

```rust
let stream = CpalHost::new()
    .open(&OpenRequest::new(Direction::Output), process)
```

**Hear it.**

```sh
cargo run --release -p sampler -- strings
```

## Step 6: a guard

Component: [`runecraft-rt`](https://crates.io/crates/runecraft-rt), a guard for the audio thread.

Asking for memory can take long, and so can freeing it. Then the sound breaks. With this allocator installed, the program
stops at once if the callback ever does either.

From [`src/main.rs`](src/main.rs):

```rust
#[global_allocator]
static GUARD: runecraft_rt::alloc_guard::GuardedAlloc = runecraft_rt::alloc_guard::GuardedAlloc;
```

**See it.** The last lines of the self-test play for a minute and count what that allocates:

```sh
cargo run --release -p sampler -- --self-test
```

## Step 7: a web page

Component: [`aethergate-web`](https://crates.io/crates/aethergate-web), loudspeakers in a browser.

The browser's audio thread asks for 128 frames at a time. `WebRunner` takes the same `Process` and renders them.

From [`web/src/lib.rs`](web/src/lib.rs):

```rust
let runner = WebRunner::new(process, sample_rate, 2, MAX_FRAMES);
```

**The keys are [Glyphwork](https://github.com/signalsandsorcery/glyphwork-audio-ui)'s,** our controls for audio pages. They
take the mouse, several fingers, the computer's letters, and the arrows with Enter. The page gets a key and how hard it was
struck, 1 to 127, and adds what is its own: with Hold, a key stays down until it is pressed again.

From [`web/page/app.js`](web/page/app.js):

```js
onDown(key, velocity) {
  if (holding && byHand.has(key)) return up(key);
  down(key, velocity / 127);
},
onUp(key) { if (!holding) up(key); },
```

**Hear it.** This writes one HTML file and prints where. Open it, press Hold and a key, and drag the green marks:

```sh
cargo run --release -p sampler-web
```

## Where to go next

- The reasons behind the design, and the checks, are in the [README](README.md).
- What the components do not do yet, and what this app does about it, is under [Gaps](README.md#gaps).
- To let a note leave its loop and play on to the end when the key is let go, change `LoopMode::Always` in
  [`src/patch.rs`](src/patch.rs) to `LoopMode::WhileHeld`.
