# Build a piano roll in ten steps

Each step adds one component and ends with something you can hear or see. The code is the app's own, cut to the lines that
matter; `// …` stands for lines left out. Run the commands from the repository root. The [root README](../../README.md) says
what to install.

The words used here: a **tick** is a small part of a quarter note, 26,880 of them make one. A **frame** is one sample of
every channel. The **callback** is the function the audio device calls whenever it needs the next frames.

## Step 1: bars and beats

Component: [`orrery-time`](https://github.com/signalsandsorcery/orrery-musical-time/tree/8f1e3c6bc7352d15419ccaefa1fafea9d39708bd/crates/orrery-time) at `8f1e3c6`, tempo and meter.

The notes are kept in ticks, so a faster tempo changes none of them. A map says on which frame a tick falls. The tempo goes in
as thousandths of a beat a minute.

From [`src/clip.rs`](src/clip.rs):

```rust
TempoMap::new(
    rate,
    &[TempoChange::new(0, self.tempo * 1_000)],
    &[MeterChange::new(0, self.beats, self.unit)],
)
```

**See it.** The notes of the example, in beats:

```sh
cargo run --release -p piano-roll
```

## Step 2: notes in time

Component: [`procession`](https://crates.io/crates/procession), a sequencer.

A sequencer plays a timeline: lanes with regions, and in the regions notes. The obvious way is one region with all notes in
it. But a region whose notes changed begins again, and with it every note that sounds. So here each note is a region of its
own, on a lane for its key, and it keeps its number through every change.

From [`src/clip.rs`](src/clip.rs):

```rust
lanes[usize::from(note.key)].regions.push(Region::new(
    RegionId(note.id),
    note.start,
    note.length,
```

After a change the new notes go to the sequencer as a whole, with the frame from which they count. It compares what sounds
there with the new timeline. A region that is still at its place sounds on. One that is gone is ended.

From [`src/engine.rs`](src/engine.rs):

```rust
let report = self.seq.set_timeline(&next.timeline(), at).map_err(why)?;
```

**See it.** Half a minute of changes, about sixteen a second, and no key hangs:

```sh
cargo run --release -p piano-roll -- --self-test
```

## Step 3: a piano

Component: [`cantrips`](https://github.com/signalsandsorcery/cantrips-audio-dsp/tree/7b56e3a5dd43ae0b6cbf5ff5623dccac33933b03/crates/cantrips),
a sampler and a limiter.

The piano is one tone for every six keys. The sampler plays the nearest one faster or slower. A note keeps the number it began
with, and only that number ends it: when a note is moved while it sounds, its old end can not cut off the new one.

From [`src/engine.rs`](src/engine.rs):

```rust
if let Some((_, id)) = held.take_if(|(note, _)| *note == heard.note) {
    self.instrument.note_off(id, at);
```

**Hear it.** It plays until you press Enter:

```sh
cargo run --release -p piano-roll -- --play
```

## Step 4: to a thread that must not wait

Component: [`runecraft-core`](https://crates.io/crates/runecraft-core), queues that never lock.

The control side works out what comes next and puts it into a queue. The callback takes it out. When the queue is full,
neither waits: the control side goes on at its next turn, in order.

From [`src/engine.rs`](src/engine.rs):

```rust
if self.to_audio.push(self.plan.events()[self.sent]).is_err() {
    return Ok(());
}
```

**Hear it.** Three times the tempo, and still every note is on its frame:

```sh
cargo run --release -p piano-roll -- --play --tempo 300
```

## Step 5: the callback

Component: [`aethergate`](https://crates.io/crates/aethergate), the audio callback.

The engine implements one trait, `Process`: prepare for a sample rate, then fill each block. It does not know what calls it.
So the same engine runs with no device, as fast as it can:

From [`src/main.rs`](src/main.rs):

```rust
control.pump()?;
renderer.render(&mut block);
```

**See it.** The self-test renders everything this way, in blocks of different sizes, and compares:

```sh
cargo run --release -p piano-roll -- --self-test
```

## Step 6: the loudspeaker

Component: [`aethergate-cpal`](https://crates.io/crates/aethergate-cpal), loudspeakers on a computer.

It opens the default output device and runs the engine in its callback. The main thread pumps every four milliseconds.

From [`src/main.rs`](src/main.rs):

```rust
let stream = CpalHost::new()
    .open(&OpenRequest::new(Direction::Output), process)
```

**Hear it.**

```sh
cargo run --release -p piano-roll -- --play --tempo 80
```

## Step 7: a guard

Component: [`runecraft-rt`](https://crates.io/crates/runecraft-rt), a guard for the audio thread.

Asking for memory can take long, and so can freeing it. Then the sound breaks. With this allocator installed, the program
stops at once if the callback ever does either.

From [`src/main.rs`](src/main.rs):

```rust
#[global_allocator]
static GUARD: runecraft_rt::alloc_guard::GuardedAlloc = runecraft_rt::alloc_guard::GuardedAlloc;
```

**See it.** Among the checks is a clip with as many notes as there can be:

```sh
cargo run --release -p piano-roll -- --self-test
```

## Step 8: a file

Component: [`scriptorium-codec`](https://crates.io/crates/scriptorium-codec), WAV files.

From [`src/main.rs`](src/main.rs):

```rust
let bytes = scriptorium_codec::encode_wav(
    &[&left[skip..], &right[skip..]],
    RATE,
    scriptorium_codec::SampleFormat::I24,
)
```

**Hear it.** Open the file in any player:

```sh
cargo run --release -p piano-roll -- --render notes.wav
```

## Step 9: a MIDI file

Component: [`scriptorium-midi`](https://github.com/signalsandsorcery/scriptorium-audio-media/tree/f2d5139b9c338bce6f1a287b4546b2123a31b673/crates/scriptorium-midi),
MIDI files.

A MIDI file holds notes as two events each, a key down and a key up, at whole ticks. The crate pairs them into notes with
a length and back. The clip's own tick is one a file can say, so saving rounds nothing.

From [`src/midi.rs`](src/midi.rs):

```rust
let song = Song {
    format: Format::Single,
    // 26 880, which a file can say: its most is 32 767.
    time: Time::PerQuarter(QUARTER as u16),
    tracks: vec![track],
};
write(&song).ok()
```

A file can hold more than this roll: several tracks, a tempo that changes, an hour of music. Opening one takes what fits
and counts the rest.

From [`src/main.rs`](src/main.rs):

```rust
let (clip, left) = midi::open(&bytes).map_err(|why| format!("{path} was not opened: {why}"))?;
if !left.is_nothing() {
    eprintln!("{path} had more than the piano roll holds: {left}");
}
```

**Try it.** Save the example, open it again and hear it. Then open a file of your own:

```sh
cargo run --release -p piano-roll -- --save notes.mid
cargo run --release -p piano-roll -- --open notes.mid --render notes.wav --replace
```

## Step 10: in a browser

Component: [`aethergate-web`](https://crates.io/crates/aethergate-web), loudspeakers in a browser.

The same module runs on the page, where it holds the notes, and on the browser's audio thread, where it plays them.

From [`web/src/lib.rs`](web/src/lib.rs):

```rust
let _ = m.control.pump();
m.runner.render_quantum(frames);
```

**Hear it.** Draw a note while it plays:

```sh
cargo run --release -p piano-roll-web
```

## The way back

Undo is the app's own part. A step is a name and the notes as they were before. A drag is many changes and one step: each is
made from where the notes were when they were taken hold of, so nothing adds up and nothing is lost on the way. A drag that
something else interrupts is let go where it is, never put back: the engine is told of every change, and would not hear of
that one. Read `pull` and `release` in [`src/document.rs`](src/document.rs).

## Where to go next

- The reasons behind the design, and the checks, are in the [README](README.md).
- For another sound, write the three functions of `Instrument` in [`src/sound.rs`](src/sound.rs).
