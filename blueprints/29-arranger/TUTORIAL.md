# Build an arranger in ten steps

Each step is about one component and ends with something you can hear or see. The code is the app's own, cut to the lines that
matter; `// …` stands for lines left out. The commands run the finished app, so you need not type the code to hear a step.
Run them from the repository root. The [root README](../../README.md) says what to install.

The words used here: a **frame** is one sample of every channel, 48 000 of them a second. A **clip** is a part of a sound
with a place in time. The **callback** is the function the audio device calls whenever it needs the next frames.

## Step 1: a sound in memory

Component: [`scriptorium-codec`](https://crates.io/crates/scriptorium-codec), audio files.

The header says where the sound is and how it is stored. After that any stretch of it can be decoded.

From [`src/sound.rs`](src/sound.rs):

```rust
let header = parse_header(&mut SliceSource(&bytes)).map_err(|e| e.to_string())?;
```

A sound is shared and never changes. Everything that follows only points into it.

**Hear it.** With no file named, the app plays seven sounds that it makes itself:

```sh
cargo run --release -p arranger
```

## Step 2: clips on tracks

Component: [`cantrips`](https://github.com/signalsandsorcery/cantrips-audio-dsp/tree/7b56e3a5dd43ae0b6cbf5ff5623dccac33933b03/crates/cantrips),
clips.

A `Clip` says which frames of a sound are heard, how loud, and how it fades. The app gives it a track and a start.

From [`src/arrangement.rs`](src/arrangement.rs):

```rust
pub struct Placed {
    /// The number it is known by. 0 is none.
    pub id: u32,
    /// Its track, from 0.
    pub track: usize,
    /// The frame it begins on.
    pub start: usize,
    /// What is heard.
    pub clip: Clip<Arc<Sound>>,
}
```

To play them all, each adds itself to what is there. A clip that is not heard at that moment adds nothing.

From [`src/arrangement.rs`](src/arrangement.rs):

```rust
for placed in &self.heard {
    let from = at as isize - placed.start as isize;
    placed.clip.mix(from, &mut [&mut *left, &mut *right]);
}
```

**Hear it.** Two of your own files, the second one two seconds later:

```sh
cargo run --release -p arranger -- --place 1 0 one.wav --place 2 2 two.wav
```

## Step 3: a cut that nobody hears

Component: [`cantrips`](https://github.com/signalsandsorcery/cantrips-audio-dsp/tree/7b56e3a5dd43ae0b6cbf5ff5623dccac33933b03/crates/cantrips)
again.

It also cuts. Both parts keep their place in the sound and their share of a fade.

From [`src/arrangement.rs`](src/arrangement.rs):

```rust
let (first, second) = self.clip.split(at.checked_sub(self.start)?)?;
```

Where two clips on a track overlap, the first one falls while the second one rises:

From [`src/arrangement.rs`](src/arrangement.rs):

```rust
let fade = if same {
    Fade::over(both)
} else {
    Fade::equal_power(both)
};
```

**See it.** The first lines of the self-test cut the song in about 200 places and compare every sample:

```sh
cargo run --release -p arranger -- --self-test
```

## Step 4: every change, and the way back

Component: [`cantrips`](https://github.com/signalsandsorcery/cantrips-audio-dsp/tree/7b56e3a5dd43ae0b6cbf5ff5623dccac33933b03/crates/cantrips)
once more, now with the app's own Undo around it.

A clip shares its sound, so a copy of a clip is small. A change makes a new list of clips and keeps the one before.

From [`src/document.rs`](src/document.rs):

```rust
let mut clips = self.now.clips().to_vec();
change(&mut clips);
let before = std::mem::replace(&mut self.now, Arc::new(Arrangement::new(clips)));
self.keep(name, before)
```

**Hear it.** A clip with a fade at both ends, cut in the middle of the first one. You hear no difference with and without
`--cut`:

```sh
cargo run --release -p arranger -- --place 1 0 one.wav --fade 2 1 --cut 1
```

## Step 5: the callback

Component: [`aethergate`](https://crates.io/crates/aethergate), the audio callback.

The engine implements one trait, `Process`. It does not know what calls it: a loudspeaker, a browser or the self-test.

From [`src/engine.rs`](src/engine.rs):

```rust
fn process(&mut self, io: &mut Io<'_>) {
```

**See it.** The self-test calls it with blocks of many sizes and gets the same samples each time:

```sh
cargo run --release -p arranger -- --self-test
```

## Step 6: change it while it plays

Component: [`runecraft-core`](https://crates.io/crates/runecraft-core), a queue with no lock.

You move a clip on one thread, and the sound is made on another that may never wait. A ring carries the new arrangement
there. The old one fades out while the new one fades in:

From [`src/engine.rs`](src/engine.rs):

```rust
Order::Show(song) => {
    self.leave();
    self.song = Some(song);
```

The control side keeps every arrangement until the audio side has let go of it. So no memory is ever freed in the callback:

From [`src/engine.rs`](src/engine.rs):

```rust
self.held.retain(|held| Arc::strong_count(held) > 1);
```

**See it.** The lines that begin with `hands` change the song 200 times while it plays and look for a click:

```sh
cargo run --release -p arranger -- --self-test
```

## Step 7: the loudspeaker

Component: [`aethergate-cpal`](https://crates.io/crates/aethergate-cpal), loudspeakers on a computer.

It opens the default output device and runs the engine in its callback.

From [`src/main.rs`](src/main.rs):

```rust
let stream = CpalHost::new()
    .open(&request, process)
```

**Hear it.** The song from its beginning, again and again:

```sh
cargo run --release -p arranger -- --again
```

## Step 8: a guard

Component: [`runecraft-rt`](https://crates.io/crates/runecraft-rt), a guard for the audio thread.

Asking for memory can take long, and so can freeing it. Then the sound breaks. With this allocator installed, the program
stops at once if the callback ever does either.

From [`src/main.rs`](src/main.rs):

```rust
#[global_allocator]
static GUARD: runecraft_rt::alloc_guard::GuardedAlloc = runecraft_rt::alloc_guard::GuardedAlloc;
```

**See it.** The last lines of the self-test give the audio side a new arrangement in every block for a minute, and count
what it allocates:

```sh
cargo run --release -p arranger -- --self-test
```

## Step 9: a file

Component: [`scriptorium-codec`](https://crates.io/crates/scriptorium-codec) again, now to write.

Save reads the same arrangement with the same function, so the file is what was heard. A file has a highest level. If the
song goes over it, all of it is turned down:

From [`src/save.rs`](src/save.rs):

```rust
gain: if peak > 1.0 { LOUDEST / peak } else { 1.0 },
```

**Hear it.** Open `song.wav` in any player:

```sh
cargo run --release -p arranger -- --save song.wav
```

## Step 10: a web page

Component: [`aethergate-web`](https://crates.io/crates/aethergate-web), loudspeakers in a browser.

The browser's audio thread asks for 128 frames at a time. `WebRunner` takes the same `Process` and renders them.

From [`web/src/lib.rs`](web/src/lib.rs):

```rust
let runner = WebRunner::new(process, sample_rate, 2, MAX_FRAMES);
```

The page starts the module a second time. That one holds the document. An arrangement travels from one to the other as
numbers:

From [`web/src/lib.rs`](web/src/lib.rs):

```rust
let song = Arrangement::unpack(&m.plan, &m.sounds)?;
m.control.show(Arc::new(song)).ok()
```

**Hear it.** This writes one HTML file and prints where. Open it, press Play, and move a clip:

```sh
cargo run --release -p arranger-web
```

## Where to go next

- The reasons behind the design, and the checks, are in the [README](README.md).
- What the components do not do yet, and what this app does about it, is under [Gaps](README.md#gaps).
- A clip can also play backwards: `Clip` has a field for it. Give it a button, and a number in `pack` and `unpack`.
