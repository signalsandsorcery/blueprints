# Build the unbreakable recorder in eight steps

Each step adds one component and ends with something you can see. The code is the app's own, cut to the lines that matter;
`// …` stands for lines left out. The commands run the finished app, so you need not type the code to see a step. Run them from
the folder `next/`. The [root README](../../README.md) says what to install.

The words used here: a **frame** is one sample for each channel, 48 000 of them a second. The **callback** is the function the
audio device calls whenever it has the next frames. It has a few milliseconds and must not wait for anything. To **flush** is to
wait until the disk really has what was written.

## Step 1: one callback for every device

Component: [`aethergate`](https://crates.io/crates/aethergate), the audio callback.

The recorder is a `Process`. `prepare` is called once, when the device has said its rate and its channels, and may take its time.
There it makes the room that `process` needs.

From [`src/capture.rs`](src/capture.rs):

```rust
fn prepare(&mut self, granted: &Granted) {
    let most = granted.max_frames_per_call as usize;
    self.channels = vec![vec![0.0; most]; channels(granted)];
}
```

A device can lose frames, when the computer is too busy. It says how many. The take gets as much silence, and what follows stays
in time.

From [`src/capture.rs`](src/capture.rs):

```rust
tap.lost(io.time.lost_frames);
```

**See it.** The lines `lost input` of the self-test are this callback, driven by hand:

```sh
cargo run --release -p unbreakable-recorder -- --self-test
```

## Step 2: a take that survives

Component: [`scriptorium-record`](https://github.com/signalsandsorcery/scriptorium-audio-media/tree/64de8bb1f9e0d8ce391d6a4e5bc74e487c0644cd/crates/scriptorium-record), a
recorder that survives a crash.

`start` makes the files and gives two halves. The `Tap` goes to the callback and never waits. The `Writer` stays here and may take
its time.

From [`src/take.rs`](src/take.rs):

```rust
let (tap, writer) = start(disk, options).map_err(|e| e.to_string())?;
deck.record(tap)?;
```

Some twenty times a second the writer brings to the disk what has come in.

From [`src/take.rs`](src/take.rs):

```rust
match self.writer.poll() {
    Step::Idle => return None,
```

**See it.** Five seconds of an input that sings. No microphone is opened:

```sh
cargo run --release -p unbreakable-recorder -- --folder my-takes --seconds 5
```

`safe` runs a little behind `recorded`. What is called safe can no longer be lost.

## Step 3: hand it to a callback that runs already

Component: [`runecraft-core`](https://crates.io/crates/runecraft-core), a queue with no lock.

A take needs the rate of the device, and only the opened device knows it. By then the callback is running. So the take comes over
a queue with one place.

From [`src/capture.rs`](src/capture.rs):

```rust
self.tap = self.taps.pop();
```

**See it.** One second. The recording begins when the take is made, not when the device opens:

```sh
cargo run --release -p unbreakable-recorder -- --folder my-takes --seconds 1
```

## Step 4: pull the plug

Component: [`scriptorium-record`](https://github.com/signalsandsorcery/scriptorium-audio-media/tree/64de8bb1f9e0d8ce391d6a4e5bc74e487c0644cd/crates/scriptorium-record) again. Its second half
is `recover`.

`!` ends the program at once, whatever the disk is doing. Nothing is written out and nothing is closed.

From [`src/main.rs`](src/main.rs):

```rust
if line.trim() == "!" {
    std::process::abort();
}
```

The next start calls `recover`. It finishes every take in the folder that was cut off, and leaves alone what somebody is still
recording.

From [`src/take.rs`](src/take.rs):

```rust
let found = recover(disk, folder, origin)?;
```

**See it.** It pulls its own plug after five seconds. The second line says what is left:

```sh
cargo run --release -p unbreakable-recorder -- --folder my-takes --pull 5
cargo run --release -p unbreakable-recorder -- --folder my-takes --look
```

## Step 5: is there any sound?

Component: [`cantrips`](https://github.com/signalsandsorcery/cantrips-audio-dsp/tree/7b56e3a5dd43ae0b6cbf5ff5623dccac33933b03/crates/cantrips),
a meter.

The meter runs in the callback, where the sound is.

From [`src/capture.rs`](src/capture.rs):

```rust
let (peak, _) = cantrips::meter::peak_and_mean_square(heard);
```

**See it.** The input that sings is at -12.1 dB:

```sh
cargo run --release -p unbreakable-recorder -- --folder my-takes --seconds 2
```

## Step 6: a real input

Component: [`aethergate-cpal`](https://crates.io/crates/aethergate-cpal), a microphone.

The same callback goes to the default input of the computer.

From [`src/main.rs`](src/main.rs):

```rust
.open(&OpenRequest::new(Direction::Input), process)
```

**Hear it.** This one opens your microphone. Enter stops, and the last line names the file:

```sh
cargo run --release -p unbreakable-recorder -- --folder my-takes --microphone
```

## Step 7: is it what came in?

Component: [`scriptorium-codec`](https://github.com/signalsandsorcery/scriptorium-audio-media/tree/64de8bb1f9e0d8ce391d6a4e5bc74e487c0644cd/crates/scriptorium-codec), which
reads WAV files.

The self-test opens the finished takes as any other program would, and compares every sample with the input's.

From [`src/selftest.rs`](src/selftest.rs):

```rust
let file = scriptorium_codec::decode(bytes, 2).map_err(|e| format!("not a WAV: {e:?}"))?;
```

```sh
cargo run --release -p unbreakable-recorder -- --self-test
```

## Step 8: no memory in the callback

Component: [`runecraft-rt`](https://crates.io/crates/runecraft-rt), a guard for the audio thread.

With this allocator the program stops at once if the callback ever asks for memory.

From [`src/main.rs`](src/main.rs):

```rust
#[global_allocator]
static GUARD: runecraft_rt::alloc_guard::GuardedAlloc = runecraft_rt::alloc_guard::GuardedAlloc;
```

The self-test counts it, too. It also pulls the plug of a simulated disk at every single operation, and ends real recorders on
the real one:

```sh
cargo run --release -p unbreakable-recorder -- --self-test
```

## Where to go next

- The reasons behind the design, and the checks, are in the [README](README.md).
- What the components do not do yet, and what this app does about it, is under [Gaps](README.md#gaps).
- For 32-bit float files set `format` in [`src/take.rs`](src/take.rs). Then a level above full scale is not cut off.
