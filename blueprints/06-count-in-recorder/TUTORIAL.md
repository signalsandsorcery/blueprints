# Build a count-in recorder in seven steps

Each step adds one component and ends with something you can hear or see. The code is the app's own, cut to the lines that
matter; `// …` stands for lines left out. The commands run the finished app, so you need not type the code to hear a step.
Run them from the repository root. The [root README](../../README.md) says what to install. Steps 3, 4, 6 and 7 use your
microphone and loudspeakers; the others need no audio device.

The words used here: a **frame** is one sample of every channel, 48 000 of them a second on most devices. A **callback** is
a function the audio device calls: the output's when it needs the next frames, the input's when it has some. The
**downbeat** is the first beat after the count-in, where the recording starts.

## Step 1: where each click falls

Component: [`orrery-time`](https://crates.io/crates/orrery-time), musical time.

At 133.7 beats a minute a beat is 21 540.763 frames. Adding up rounded beats drifts away from the tempo. The tempo map
answers for each beat from the start, so nothing adds up.

From [`src/click.rs`](src/click.rs):

```rust
let map = TempoMap::new(
    rate,
    &[TempoChange::new(0, settings.milli_bpm)],
    &[MeterChange::new(0, settings.beats_per_bar as u16, 4)],
)
// …
let frames = (0..=settings.beats())
    .map(|k| map.frame_at(k as i64 * PPQ))
    .collect();
```

**See it.** The self-test puts each click where plain arithmetic says it belongs, and compares every sample. Look for the
lines that begin with `click track`:

```sh
cargo run --release -p count-in-recorder -- --self-test
```

## Step 2: the clicks in a file

Component: [`scriptorium-codec`](https://crates.io/crates/scriptorium-codec), audio files.

One call turns lists of samples into the bytes of a WAV file. The clicks go through it now, your recording in step 7.

From [`src/main.rs`](src/main.rs):

```rust
let bytes = scriptorium_codec::encode_wav(channels, rate, scriptorium_codec::SampleFormat::I24)
```

**Hear it.** One bar of count-in and two bars more. Open the file in any player:

```sh
cargo run --release -p count-in-recorder -- --render clicks.wav --tempo 133.7
```

## Step 3: one callback plays, another listens

Component: [`aethergate`](https://crates.io/crates/aethergate), the audio callbacks.

Both sides implement the same trait. `prepare` is told the sample rate and builds the clicks for it. `process` is the
callback: the player fills a block, the capture copies one.

From [`src/engine.rs`](src/engine.rs):

```rust
impl Process for Player {
    fn prepare(&mut self, granted: &Granted) {
    // …
    fn process(&mut self, io: &mut Io<'_>) {
        io.output.fill(0.0);
        let at = io.time.device_frame;
```

`device_frame` counts the frames of this device. The capture keeps it with every block, so it is known later where each
one belongs.

From [`src/engine.rs`](src/engine.rs):

```rust
impl Process for Capture {
    fn prepare(&mut self, _: &Granted) {}
    // …
        if io.time.lost_frames > 0 {
```

`lost_frames` is the device's own word on what it could not deliver. The app counts it and does not hide it.

**See it.** The self-test joins the two with a simulated cable. The take must equal the clicks, sample for sample. Look
for `aligned take`:

```sh
cargo run --release -p count-in-recorder -- --self-test
```

## Step 4: a real microphone and real loudspeakers

Component: [`aethergate-cpal`](https://crates.io/crates/aethergate-cpal), Windows, macOS and Linux.

Open the default input and the default output and give each its half. The input comes first, so it is already running when
the first click sounds. The app opens the microphone only for `--microphone`; without it, the same callback gets a
[made-up input](../../crates/blueprint-testkit/src/made_up_input.rs) that sings.

From [`src/main.rs`](src/main.rs):

```rust
host.open(&OpenRequest::new(Direction::Input), Box::new(capture))
// …
let output = host
    .open(&OpenRequest::new(Direction::Output), Box::new(player))
```

**Hear it.** Four clicks count you in, then it records two bars. Your system may ask whether the terminal may use the
microphone. Nothing is written to disk yet:

```sh
cargo run --release -p count-in-recorder -- --microphone
```

## Step 5: bring the sound out, and never wait

Component: [`runecraft-core`](https://crates.io/crates/runecraft-core), a queue with no lock.

The input's callback must hand its frames to the rest of the program without ever waiting for it. A ring has one writer,
one reader, a fixed size and no lock. A second one carries the time of every output call.

From [`src/engine.rs`](src/engine.rs):

```rust
let (stamps, out_stamps) = ring(OUTPUT_STAMPS);
let (blocks, in_blocks) = ring(INPUT_BLOCKS);
```

If the ring is full, the program was too slow. The callback counts the frames and goes on, and later they become a gap of
the right length.

From [`src/engine.rs`](src/engine.rs):

```rust
if self.blocks.push(*block).is_err() {
    Counters::add(&self.counters.in_dropped_frames, n as u64);
}
```

**See it.** The self-test stops reading for 1.6 seconds on purpose. Look for `input overrun`: every dropped frame is
counted, and what comes after the gap is still in its place.

```sh
cargo run --release -p count-in-recorder -- --self-test
```

## Step 6: see the level

Component: [`cantrips`](https://crates.io/crates/cantrips), the meter.

Before you trust a recording you want to know that something arrives, and that it is not too loud. One call gives the
largest sample of a block and the average of the squares, from which the average level follows.

From [`src/recorder.rs`](src/recorder.rs):

```rust
let (peak, mean_square) =
    cantrips::meter::peak_and_mean_square(&b.samples[..frames as usize * TAKE_CHANNELS]);
```

**See it.** Clap while it runs. The numbers are in dBFS: 0 is the loudest there is, and a peak between −12 and −6 is a
good level.

```sh
cargo run --release -p count-in-recorder -- --microphone --count-in 1 --bars 4
```

## Step 7: prove it is safe, and keep the take

Component: [`runecraft-rt`](https://crates.io/crates/runecraft-rt), a guard for the audio threads.

A callback that asks the system for memory may have to wait, and a recording cannot be repeated. With this line the program
stops at once if one of the two ever does it.

From [`src/main.rs`](src/main.rs):

```rust
static GUARD: runecraft_rt::alloc_guard::GuardedAlloc = runecraft_rt::alloc_guard::GuardedAlloc;
```

The last part is the app's own. An input and an output count their frames on two different clocks, so the frames say
nothing about each other. Time does: both callbacks note when they were called. From that follows when the downbeat was
heard, and which input frame was captured then.

From [`src/recorder.rs`](src/recorder.rs):

```rust
let heard = out_line + (downbeat as f64 + f64::from(self.out.latency_frames)) * ns_out;
// …
let start = ((heard - in_line) / ns_in + f64::from(in_latency)).round();
```

**Hear it.** Play or clap along. The file begins on the downbeat, so it fits under the clicks of step 2 at the same tempo:

```sh
cargo run --release -p count-in-recorder -- --microphone --tempo 133.7 --out take.wav
```

The report at the end says how it was lined up and how far that can be trusted.

## Where to go next

- The reasons behind the design, and the checks, are in the [README](README.md).
- What the components do not do yet, and what this app does about it, is under [Gaps](README.md#gaps).
- [Blueprint 05](../05-all-platform-drum-machine/) plays instead of recording, and runs in a web page as well.
