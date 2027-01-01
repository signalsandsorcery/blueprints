# Build the box

[Blueprint 05](../05-all-platform-drum-machine/TUTORIAL.md) builds a drum machine step by step. This one takes it as it is
and makes a thing of it that works alone. Each step ends with something you can hear or see. The code is the app's own, cut
to the lines that matter; `// …` stands for lines left out. Run the commands from the repository root. The
[root README](../../README.md) says what to install.

The words used here: a **frame** is one sample of every channel, 48 000 of them a second on most devices. The **callback**
is the function the sound card calls whenever it needs the next frames.

## Step 1: it plays when it is switched on

Component: [`aethergate-cpal`](https://crates.io/crates/aethergate-cpal), the loudspeakers.

There is nobody to press Play and no window to say what is wrong. So the program looks up what it played last, or takes the
first beat, and starts. If it cannot remember, it says so and plays all the same.

From [`src/main.rs`](src/main.rs):

```rust
let state = before.unwrap_or_default();
say(state);
let mut machine = Machine::new(CpalHost::new(), Settings::default(), state);
```

Then it goes round a loop a hundred times a second. It takes a key if there is one, and gives the engine its next notes.
When the keyboard is gone, it just goes on.

From [`src/main.rs`](src/main.rs):

```rust
Err(RecvTimeoutError::Disconnected) => thread::sleep(TURN),
// …
if let Some(news) = machine.turn(started.elapsed()) {
    say(news);
}
```

**Hear it.** Type `n` and Enter for the next beat, Enter alone to stop:

```sh
cargo run --release -p the-box -- --state /tmp/box
```

## Step 2: the sound card goes and comes

Component: [`aethergate`](https://crates.io/crates/aethergate), the audio callback.

The box keeps what should be playing apart from the open sound card. When a card is opened, a new engine is made for it and
brought to where the box is.

From [`src/machine.rs`](src/machine.rs):

```rust
choose(control, state)?;
control.apply(&state.pattern())?;
if state.playing {
    control.play()?;
}
```

A stream says when its card is gone. A card can also fall silent without a word. Then the count of frames stands still.

From [`src/machine.rs`](src/machine.rs):

```rust
if self.stream.is_stopped() || self.stream.is_poisoned() {
// …
} else if now.saturating_sub(self.grew) >= STUCK {
    return Err("the device asks for no more sound".into());
}
```

Either way the box closes the card and tries once a second to open it again.

**Hear it.** Play through a USB sound card or headphones, pull the plug out and put it back:

```sh
cargo run --release -p the-box
```

## Step 3: it goes on for days

Component: [`runecraft-rt`](https://crates.io/crates/runecraft-rt), the guard.

A program that takes a little more memory with every bar plays well for an hour and fails after a week. The guard counts
every request for memory in the whole program, and it stops the program if the callback makes one.

From [`src/main.rs`](src/main.rs):

```rust
#[global_allocator]
static GUARD: runecraft_rt::alloc_guard::GuardedAlloc = runecraft_rt::alloc_guard::GuardedAlloc;
```

The test does not wait for days. It puts a pretended sound card under the box and asks it for one block after the other, as
fast as the computer can. The time the box is told is the number of blocks. While hours go by, the count must not move, and
every hit must be on its frame.

From [`src/selftest.rs`](src/selftest.rs):

```rust
let watch = AllocWatch::start();
// …
let allocations = watch.check_none();
```

**See it.** Three days:

```sh
cargo run --release -p the-box -- --self-test --hours 72
```

## The box's own part: pull the plug

No component does this one. A power cut can come while the box writes down what it plays, and then that file is lost. So
there are two, `box.a` and `box.b`, written in turn. [`src/store.rs`](src/store.rs) is all of it. After each save the other
file is next:

```rust
put(path, &text).map_err(|e| format!("{}: {e}", path.display()))?;
self.number += 1;
self.next = 1 - self.next;
```

`put` returns only when the text is on the disk and not merely on its way there. At the start the box reads both files and
takes the newer of those that are whole.

**See it.** Start the box, choose a beat, and kill it from another terminal with `pkill -9 the-box`. Start it again. Then
spoil the newer of the two files in `/tmp/box` and start it once more: it plays the beat before.

```sh
cargo run --release -p the-box -- --state /tmp/box
```
