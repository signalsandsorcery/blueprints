# Build the headless song player

Each step adds one component and ends with something you can hear or see. The code is the app's own, cut to the lines that
matter; `// …` stands for lines left out. Run the commands from the folder [`next/`](../). The
[root README](../../README.md) says what to install.

The words used here: a **frame** is one sample of every channel, 48 000 of them a second. The **callback** is the function
the sound card calls whenever it needs the next frames. A **scene** is a part of a song, such as a verse.

Make a song first:

```sh
mkdir songs
cargo run --release -p song-from-text -- 34-song-from-text/tunes/night-drive.txt -o songs/night-drive.sasplay
```

## Step 1: a song, from any of its scenes

Component: [`minstrel-engine`](https://github.com/signalsandsorcery/minstrel-audio-player/tree/d502e0e093e8730c73ac8bc7c16fd33a364181d9/crates/minstrel-engine) at `d502e0e`, the song player.

A `.sasplay` file has the audio of its scenes, the order they come in, and a transition for each way from one to another. The
engine checks all of it before a sound is heard, and says in one line what is wrong with a file.

From [`src/folder.rs`](src/folder.rs):

```rust
let bytes = fs::read(path).map_err(|e| e.to_string())?;
open_song_with(&bytes, &PHONE).map_err(|refusal| refusal.to_string())
```

`PHONE` is how large a song may be: a small computer has about as much memory as a phone.

The song can start at each step of its order, with the entrance that its artist made for that scene. That is all a player needs
to go on after a power cut. It remembers the step.

From [`src/machine.rs`](src/machine.rs):

```rust
let song = cue.song.starting_at(self.state.place);
// …
let mut process = song.start(Ending::Stop, Arc::clone(&controls));
```

**See it.** The test cuts the power in every scene, and compares every sample that is heard afterwards:

```sh
cargo run --release -p headless-sasplay-player -- --self-test
```

## Step 2: loudspeakers

Component: [`aethergate-cpal`](https://crates.io/crates/aethergate-cpal), the loudspeakers.

There is no window to say what is wrong, and nobody to read it. So no trouble ends the program. It asks a hundred times a second
what is due, and writes a line for the log if there is news.

From [`src/main.rs`](src/main.rs):

```rust
let mut machine = Machine::new(CpalHost::new(), songs.to_path_buf(), kept.clone());
// …
for line in machine.turn(started.elapsed()) {
    say(line);
}
```

**Hear it.** Type `2` and Enter for the second scene, Enter alone to stop:

```sh
cargo run --release -p headless-sasplay-player -- songs
```

## Step 3: one song after the other

Component: [`runecraft-core`](https://crates.io/crates/runecraft-core), the queue.

The callback has a few milliseconds and must not wait for anything: not for a file, and not for memory. So the next song is read
and made ready on other threads, and comes to the callback through a queue. The song that is over is not thrown away there either,
because that gives memory back. It goes back through a second queue.

From [`src/deck.rs`](src/deck.rs):

```rust
if let Err(old) = self.done.push(old) {
    self.now = Some(old);
    return;
}
// …
self.now = self.next.take();
```

A song that still plays is turned down first. Cut off in the middle it would click.

From [`src/deck.rs`](src/deck.rs):

```rust
if !old.controls.is_finished() && self.hushed < HUSH {
    // A song that is paused fades out by itself, so there is no click.
    old.controls.set_paused(true);
```

**Hear it.** Make a second song, and type `n` and Enter:

```sh
cargo run --release -p song-from-text -- 34-song-from-text/tunes/night-drive.txt -o songs/the-same-again.sasplay
cargo run --release -p headless-sasplay-player -- songs
```

## Step 4: the sound card goes and comes

Component: [`aethergate`](https://crates.io/crates/aethergate), the audio callback.

A stream says when its card is gone. A card can also fall silent without a word. Then the count of frames stands still.

From [`src/machine.rs`](src/machine.rs):

```rust
if self.stream.is_stopped() || self.stream.is_poisoned() {
// …
} else if now.saturating_sub(self.grew) >= STUCK {
    return Err("the device asks for no more sound".into());
}
```

Either way the player closes the card and tries once a second to open it again. Then it starts the song there, in the scene that
it was in.

**Hear it.** Play through a USB sound card or headphones, pull the plug out and put it back:

```sh
cargo run --release -p headless-sasplay-player -- songs
```

## Step 5: a guard

Component: [`runecraft-rt`](https://crates.io/crates/runecraft-rt), the guard.

Step 3 says that the callback never asks for memory. The guard makes sure of it: it stops the program if it ever does. So a
self-test that comes to its end has shown it for two hours of songs.

From [`src/main.rs`](src/main.rs):

```rust
#[global_allocator]
static GUARD: runecraft_rt::alloc_guard::GuardedAlloc = runecraft_rt::alloc_guard::GuardedAlloc;
```

**See it.** Twelve hours, as fast as the computer can:

```sh
cargo run --release -p headless-sasplay-player -- --self-test --hours 12
```

## The player's own part: pull the plug

No component does this one. A power cut can come while the player writes down where it is, and then that file is lost. So there
are two, `player.a` and `player.b`, written in turn. [`src/store.rs`](src/store.rs) is all of it. After each save the other
file is next:

```rust
put(path, &text).map_err(|e| format!("{}: {e}", path.display()))?;
self.number += 1;
self.next = 1 - self.next;
```

`put` returns only when the text is on the disk and not merely on its way there. At the start the player reads both files and
takes the newer of those that are whole.

It writes when a key was pressed and when a scene begins. From [`src/main.rs`](src/main.rs):

```rust
if machine.is_news(&kept) {
    kept = machine.state().clone();
    let _ = to_save.send(kept.clone());
}
```

**Hear it.** Start the player, wait for the second scene, and kill it from another terminal with
`pkill -9 headless-sas`. Start it again:

```sh
cargo run --release -p headless-sasplay-player -- songs --state /tmp/player
```
