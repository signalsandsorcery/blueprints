# Build tracks from disk in eight steps

Each step adds one component and ends with something you can hear or see. The code is the app's own, cut to the lines that
matter; `// …` stands for lines left out. The commands run the finished app, so you need not type the code to hear a step.
Run them from the folder `next/`. The [root README](../../README.md) says what to install.

The words used here: a **frame** is one sample, 48 000 of them a second in the demo. The **callback** is the function the audio
device calls whenever it needs the next frames. It has a few milliseconds and must not wait for anything. A disk can take much
longer than that.

## Step 1: find the sound in a file

Component: [`scriptorium-codec`](https://github.com/signalsandsorcery/scriptorium-audio-media/tree/f2d5139b9c338bce6f1a287b4546b2123a31b673/crates/scriptorium-codec), audio files.

An hour of sound is hundreds of megabytes. Its header is a few dozen bytes, and it says all that is needed to begin: the sample
rate, the channels, the length, and where in the file each frame is.

From [`src/track.rs`](src/track.rs):

```rust
let header = parse_header(file).map_err(|e| format!("{name}: {e}"))?;
```

**See it.** The app lists its tracks and their lengths before it plays:

```sh
cargo run --release -p tracks-from-disk -- --for 1 --render one.wav
```

## Step 2: play it while it is read

Component: [`scriptorium-stream`](https://github.com/signalsandsorcery/scriptorium-audio-media/tree/f2d5139b9c338bce6f1a287b4546b2123a31b673/crates/scriptorium-stream), a file that plays while it is read.

`stream` turns the file into two halves with two seconds of sound between them. The `Reader` goes to the callback and never waits.
The `Feeder` goes to another thread and may take its time.

From [`src/track.rs`](src/track.rs):

```rust
let (reader, feeder) = stream(file, config).map_err(|e| format!("{name}: {e}"))?;
```

One thread is enough for all tracks. Each feeder says how much it needs the next read, and `next_up` picks the one that needs it
most.

From [`src/feeding.rs`](src/feeding.rs):

```rust
let needs = self.tracks.iter_mut().enumerate();
next_up(needs.map(|(track, (_, feeder))| match asked(track) {
    true => feeder.need(),
```

**Hear it.** Ten seconds from the end of the hour. Nothing before it is read:

```sh
cargo run --release -p tracks-from-disk -- --at 59:50 --render end.wav
```

## Step 3: one callback for every device

Component: [`aethergate`](https://crates.io/crates/aethergate), the audio callback.

A device asks for the next frames again and again. The app answers through one trait, `Process`, and does not know which device
it is. The same trait runs in the tests with no device at all.

From [`src/engine.rs`](src/engine.rs):

```rust
fn process(&mut self, io: &mut Io<'_>) {
    if self.shared.granted.load(Ordering::Relaxed) == self.rate {
        self.fill(io.output, io.channels.max(1));
    } else {
        io.output.fill(0.0);
    }
}
```

**See it.** The self-test runs this callback for several minutes of sound, in a few seconds:

```sh
cargo run --release -p tracks-from-disk -- --self-test
```

## Step 4: tell the callback what to do

Component: [`runecraft-core`](https://crates.io/crates/runecraft-core), a queue with no lock.

You press a key on one thread, and the sound is made on another. An order goes over in a ring: one side puts it in, the other
takes it out, and neither ever waits.

From [`src/engine.rs`](src/engine.rs):

```rust
while let Some(order) = self.orders.pop() {
    self.obey(order);
}
```

A second ring carries back where in the song it is.

**Hear it.** The song begins at its second key, because the order to go there was in the ring before the first frame:

```sh
cargo run --release -p tracks-from-disk -- --at 1:16.8 --render key.wav
```

## Step 5: jump together

Component: [`cantrips`](https://github.com/signalsandsorcery/cantrips-audio-dsp/tree/7b56e3a5dd43ae0b6cbf5ff5623dccac33933b03/crates/cantrips), a join.

If each track went to the new place at once, each would come in when the disk has got round to it. So first all of them prepare the
place, while the old one plays on. Only when the last one has it do they go.

From [`src/engine.rs`](src/engine.rs):

```rust
let place = self.jump.map(|jump| self.before(jump.to));
let together = place.is_some_and(|place| self.prepared(place));
```

Going there would be a click, so the sound falls and rises again in 5 ms each. `Join` gives the height for every frame.

From [`src/engine.rs`](src/engine.rs):

```rust
let gain = match self.edge {
    Edge::None => break,
    Edge::Rises(left) => self.join.gain((left - n) as i64),
    Edge::Falls(left, _) => 1.0 - self.join.gain((left - n) as i64),
};
```

**Hear it.** The rise ends on the frame you asked for, so the note that begins there is whole:

```sh
cargo run --release -p tracks-from-disk -- --at 10:00 --for 5 --render jump.wav
```

## Step 6: loudspeakers

Component: [`aethergate-cpal`](https://crates.io/crates/aethergate-cpal), loudspeakers on a computer.

The engine goes to the device, and the feeders go to a thread of their own.

From [`src/main.rs`](src/main.rs):

```rust
let disk = std::thread::spawn(move || feeding.run(|error| eprintln!("{error}")));
```

**Hear it.** Type `42:10` and Enter, and it goes there. `q` quits:

```sh
cargo run --release -p tracks-from-disk
```

## Step 7: prove that the callback is clean

Component: [`runecraft-rt`](https://crates.io/crates/runecraft-rt), a guard for the audio thread.

Asking for memory can take as long as a disk. With this allocator the program stops at once if the callback ever does it.

From [`src/main.rs`](src/main.rs):

```rust
#[global_allocator]
static GUARD: runecraft_rt::alloc_guard::GuardedAlloc = runecraft_rt::alloc_guard::GuardedAlloc;
```

**See it.** The last lines of the self-test count what was asked for in 40 seconds with a hand on every control:

```sh
cargo run --release -p tracks-from-disk -- --self-test
```

## Step 8: the same engine in a browser

Component: [`aethergate-web`](https://crates.io/crates/aethergate-web), sound in a browser.

The browser's audio thread asks for 128 frames at a time. `WebRunner` takes the same engine and renders them.

From [`web/src/lib.rs`](web/src/lib.rs):

```rust
runner: WebRunner::new(process, m.rate, 2, MAX_FRAMES as u32),
```

That thread cannot read a file. So the feeder's file is one whose bytes arrive in pieces. After each block the engine says which
piece it needs next, and the page reads it.

From [`web/src/lib.rs`](web/src/lib.rs):

```rust
if let Some(wanted) = pieces.and_then(|pieces| pieces.wanted()) {
```

**Hear it.** This writes one HTML file and prints where. Open it, press Play, and make the disk slow:

```sh
cargo run --release -p tracks-from-disk-web
```

## Make it yours

- Give each track a fader. [Blueprint 28](../../blueprints/28-mixer/README.md) has them, and its engine takes a sum like this one.
- Let the tracks begin at different places in the song: a line needs its own offset in `Line::place`.
- Change `AHEAD_SECONDS` in [`src/track.rs`](src/track.rs) to 0.5 and run the self-test. It says how long the disk may hang then.
