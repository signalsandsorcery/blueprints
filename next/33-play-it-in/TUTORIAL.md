# Build "play it in" in eleven steps

Each step adds one component and ends with something you can run. The code is the app's own, cut to the lines that
matter; `// …` stands for lines left out. Run the commands from the folder [`next/`](../). The
[root README](../../README.md) says what to install.

The words used here: a **frame** is one sample of every channel. The **callback** is the function the audio device
calls whenever it needs the next frames; one such **call** asks for a block of them. A **tick** is the unit of musical
time: 26,880 make a quarter note. The **round** is the four bars that play again and again. A **line** is a place in
a bar that notes are moved to: every sixteenth note, for one.

## Step 1: tighten

Component: [`orrery-time`](https://github.com/signalsandsorcery/orrery-musical-time/tree/8f1e3c6bc7352d15419ccaefa1fafea9d39708bd/crates/orrery-time) at `8f1e3c6`, tempo, meter and lines.

Tightening moves the beginning of a note towards a line. Where a line is depends on the meter: lines are counted from
each bar line. Orrery finds the nearest line to a tick, with triplets and swing, and the place a part of the way from
the tick to the line, in whole ticks.

From [`src/phrase.rs`](src/phrase.rs):

```rust
let lines = phrase.grid.lines().zip(bars());
tighten(&phrase.played, rules, |tick| match &lines {
    Some((lines, bars)) => toward(tick, bars.nearest_line(tick, *lines), phrase.tighten),
    None => tick,
})
```

`tighten` is the app's own part: the rules for whole notes. It asks where each beginning goes, and decides what
becomes of the note. The note keeps its length, or it keeps its end. The round is a circle, so a place on its end is
its beginning. A key sounds once at a time.

From [`src/rules.rs`](src/rules.rs):

```rust
let by = to(note.start).clamp(0, round) - note.start;
let length = match rules.ends {
    Ends::Length => note.length,
    Ends::End => (note.length - by).clamp(shortest, round),
};
Note {
    start: (note.start + by) % round,
    length,
    ..*note
}
```

The played notes go in and other notes come out. Nothing is written over, so turning the knob back gives back what
was played.

**Prove it.** The rules worked out by hand, then Tighten at 50 % and at 100 %, triplets, swing, and Undo to the tick:

```sh
cargo test --release -p play-it-in --lib
```

**Try it.** Write a file `strokes.txt` as the [README](README.md#run-it) shows. Then see where each stroke lies, and
where it sounds half of the way to its line:

```sh
cargo run --release -p play-it-in -- --keys strokes.txt --tighten 50
```

## Step 2: an instrument from one voice

Component: [`cantrips-synth`](https://github.com/signalsandsorcery/cantrips-audio-dsp/tree/7b56e3a5dd43ae0b6cbf5ff5623dccac33933b03/crates/cantrips-synth), a synth kit.

You write what one note sounds like. The kit makes an instrument of it: many notes at once, each beginning and
ending on its exact frame, and a ceiling over the sum.

From [`src/sound.rs`](src/sound.rs):

```rust
fn tick(&mut self, note: &Playing, _controls: &[f32]) -> [f32; 2] {
    self.filter.set((note.hz * 6.0).min(12_000.0), 0.8);
    let wave = self.filter.tick(self.wave.tick(note.hz));
    let sample = wave * self.shape.tick() * note.velocity * 0.2;
    [sample, sample]
}
```

The numbers are ours and new. Nobody has judged them by ear.

**Hear it.** Two rounds as a WAV file, the beat and your notes:

```sh
cargo run --release -p play-it-in -- --keys strokes.txt --wav phrase.wav
```

## Step 3: the round

Component: [`procession`](https://crates.io/crates/procession), a sequencer.

The notes and the beat become a timeline: a lane for each key and one for the beat, and a region for each note. The
sequencer plays it round and round, and says on which frame each note begins and ends. When the notes change, it
works out what that means for the notes that sound.

It ends every note where the round ends. So a note that goes on over the end is two regions.

From [`src/engine.rs`](src/engine.rs):

```rust
let over = note.start + note.length - ROUND;
// …
regions.push(region(note.id | REST, 0, over, note.key, note.velocity));
```

On the audio side the rest takes over the tone of the first part, if that part sounded up to this very frame.

From [`src/engine.rs`](src/engine.rs):

```rust
let same = |(first, off): &mut (Sounding, usize)| {
    first.region == region ^ REST ^ FIRST_PART && *off == at
};
if let Some((first, _)) = self.over[lane].take_if(same) {
    self.waiting -= 1;
    self.held[lane] = Some(Sounding {
        region,
        id: first.id,
    });
}
return;
```

**Prove it.** The lines of the self-test that begin with "a key held over the round's end" and "over the round's end":

```sh
cargo run --release -p play-it-in -- --self-test
```

## Step 4: the callback says when it was called

Component: [`aethergate`](https://github.com/signalsandsorcery/aethergate-audio-platform/tree/bb4c5d5aa66c65e90a5470eccee3b5b691cfb02e/crates/aethergate) at `bb4c5d5`, the audio callback.

The engine is written for one interface: a callback that fills a block. Each call brings a time. The engine notes the
first frame of the block and that time. This is all it needs later to say which frame was heard at a moment.

From [`src/engine.rs`](src/engine.rs):

```rust
let call = Call {
    frame: audio.frame,
    frames: (io.output.len() / channels) as u32,
    ns: io.time.host_ns,
};
```

**Try it.** The terminal app has a made-up device. Give it a short wait and a long one: the notes are the same.

```sh
cargo run --release -p play-it-in -- --keys strokes.txt --wait 5
cargo run --release -p play-it-in -- --keys strokes.txt --wait 300
```

## Step 5: out of the callback without waiting

Component: [`runecraft-core`](https://crates.io/crates/runecraft-core), queues that never lock.

A callback must not wait for anyone. Three queues join the two sides: the sequencer's events and the key presses go
in, the calls come out.

From [`src/engine.rs`](src/engine.rs):

```rust
// If the ring is full this call is lost. The line is found from the others.
let _ = audio.calls.push(call);
```

A queue has an end. When more keys are pressed than can wait, the rest is refused, and a release that found no room
is sent as soon as there is some: no key may hang.

**Prove it.** The line of the self-test that begins with "more presses than can wait":

```sh
cargo run --release -p play-it-in -- --self-test
```

## Step 6: a tap that is over too soon

Component: [`cantrips`](https://github.com/signalsandsorcery/cantrips-audio-dsp/tree/7b56e3a5dd43ae0b6cbf5ff5623dccac33933b03/crates/cantrips), held keys.

A quick tap goes down and up before the next block. Both then lie on the same frame, and the note would end where it begins.
`Held` keeps it going for 20 ms. It also says which note has to end when the same key comes again.

From [`src/engine.rs`](src/engine.rs):

```rust
if let Some((_, before)) = self.hand.down(press.key, note, now) {
    self.end(before, 0);
}
```

**Prove it.** The line of the self-test that begins with "a tap whose press and release":

```sh
cargo run --release -p play-it-in -- --self-test
```

## Step 7: a hand against the clock

Component: [`aethergate`](https://github.com/signalsandsorcery/aethergate-audio-platform/tree/bb4c5d5aa66c65e90a5470eccee3b5b691cfb02e/crates/aethergate) at `bb4c5d5`, which frame was heard at a moment.

A press brings the moment it happened. From the calls and from what the device says about its wait, `heard_at` finds
the frame that left the loudspeaker at that moment.

From [`src/hand.rs`](src/hand.rs):

```rust
let ns = ns.checked_add_signed(-self.offset_ns)?;
let heard = heard_at(self.facts, &self.calls, ns).ok()?;
Some(heard.output_frame)
```

The key sounds at once. Where its note will lie is kept until the key comes up: the frame, and the tick that the
sequencer played on it.

From [`src/engine.rs`](src/engine.rs):

```rust
self.down[index] = self.heard(ns).map(|(frame, tick)| Down {
    frame,
    tick,
    velocity,
});
```

**Prove it.** A made-up player presses a known number of frames after each click, and the presses arrive late:

```sh
cargo run --release -p play-it-in -- --self-test
```

The first five lines say how far the furthest note lies from where it was heard.

## Step 8: a MIDI file

Component: [`scriptorium-midi`](https://github.com/signalsandsorcery/scriptorium-audio-media/tree/f2d5139b9c338bce6f1a287b4546b2123a31b673/crates/scriptorium-midi), MIDI files.

The notes that sound are written as a MIDI file, with the tempo and the length of the four bars. A file has no round,
so a note that goes on over the end is written as two.

From [`src/midi.rs`](src/midi.rs):

```rust
let over = note.start + note.length - ROUND;
parts.push(part(note.start, note.length - over.max(0)));
if over > 0 {
    parts.push(part(0, over));
}
```

**Try it.** The file opens in the [piano roll](../26-piano-roll/) and in any other program that reads one:

```sh
cargo run --release -p play-it-in -- --keys strokes.txt --tighten 100 --save phrase.mid
```

## Step 9: a WAV file

Component: [`scriptorium-codec`](https://crates.io/crates/scriptorium-codec), WAV files.

With no device, the way to hear the round is a file. The terminal app lets the round go twice and writes what the
engine played.

From [`src/main.rs`](src/main.rs):

```rust
let bytes = encode_wav(&[&left, &right], RATE, scriptorium_codec::SampleFormat::I24)
    .map_err(|e| format!("could not encode the WAV: {e:?}"))?;
```

**Try it.**

```sh
cargo run --release -p play-it-in -- --keys strokes.txt --tighten 100 --wav phrase.wav --replace
```

## Step 10: prove that the callback asks for no memory

Component: [`runecraft-rt`](https://crates.io/crates/runecraft-rt), a guard for the audio thread.

A callback must never ask for memory, because that can take long. The guard sees every request in the program, and
stops it at one from a callback.

From [`src/main.rs`](src/main.rs):

```rust
static GUARD: runecraft_rt::alloc_guard::GuardedAlloc = runecraft_rt::alloc_guard::GuardedAlloc;
```

**Prove it.** The last check of the self-test counts the requests while the round goes and keys are pressed:

```sh
cargo run --release -p play-it-in -- --self-test
```

## Step 11: the same engine in a web page

Component: [`aethergate-web`](https://github.com/signalsandsorcery/aethergate-audio-platform/tree/bb4c5d5aa66c65e90a5470eccee3b5b691cfb02e/crates/aethergate-web) at `bb4c5d5`, loudspeakers in a browser.

A browser runs the engine as WebAssembly on its audio thread and asks it for 128 frames at a time. The callback of
step 4 is the same. What is different is the clock. A browser's callback has none to read, but the browser says itself
which frame is at the loudspeaker at a time of the page's clock, and a key's event carries its time on that clock. So
the page hands such pairs to the control side, and from the first one on they stand in the place of the calls. No wait
of a device is added: the pair is the answer already.

From [`src/engine.rs`](src/engine.rs):

```rust
pub fn at_the_device(&mut self, frame: Frame, ns: u64) {
    if !self.told {
        self.told = true;
        self.hand.told(self.rate);
    }
    // …
}
```

What the page calls with each reading of the browser's clock, from [`web/src/lib.rs`](web/src/lib.rs):

```rust
pub extern "C" fn clock(frame: f64, ms: f64) {
    if let Some(ns) = ns(ms).filter(|_| frame.is_finite() && frame >= 0.0) {
        with(|m| m.control.at_the_device(frame.round() as u64, ns));
    }
}
```

And from [`web/src/lib.rs`](web/src/lib.rs), a key with its time:

```rust
pub extern "C" fn key_down(key: u32, velocity: u32, ms: f64) -> bool {
    let (Some(key), Some(velocity), Some(ns)) = (small(key), small(velocity), ns(ms)) else {
        return false;
    };
    with(|m| m.control.press(key, velocity, ns)).unwrap_or(false)
}
```

The module runs twice. On the audio thread it is the engine. On the page it is the desk: it keeps the notes as they
were played and works out the notes that sound. When a key comes up, the engine says which note was played, the page
gives it to its desk, and the desk's notes go back to the engine.

What a browser cannot say is how long your keyboard took. For that the page has Tap along, which is plain arithmetic
in [`src/along.rs`](src/along.rs): eight taps on the beat, and the middle one is the offset.

**Prove it.** Build the page, open `web/dist/test.html` in a browser and press its button:

```sh
cargo run --release -p play-it-in-web
```

## What is not built yet

A device for the terminal app: you play on the page. No real MIDI keyboard has been tried with the page, and how true a
browser's word about its loudspeaker is on real machines has not been measured.
