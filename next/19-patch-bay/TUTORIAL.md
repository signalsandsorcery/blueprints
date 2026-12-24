# Build a patch bay in eight steps

At the end you have modules that you join with cables while they sound. Each step adds one component and ends with
something to hear or see.

The code is the app's own, cut to the lines that matter; `// …` stands for lines left out. The commands run the
finished app, so you need not type the code to hear a step. Run them from the folder `next/`. The
[root README](../../README.md) says what to install.

The words used here: a **frame** is one sample of every channel, 48 000 of them a second on most devices. A **block** is
the few hundred frames that are computed at once. The **callback** is the function the audio device calls whenever it
needs the next block. A **graph** is a set of things that make or change sound, and the connections between them.

## Before the first component: the patch

What the user sees is a list of modules and a list of cables. Keep it as exactly that, with no sound in it. Then every
rule has one place, and a refusal can be written for a person. All of it is in [`src/patch.rs`](src/patch.rs).

The one rule that takes thought is the circle. A cable from `a` to `b` closes one if there is a way from `b` to `a`
already, and that way is what the user has to be told:

```sh
cargo run --release -p patch-bay -- --render step.wav --at 1 "echo1 > echo1"
```

## Step 1: a module that makes a sound

Component: [`cantrips-synth`](https://github.com/signalsandsorcery/cantrips-audio-dsp/tree/ba08b32d1fdec4b4f10f52f405623397f75490b6/crates/cantrips-synth) at `ba08b32`, the synth kit.

The oscillator repeats one shape many times a second, and the envelope gives each hit a beginning and an end. Every knob
is a `Glide`: `turn(0)` gives the pitch for this one sample, on its way to where the knob stands.

From [`src/module.rs`](src/module.rs):

```rust
let (pitch, shape, level) = (turn(0), turn(1), turn(2));
osc.set_blend(shape);
let x = osc.tick(pitch) * envelope.tick() * level;
```

**Hear it.** The built-in patch, and at the second second a slower and higher bass:

```sh
cargo run --release -p patch-bay -- --render step.wav --at 2 "osc1 beat=4 pitch=82.4"
```

## Step 2: a module that changes a sound

Component: [`cantrips`](https://crates.io/crates/cantrips), effects.

The echo keeps the last two seconds and mixes an old moment into the present one. Another echo time is a jump to another
moment, and a jump is a click. So the repeats close, the time changes while nobody hears them, and they open again.

From [`src/module.rs`](src/module.rs):

```rust
let share = open.tick(if *time == wished { 1.0 } else { 0.0 });
if share == 0.0 {
    *time = wished;
}
```

**Hear it.** The bell's echo becomes twice as fast after three seconds:

```sh
cargo run --release -p patch-bay -- --render step.wav --at 3 "echo1 time=0.1875"
```

## Step 3: the graph

Component: [`leyline-audio-graph`](https://crates.io/crates/leyline-audio-graph), an audio graph that can change while it runs.

The graph wants to know three things of a module: its sockets, what it remembers, and how it fills a block. The answer to
one more question is why rewiring does not disturb anything: may a module that is in the old description and in the new
one keep its memory?

From [`src/module.rs`](src/module.rs):

```rust
fn compatible_with(&self, older: &Self) -> bool {
    self.0 == older.0
}
```

A patch then becomes a description, line by line:

From [`src/bay.rs`](src/bay.rs):

```rust
for (from, to) in patch.cables() {
    graph.connect_with(node(*from).port(0), node(*to).port(0), options);
}
```

**Hear it.** The bass leaves its filter for two seconds. The bell and its echo do not notice:

```sh
cargo run --release -p patch-bay -- --render step.wav --at 2 "osc1 x filter1" --at 2 "osc1 > out" --at 4 "osc1 x out" --at 4 "osc1 > filter1"
```

## Step 4: the turn

Component: [`leyline-audio-graph`](https://crates.io/crates/leyline-audio-graph), its `publish`.

No code here adds a cable to a running graph. One function, called after each change and fifty times a second, compares
the patch with what the graph was told last. If they differ, the graph gets all of it again. It works out what is new,
fades that, and the audio side takes it over between two blocks.

From [`src/bay.rs`](src/bay.rs):

```rust
let graph = describe(&next, self.told.is_some());
match self.engine.publish(graph, When::Asap).map_err(|e| e.error) {
    Ok(_) => {}
    Err(CompileError::FadeCapacity { .. } | CompileError::PlanPoolExhausted) => {
        return Ok(false);
    }
```

The second arm is for a hand that is faster than the fades. Nothing is queued: the next turn looks again.

One change needs care. Turn `filter1 > echo1` round to `echo1 > filter1`, and for 5 ms the fading cable and the new one
are a circle. The graph would cut the old one at once, and you would hear it. So the bay lets the new cable wait until the
old one has faded: read `held` in the same file.

**See it.** The checks "a thousand moves" and "turned round" are about this step:

```sh
cargo run --release -p patch-bay -- --self-test
```

## Step 5: the callback

Component: [`aethergate`](https://crates.io/crates/aethergate), the audio callback.

The device asks for a block in its own layout, and the graph fills two channels.

From [`src/bay.rs`](src/bay.rs):

```rust
self.graph
    .process(leyline::Io::new(frames, &[], &mut [&mut *l, &mut *r]));
```

The same object runs with no device, which is how the self-test and the WAV file work.

**See it.** Eight seconds of sound, made in much less:

```sh
cargo run --release -p patch-bay -- --render step.wav
```

## Step 6: loudspeakers

Component: [`aethergate-cpal`](https://crates.io/crates/aethergate-cpal), loudspeakers on a computer.

From [`src/main.rs`](src/main.rs):

```rust
let stream = CpalHost::new()
    .open(&OpenRequest::new(Direction::Output), process)
```

**Hear it.** Then type `osc1 x filter1`, and `osc1 > filter1` again:

```sh
cargo run --release -p patch-bay -- --play
```

## Step 7: a guard for the audio thread

Component: [`runecraft-rt`](https://crates.io/crates/runecraft-rt), a guard for the audio thread.

A callback that asks the system for memory can be made to wait, and then the sound crackles. A graph that changes while it
runs is where that happens easily. With the guard installed, the program stops at once if the callback ever does it.

From [`src/main.rs`](src/main.rs):

```rust
#[global_allocator]
static GUARD: runecraft_rt::alloc_guard::GuardedAlloc = runecraft_rt::alloc_guard::GuardedAlloc;
```

**See it.** The self-test marks each block it renders as a callback, so all of its rewiring runs under the guard:

```sh
cargo run --release -p patch-bay -- --self-test
```

## Step 8: an audio file

Component: [`scriptorium-codec`](https://crates.io/crates/scriptorium-codec), audio files.

From [`src/main.rs`](src/main.rs):

```rust
scriptorium_codec::encode_wav(&[&left, &right], RATE, scriptorium_codec::SampleFormat::I24)
```

**Hear it.** A patch of your own, from a file. Write these lines into `my.patch`:

```text
osc1 pitch=65.4 shape=pulse beat=4 level=0.3
osc2 pitch=98 shape=saw beat=3 level=0.2 pan=-0.5
filter1 cutoff=500 resonance=8
echo1 time=0.25 feedback=0.7
osc1 > filter1
osc2 > filter1
filter1 > echo1
echo1 > out
```

```sh
cargo run --release -p patch-bay -- --patch my.patch --render step.wav --at 4 "filter1 cutoff=3000"
```

## What to change first

- A module of your own: a line in `Kind`, its knobs, and a branch in `process`. A slow wave that opens a filter would need a
  second kind of cable: a parameter's own socket.
- A page: `Patch::allows` answers whether a cable may be let go where the mouse is, and `Patch::to_text` keeps the patch.
- A mixer: several cables that meet are added up already, so a module with a level and a pan is all it takes.
