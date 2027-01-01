# Build a slow-downer in ten steps

Each step adds one component and ends with something you can hear or see. The code is the app's own, cut to the lines that
matter; `// …` stands for lines left out. The commands run the finished app, so you need not type the code to hear a step.
Run them from the repository root. The [root README](../../README.md) says what to install.

The words used here: a **frame** is one sample of every channel, 48 000 of them a second in the demo. The **callback** is
the function the audio device calls whenever it needs the next frames.

## Step 1: a song in memory

Component: [`scriptorium-codec`](https://crates.io/crates/scriptorium-codec), audio files.

The header says where the sound is and how it is stored. After that any stretch of it can be decoded.

From [`src/song.rs`](src/song.rs):

```rust
let header = parse_header(&mut SliceSource(&bytes)).map_err(|e| e.to_string())?;
```

The song tells `cantrips` how to read it, with three short functions. This is the one that matters:

From [`src/song.rs`](src/song.rs):

```rust
fn channel(&self, index: usize) -> Option<&[f32]> {
    self.channels.get(index).map(Vec::as_slice)
}
```

**Hear it.** With no file named, the app makes a solo. This writes it as it is:

```sh
cargo run --release -p slow-downer -- --speed 100 --render solo.wav
```

## Step 2: slower, at the same pitch

Component: [`cantrips`](https://github.com/signalsandsorcery/cantrips-audio-dsp/tree/7b56e3a5dd43ae0b6cbf5ff5623dccac33933b03/crates/cantrips), the time-stretch.

Turn a record slower and it gets lower. `Stretch` copies short pieces of the song instead and lets them overlap, so the
waves keep their length. It reads the whole song and fills a few frames at a time.

From [`src/engine.rs`](src/engine.rs):

```rust
stretch: Stretch::new(rate),
```

The speed can be set at any moment. It changes how far apart the pieces begin, and nothing else.

From [`src/engine.rs`](src/engine.rs):

```rust
Order::Speed(speed) => self.stretch.set_speed(speed),
```

**Hear it.** Half the speed, twice as long, the same notes:

```sh
cargo run --release -p slow-downer -- --speed 50 --render slow.wav
```

## Step 3: another pitch, at the same speed

Component: [`cantrips`](https://github.com/signalsandsorcery/cantrips-audio-dsp/tree/7b56e3a5dd43ae0b6cbf5ff5623dccac33933b03/crates/cantrips) again, its pitch.

To go higher, `Stretch` makes the song longer first and then reads it faster, so it ends as long as it was. It wants a ratio:
2 is an octave. A knob says semitones, so the app multiplies.

From [`src/engine.rs`](src/engine.rs):

```rust
let up = (0..semitones.unsigned_abs() % 12).fold(1.0, |ratio, _| ratio * HALF_STEP);
```

**Hear it.** Three semitones higher, and as fast as before:

```sh
cargo run --release -p slow-downer -- --speed 100 --pitch 3 --render higher.wav
```

## Step 4: the hard part, again and again

Component: [`cantrips`](https://github.com/signalsandsorcery/cantrips-audio-dsp/tree/7b56e3a5dd43ae0b6cbf5ff5623dccac33933b03/crates/cantrips) again, its loop.

You drag by hand, so a part never ends where it fits. `Stretch` repeats the part and joins its end to its beginning: in the
last 10 ms of each round it fades in what comes before the part. When the part begins again the change is over, and its first
note is whole.

From [`src/engine.rs`](src/engine.rs):

```rust
self.stretch.set_loop(match self.join {
    Join::Smooth => self.part,
```

**Hear it.** The hard bar of the solo at half the speed, four times:

```sh
cargo run --release -p slow-downer -- --run --speed 50 --render bar.wav
```

## Step 5: a little faster each time

Component: [`cantrips`](https://github.com/signalsandsorcery/cantrips-audio-dsp/tree/7b56e3a5dd43ae0b6cbf5ff5623dccac33933b03/crates/cantrips) again. When to get faster is the app's own part.

How does the app know that a new round has begun? Every 64 frames it looks where in the song it is. If that is further back than
before, it went round:

From [`src/engine.rs`](src/engine.rs):

```rust
if at < self.last {
    self.next_round();
```

And then it can be a little faster:

From [`src/engine.rs`](src/engine.rs):

```rust
let next = ((speed + step) * 1000.0).round() / 1000.0;
self.stretch.set_speed(next.min(goal));
```

**Hear it.** The same bar, from half the speed up to the full one:

```sh
cargo run --release -p slow-downer -- --run --speed 50 --faster 10 --rounds 7 --render practice.wav
```

## Step 6: one engine for every device

Component: [`aethergate`](https://crates.io/crates/aethergate), the audio callback.

The engine implements one trait, `Process`. It does not know what calls it: a loudspeaker, a browser or the self-test.

From [`src/engine.rs`](src/engine.rs):

```rust
fn process(&mut self, io: &mut Io<'_>) {
```

Devices ask for blocks of different sizes. The engine always works in steps of 64 frames, so the same orders give the same
samples everywhere.

**See it.** The lines that begin with `block sizes` play the same bar in blocks of 1, 7, 31, 128, 255 and 256 frames, and compare
every sample:

```sh
cargo run --release -p slow-downer -- --self-test
```

## Step 7: orders to a thread that must not wait

Component: [`runecraft-core`](https://crates.io/crates/runecraft-core), a queue with no lock.

You turn the knob on one thread, and the sound is made on another that may never wait. A ring carries the orders there, and
a second one carries back where in the song it is.

From [`src/engine.rs`](src/engine.rs):

```rust
let (order, orders) = ring::<Order>(ORDERS);
let (report, reports) = ring::<Report>(REPORTS);
```

**See it.** The lines that begin with `hands` jump, turn and move the part forty times while it plays, and look for a click:

```sh
cargo run --release -p slow-downer -- --self-test
```

## Step 8: the loudspeaker

Component: [`aethergate-cpal`](https://crates.io/crates/aethergate-cpal), loudspeakers on a computer.

The device is asked for the song's own sample rate, because the app does not convert it.

From [`src/main.rs`](src/main.rs):

```rust
request.rate = Want::Prefer(rate);
```

**Hear it.** Take your instrument:

```sh
cargo run --release -p slow-downer -- --run --speed 50 --faster 5
```

## Step 9: a guard

Component: [`runecraft-rt`](https://crates.io/crates/runecraft-rt), a guard for the audio thread.

Asking for memory can take long, and then the sound breaks. With this allocator installed, the program stops at once if the
callback ever does it.

From [`src/main.rs`](src/main.rs):

```rust
#[global_allocator]
static GUARD: runecraft_rt::alloc_guard::GuardedAlloc = runecraft_rt::alloc_guard::GuardedAlloc;
```

**See it.** The lines that begin with `allocations` count for a minute with a hand on every control:

```sh
cargo run --release -p slow-downer -- --self-test
```

## Step 10: a web page

Component: [`aethergate-web`](https://crates.io/crates/aethergate-web), loudspeakers in a browser.

The browser's audio thread asks for 128 frames at a time. `WebRunner` takes the same `Process` and renders them.

From [`web/src/lib.rs`](web/src/lib.rs):

```rust
let runner = WebRunner::new(process, sample_rate, 2, MAX_FRAMES);
```

The page starts the module a second time to read files, so reading does not hold up the sound.

From [`web/src/lib.rs`](web/src/lib.rs):

```rust
song.push([&m.piece[0][..frames], &m.piece[1][..frames]]);
```

**Hear it.** This writes one HTML file and prints where. Open it, press Play, and drag across a few notes:

```sh
cargo run --release -p slow-downer-web
```

## Where to go next

- The reasons behind the design, and the checks, are in the [README](README.md).
- What the components do not do yet, and what this app does about it, is under [Gaps](README.md#gaps).
- To let it get slower again after a mistake, change `next_round` in [`src/engine.rs`](src/engine.rs). Nothing else has to
  change.
