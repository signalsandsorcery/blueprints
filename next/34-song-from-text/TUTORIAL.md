# Build a song from text in ten steps

Each step adds one component and ends with something you can hear or see. The code is the app's own, cut to the lines that
matter; `// …` stands for lines left out. Run the commands from the folder [`next/`](../). The
[root README](../../README.md) says what to install.

The words used here: a **scene** is a part of a tune, such as a verse. A **transition** is the sound between two scenes. A
**frame** is one sample for the left and one for the right, and a second has 48,000 of them. A **tick** is a very small part
of a beat, so that notes can be placed with whole numbers.

## Before the first component: the text

A line of notes is a list of words. Each bar is shared evenly by its steps, so there is no note length to write. From
[`src/text.rs`](src/text.rs), what happens at each step:

```rust
"." => held = 0,
"-" if held == 0 => return word.wrong("`-` holds a note, and none sounds here"),
"-" => {
    let first = notes.len() - held;
    for note in &mut notes[first..] {
        note.length += length;
    }
}
```

Every word knows its line and its column. So a mistake can be named where it stands.

## Step 1: a clock

Component: [`orrery-time`](https://github.com/signalsandsorcery/orrery-musical-time/tree/8f1e3c6bc7352d15419ccaefa1fafea9d39708bd/crates/orrery-time) at `8f1e3c6`, musical time.

At 104 beats a minute a beat lasts 27,692.3 frames. If you round that and add it up, the end of the song is off. The tempo
map counts every tick from the start instead.

From [`src/band.rs`](src/band.rs):

```rust
let clock = TempoMap::new(
    RATE,
    &[TempoChange::new(0, u32::from(tune.tempo) * 1_000)],
    &[MeterChange::new(0, 4, 4)],
)
```

**See it.** The check named "a note is heard on its frame" compares it with plain arithmetic:

```sh
cargo run --release -p song-from-text -- --self-test
```

## Step 2: who plays when

Component: [`procession`](https://crates.io/crates/procession), a sequencer.

A line of one bar in a scene of four has to be played four times, and what does not fit has to be cut at the scene's end.
That is a region that loops. The sequencer turns it into keys that go down and up, each with its frame.

From [`src/band.rs`](src/band.rs):

```rust
let source = Source::Notes {
    notes: part.notes.iter().enumerate().map(note).collect(),
    len: part.length,
    window: Window::looped(0, 0, part.length),
};
let region = Region::new(RegionId(track as _), 0, whole, source);
```

**Try it.** Take bars out of the Verse's bass line in `tunes/night-drive.txt`. The one that is left repeats:

```sh
cargo run --release -p song-from-text -- 34-song-from-text/tunes/night-drive.txt --play
```

## Step 3: one note

Component: [`cantrips-synth`](https://github.com/signalsandsorcery/cantrips-audio-dsp/tree/7b56e3a5dd43ae0b6cbf5ff5623dccac33933b03/crates/cantrips-synth), a synth kit.

A voice is what one note sounds like. The kit makes sixteen of them into an instrument. What matters here is how a note
begins: always from the same state. Then it sounds the same in a scene by itself and in the middle of the tune.

From [`src/voice.rs`](src/voice.rs):

```rust
self.reset();
self.apart = [-self.recipe.apart, self.recipe.apart].map(ratio);
self.waves = [self.recipe.shape; 2].map(|shape| Oscillator::new(self.rate, shape));
self.noise = Noise::new(u32::from(key));
```

**Change it.** Each sound is a `Recipe` in this file. Give `Sound::Bell` a release of three seconds, and listen again:

```sh
cargo run --release -p song-from-text -- 34-song-from-text/tunes/night-drive.txt --play
```

## Step 4: the tracks together

Component: [`leyline-audio-graph`](https://crates.io/crates/leyline-audio-graph), an audio graph.

Each track is a node, and the graph adds them up. A key is sent with the frame on which it should be heard. The graph gives
it to the node at that frame inside the block.

From [`src/band.rs`](src/band.rs):

```rust
while let Some(cue) = waiting.next_if(|cue| cue.frame < at + BLOCK) {
    let when = Time::Heard(cue.frame as u64);
    let desk = NodeId(cue.track as u128);
    graph.control.send(desk, 0, cue.what, when).map_err(why)?;
}
```

A graph that runs live fades a new part in, so that nothing clicks. Here that would take the edge off the first note of
every scene. The self-test found it: the file and the tune in one go were not the same. So
it is switched off, in [`src/band.rs`](src/band.rs):

```rust
config.fade_frames = 0;
```

**See it.** Set it to 240 and run the self-test:

```sh
cargo run --release -p song-from-text -- --self-test
```

## Step 5: a transition

Component: [`runepact-writer`](https://github.com/signalsandsorcery/runepact-contract/tree/28198f2483c5ac39b9c1cf2af73cc41d5f59641f/crates/runepact-writer), a song writer.

A song holds its scenes and what is played between them. The scene before is played until it is still, so what comes after
its end is what rings. The transition is that, over the start of the next scene.

From [`src/song.rs`](src/song.rs):

```rust
let ringing = &from.sound[side][from.end..];
(ringing.iter().zip(&to.sound[side]))
    .map(|(ring, start)| ring + start)
    .collect()
```

The transition takes the place of as much of both scenes as it is long. That is its `trim`. From
[`src/song.rs`](src/song.rs):

```rust
.map(|crossing| Join {
    from: crossing.from,
    to: crossing.to,
    samples: &crossing.samples,
    trim: crossing.samples.len() / CHANNELS,
})
```

**See it.** Write the song, and look at it with the song inspector of blueprint 21:

```sh
cargo run --release -p song-from-text -- 34-song-from-text/tunes/night-drive.txt -o night-drive.sasplay
cargo run --release -p song-inspector -- night-drive.sasplay
```

## Step 6: the player

Component: [`minstrel-engine`](https://github.com/signalsandsorcery/minstrel-audio-player/tree/1b517dc656171a64648a786ec097a81efca71285/crates/minstrel-engine), a song player.

The app does not play the tune from memory. It plays the file it has made, as anybody's player would.

From [`src/main.rs`](src/main.rs):

```rust
let song = open_song(&bytes).map_err(|refusal| format!("the player refuses it: {refusal}"))?;
```

It plays the order once, to its end. From [`src/main.rs`](src/main.rs):

```rust
let process = song.start(Ending::Stop, Arc::clone(&controls));
```

**Hear it:**

```sh
cargo run --release -p song-from-text -- 34-song-from-text/tunes/night-drive.txt --play
```

## Step 7: the right rate

Component: [`aethergate`](https://crates.io/crates/aethergate), the audio callback.

A song has 48,000 frames a second. At another rate it would be out of tune. So the app requires that rate, and a device that
cannot give it is an error with a name.

From [`src/main.rs`](src/main.rs):

```rust
let mut request = OpenRequest::new(Direction::Output);
request.rate = Want::Require(band::RATE);
```

**Without a device:** `aethergate` also runs the player into memory. That is how the self-test hears the file.

```sh
cargo run --release -p song-from-text -- --self-test
```

## Step 8: loudspeakers

Component: [`aethergate-cpal`](https://crates.io/crates/aethergate-cpal), loudspeakers on a computer.

From [`src/main.rs`](src/main.rs):

```rust
let stream = CpalHost::new()
    .open(&request, Box::new(process))
```

The player's callback runs on the device's own thread. The app only waits, and prints the name of each scene as it begins:

```sh
cargo run --release -p song-from-text -- 34-song-from-text/tunes/night-drive.txt --play
```

## Step 9: a guard for the audio thread

Component: [`runecraft-rt`](https://crates.io/crates/runecraft-rt), a guard for the audio thread.

A callback that asks the system for memory can be made to wait, and then the sound crackles. With the guard installed, the
program stops at once if that ever happens.

From [`src/main.rs`](src/main.rs):

```rust
#[global_allocator]
static GUARD: runecraft_rt::alloc_guard::GuardedAlloc = runecraft_rt::alloc_guard::GuardedAlloc;
```

You hear nothing of it, and that is the point:

```sh
cargo run --release -p song-from-text -- 34-song-from-text/tunes/night-drive.txt --play
```

## Step 10: is it the tune?

Component: [`runepact-reader`](https://github.com/signalsandsorcery/runepact-contract/tree/28198f2483c5ac39b9c1cf2af73cc41d5f59641f/crates/runepact-reader), a whole song, or one reason.

The order goes from Verse to Chorus. A listener may go from Chorus to Verse to End, or any other way. The reader says what is
played on each way, and the self-test compares it with the same two scenes played in one go.

From [`src/selftest.rs`](src/selftest.rs):

```rust
let wanted = at_once(tune, &[from, to], stay, Fault::None).map_err(text)?;
check_steps(&heard, &wanted).map_err(|why| format!("{}: {why}", names()))?;
```

**Break it.** In `piece` in [`src/song.rs`](src/song.rs), let a scene end one frame later: `band.frame(bars * BAR) + 1`. The
self-test names the frame where the two part:

```sh
cargo run --release -p song-from-text -- --self-test
```

## Step 11: a page with the same player

Component: [`aethergate-web`](https://crates.io/crates/aethergate-web), loudspeakers in a browser.

A browser asks for 128 frames at a time, on a thread that may not wait. So the module for the page keeps the player of
step 9 in a `WebRunner`, copies what it plays, and says on which frame a scene began. What is over is not let go there
but at the next press, because letting go is work for the memory too.

From [`web/src/deck.rs`](web/src/deck.rs):

```rust
now.runner.render_quantum(frames);
```

This writes the page:

```sh
cargo run --release -p song-from-text-web
```

**Break it.** In `render`, write `self.now = None;` in place of `self.over.extend(self.now.take());`. Then
`cargo test --release -p song-from-text-web` stops at once and says that something was freed in the callback.

## What to change first

- **A sound of your own:** a name in `SOUNDS` in [`src/text.rs`](src/text.rs) and a `Recipe` in
  [`src/voice.rs`](src/voice.rs).
- **Accents:** let a capital letter, such as `C2`, strike harder. `Note` needs a strength, and `What::On` has to carry it.
- **Three beats in a bar:** `BAR` in [`src/text.rs`](src/text.rs) and the meter in [`src/band.rs`](src/band.rs).
