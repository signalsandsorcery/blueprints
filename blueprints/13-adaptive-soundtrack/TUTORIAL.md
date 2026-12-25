# Build an adaptive soundtrack in eleven steps

Each step adds one component and ends with something you can hear or see. The code is the app's own, cut to the lines that
matter; `// …` stands for lines left out. The commands run the finished app, so you need not type the code to hear a step.
Run them from the repository root. The [root README](../../README.md) says what to install.

The words used here: a **frame** is one sample of every channel, 48 000 of them a second. A **place** has music that repeats
until you leave. A **bridge** is one bar that leads from one place to the next. The **callback** is the function the audio
device calls whenever it needs the next frames.

## Step 1: a song on paper

Component: [`runepact`](https://crates.io/crates/runepact), the contract for a song with scenes.

A song that changes is more than a sound file: it has places, layers that play together, and ways from one place to another.
That is written down in [`soundtrack.json`](soundtrack.json). The crate reads it and refuses one that makes no sense, such
as a bridge to a place that does not exist.

From [`src/song.rs`](src/song.rs):

```rust
let manifest = SasplayManifest::parse_and_validate(manifest).map_err(|e| e.to_string())?;
```

**See it.** Write the song to a folder and look inside:

```sh
cargo run --release -p adaptive-soundtrack -- --export song
```

## Step 2: its sounds

Component: [`scriptorium-codec`](https://crates.io/crates/scriptorium-codec), audio files.

Each layer and each bridge is a WAV file. A header says how the samples are stored, and after that they become plain numbers:

From [`src/song.rs`](src/song.rs):

```rust
let header = parse_header(&mut SliceSource(bytes)).map_err(|e| e.to_string())?;
// …
decode_frames(&header.format, samples, &mut outs);
```

**Hear it.** Open `song/forest-tune.wav` and `song/forest-pulse.wav` in any player. Alone they are parts. Then play the
folder and type `f` and Enter:

```sh
cargo run --release -p adaptive-soundtrack -- --folder song
```

## Step 3: where a bar begins

Component: [`orrery-time`](https://crates.io/crates/orrery-time), musical time.

Music may only change on a bar, so the app has to know the frame of every bar. A tempo map says it, for 4/4 at 84 beats a
minute and for 7/8 at 120. It counts in ticks, which divide every common note evenly, so nothing drifts.

From [`src/song.rs`](src/song.rs):

```rust
let map = TempoMap::new(
    rate,
    &[TempoChange::from_bpm(0, place.bpm)],
    &[MeterChange::new(0, beats, note)],
);
```

**See it.** This prints when each place begins, and when it will be left. In the keep a bar is 1.75 seconds long:

```sh
cargo run --release -p adaptive-soundtrack -- --tour "keep:8 camp:6" --render walk.wav
```

## Step 4: a director

Component: [`wayfinder-music`](https://crates.io/crates/wayfinder-music), the music director.

You walk into the forest in the middle of a bar. What now? The director finishes the bar, plays the bridge, and starts the
forest on the frame after it. It makes no sound. It gives a list of what to start and stop, each with its frame.

The app gives it the places, the bridges and the ways between them:

From [`src/song.rs`](src/song.rs):

```rust
kind: match way.by {
    Ok(bridge) => TransitionKind::Bridge(BridgeId(bridge as u32)),
    Err(crossfade_frames) => TransitionKind::Crossfade { crossfade_frames },
},
```

And it asks late. The wish stays in the app until the bar is about to come, so you can turn round until then:

From [`src/score.rs`](src/score.rs):

```rust
Some((leaving, ask)) if ask <= to => {
    // Right before the bar. The wish becomes an order, and the director decides up to the bar at once.
    self.step(ask - 1, &mut take);
```

**Hear it.** Type `k`, and right after it `c`, before you have arrived. Then `k` alone:

```sh
cargo run --release -p adaptive-soundtrack
```

## Step 5: parts that sound

Component: [`cantrips`](https://crates.io/crates/cantrips), sampler, filter, echo and limiter.

A layer is one long note of a sampler. When it is stopped, it does not break off: its release lets it ring on under the
bridge.

From [`src/mix.rs`](src/mix.rs):

```rust
envelope: Envelope {
    release_ms: (plan.tail * 1_000.0) as f32,
    ..Envelope::GATE
},
```

Every place has air of its own: a filter that opens with danger, and an echo that falls between the beats. At the end a
limiter keeps the sum below the ceiling.

From [`src/mix.rs`](src/mix.rs):

```rust
self.echo.process_block(left, right);
```

**Hear it.** The camp without danger, and then with it. Listen to the strings: they get brighter as the heartbeat comes in.

```sh
cargo run --release -p adaptive-soundtrack -- --tour "camp:10 camp:14!" --render wolf.wav
```

## Step 6: a graph

Component: [`leyline-audio-graph`](https://crates.io/crates/leyline-audio-graph), an audio graph.

Twenty layers, four places with air, one way out: somebody has to run them in the right order and add them up. You say what
is joined to what.

From [`src/graph.rs`](src/graph.rs):

```rust
graph.add(node, Part::Layer(voice.plan));
graph.connect(node.port(0), id(plan::air(voice.place)).port(0));
graph.connect_sends(node.port(0));
```

The best part is time. The limiter looks ahead, so the sound comes out 5 ms late. The app does not count with that. It says
when a cue should be **heard**, and the graph works back:

From [`src/engine.rs`](src/engine.rs):

```rust
let (node, at) = (NodeId(u128::from(node)), Time::Heard(at));
```

**See it.** The self-test plays a song in which every file is one click, and finds each click on its frame:

```sh
cargo run --release -p adaptive-soundtrack -- --self-test
```

## Step 7: the same by hand

Component: [`runecraft-core`](https://crates.io/crates/runecraft-core), a queue with no lock.

Is the graph right? The app has a second mixer that calls the same parts one after another. Its cues travel to the audio
thread through a ring that neither side ever waits for.

From [`src/plain.rs`](src/plain.rs):

```rust
let (producer, consumer) = ring(ORDERS);
```

This mixer has to know what the graph knew by itself: the order, the sums, and by how much the way out is late.

From [`src/plain.rs`](src/plain.rs):

```rust
let end = self.frame + desk.out.latency() as u64;
```

**Hear it,** or rather: hear no difference.

```sh
cargo run --release -p adaptive-soundtrack -- --plain
```

## Step 8: the callback

Component: [`aethergate`](https://crates.io/crates/aethergate), the audio callback.

The engine implements one trait, `Process`: prepare for a sample rate, then fill each block. It does not know what calls it.
So the same engine runs with no device, as fast as it can:

From [`src/engine.rs`](src/engine.rs):

```rust
let renderer = Offline::new(rate, 2, max_frames, process);
```

**Hear it.** A walk through all places as a WAV file, written in a second or two:

```sh
cargo run --release -p adaptive-soundtrack -- --render walk.wav --replace
```

## Step 9: the loudspeaker

Component: [`aethergate-cpal`](https://crates.io/crates/aethergate-cpal), loudspeakers on a computer.

It opens the default output device and runs the engine in its callback. Meanwhile the main thread moves the walker and the
wolf, and tells the engine what the map says.

From [`src/main.rs`](src/main.rs):

```rust
let stream = CpalHost::new()
    .open(&OpenRequest::new(Direction::Output), process)
```

**Hear it.** Type `w` to wake the wolf, then walk away from it with `r`:

```sh
cargo run --release -p adaptive-soundtrack
```

## Step 10: a guard

Component: [`runecraft-rt`](https://crates.io/crates/runecraft-rt), a guard for the audio thread.

Asking for memory can take long, and so can freeing it. Then the sound breaks. With this allocator installed, the program
stops at once if the callback ever does either.

From [`src/main.rs`](src/main.rs):

```rust
#[global_allocator]
static GUARD: runecraft_rt::alloc_guard::GuardedAlloc = runecraft_rt::alloc_guard::GuardedAlloc;
```

**See it.** The last lines of the self-test walk about for two minutes and count what that allocates:

```sh
cargo run --release -p adaptive-soundtrack -- --self-test
```

## Step 11: a web page

Component: [`aethergate-web`](https://crates.io/crates/aethergate-web), loudspeakers in a browser.

The browser's audio thread asks for 128 frames at a time. `WebRunner` takes the same `Process` and renders them. The control
side has no thread of its own there, so it takes its turn right before, in the same callback. That is why it must not ask
for memory or free any either:

From [`web/src/lib.rs`](web/src/lib.rs):

```rust
m.control.tick();
m.runner.render_quantum(frames);
```

**Hear it.** This writes one HTML file and prints where. Open it, press Play, and tap a place:

```sh
cargo run --release -p adaptive-soundtrack-web
```

## Where to go next

- The reasons behind the design, and the checks, are in the [README](README.md).
- What the components do not do yet, and what this app does about it, is under [Gaps](README.md#gaps).
- To put this into a game of your own, replace [`src/world.rs`](src/world.rs). The game has to call two functions: `go`, when
  the player enters a place, and `danger`, whenever that changes.
