# Blueprint 07: the looper

Play a few notes, and they come round again. Play over them, layer on layer, and take the last one off, while the sound never
stops. In a browser with eight pads, or in a terminal. It is built only from Signals & Sorcery crates.

- **You cannot play a wrong note.** The pads have the drums, or the notes A, C, D, E and G and no others.
- **Up to four layers** of one, two or four bars. Recording starts on the bar, after one bar that counts in.
- **No drift:** after a thousand rounds a layer lies on the same sample as in the first one.
- **No step where the end meets the beginning,** also when a note is held over it.
- **Undo** takes the last layer off while it sounds, and **Redo** brings it back in its place.
- The audio callback never allocates. The app would stop if it did.

It is in [`next/`](../README.md) because the synth kit is not on crates.io yet.

## The formula

Musical time + a synth kit + a limiter + audio callback + loudspeakers + lock-free queue + audio files + **the app's own
part** = looper. Every component is a Rust crate that you can use in your own app.

| Component | It gives | What it does here | Where |
| --- | --- | --- | --- |
| [`orrery-time`](https://crates.io/crates/orrery-time) 0.4.1 ([source](https://github.com/signalsandsorcery/orrery-musical-time)) | Musical time | Says on which frame every bar begins, with no error that grows. | [`src/clock.rs`](src/clock.rs) |
| [`cantrips-synth`](https://crates.io/crates/cantrips-synth) 0.1.0 ([source](https://github.com/signalsandsorcery/cantrips-audio-dsp)) | A synth kit | Plays the pads: oscillators, noise, filter and envelope, eight notes at once, each on its frame. Its glide moves the level of a layer without a click. | [`src/voice.rs`](src/voice.rs) |
| [`cantrips`](https://crates.io/crates/cantrips) 0.6.0 ([source](https://github.com/signalsandsorcery/cantrips-audio-dsp)) | A join and a limiter | Lets the end of a round go over into its beginning in 10 ms, and keeps four layers, your hands and the beat together below full level. | [`src/looper.rs`](src/looper.rs), [`src/engine.rs`](src/engine.rs) |
| [`aethergate`](https://crates.io/crates/aethergate) 0.2.0 ([source](https://github.com/signalsandsorcery/aethergate-audio-platform)) | The audio callback | Is the one interface the engine is written for. It also runs the engine with no device, for tests and for the file. | [`src/engine.rs`](src/engine.rs) |
| [`aethergate-cpal`](https://crates.io/crates/aethergate-cpal) 0.2.0 ([source](https://github.com/signalsandsorcery/aethergate-audio-platform)) | Loudspeakers on a computer | Plays the engine on Windows, macOS and Linux. | [`src/main.rs`](src/main.rs) |
| [`aethergate-web`](https://crates.io/crates/aethergate-web) 0.2.0 ([source](https://github.com/signalsandsorcery/aethergate-audio-platform)) | Loudspeakers in a browser | Plays the same engine in a web page. | [`web/src/lib.rs`](web/src/lib.rs) |
| [`runecraft-core`](https://crates.io/crates/runecraft-core) 0.4.1 ([source](https://github.com/signalsandsorcery/runecraft-audio-core)) | A queue with no lock | Carries pads, buttons and empty tapes to the audio thread, and brings used tapes and reports back. | [`src/engine.rs`](src/engine.rs) |
| [`runecraft-rt`](https://crates.io/crates/runecraft-rt) 0.4.1 ([source](https://github.com/signalsandsorcery/runecraft-audio-core)) | A guard for the audio thread | Stops the program if the audio callback ever asks for memory. | [`src/main.rs`](src/main.rs) |
| [`scriptorium-codec`](https://crates.io/crates/scriptorium-codec) 0.3.0 ([source](https://github.com/signalsandsorcery/scriptorium-audio-media)) | Audio files | Writes the demo as a WAV file, and in the page what you have played. | [`src/demo.rs`](src/demo.rs) |

### The app's own part

- **The loop:** what is recorded when, which sample comes round when, and how the end is joined to the beginning:
  [`src/looper.rs`](src/looper.rs).
- **The four sounds and the beat:** the numbers in [`src/voice.rs`](src/voice.rs) and [`src/engine.rs`](src/engine.rs). They are new
  and have not been judged by ear.
- **Phrases as text,** for the terminal, the demo and the self-test: [`src/demo.rs`](src/demo.rs).

To build it step by step, read the [tutorial](TUTORIAL.md).

## Run it

From the folder `next/` (see the [root README](../../README.md) for what to install):

```sh
cargo run --release -p looper                                # play by hand
cargo run --release -p looper -- --demo                      # a performance that comes with it
cargo run --release -p looper -- --tempo 120 --save loop.wav # that performance as a file, no audio device needed
cargo run --release -p looper -- --self-test                 # no audio device needed
```

A file that is there already is left alone; `--replace` writes over it.

It plays on Windows, macOS and Linux through the system's default output device. By hand you type a line and Enter:

| Line | What happens |
| --- | --- |
| `1--.1.4-..3-..2.` | A phrase, from the next bar on. 16 letters are a bar: `1` to `8` is a pad, `-` holds it, `.` lets it go. |
| `r 1`, `r 2`, `r 4` | Record so many bars, from the next bar on. If nothing runs yet, one bar counts in. |
| `undo`, `redo` | Take the last layer off, and bring it back. |
| `drums`, `bass`, `keys`, `strings` | What the pads play. |
| `mute 1`, `level 1 0.5` | A layer is silent, or half as loud. |
| `play`, `stop`, `clear`, `beat`, `tempo 120`, `q` | Go, halt, take all layers away, the beat on and off, the tempo, the end. |

## Run it in a browser

[`web/`](web/) is the same engine in a web page: eight pads for the mouse, for several fingers, or for the keys 1 to 8.
Each layer is a disc with its sound around it and a hand that goes round.
However quickly a finger leaves a pad, its note lasts 0.12 seconds, so a tap on a phone is heard.

**Save** gives what goes round as a WAV file with 24 bits, one round of the longest layer. Muted layers are not in it, and
the beat is in it if it is on. Put on a loop, it has no seam. What you have played is nowhere else. So the browser asks before the
page is left or loaded again, until a file has all the layers.

```sh
cargo run --release -p looper-web         # writes 07-looper/web/dist/looper.html
```

The result is one HTML file with everything in it. Put it on any web host that serves `https`, or double-click it. The build
also writes `web/dist/test.html`, the same page with one more button, which works the real controls and reports.

`cargo test --release -p looper-web` calls the engine's functions in the order the page does, and counts that a minute of
playing and recording asks for no memory in the callback. It also copies four layers of the greatest length while they play:
that asks for none either, and the callback takes no longer than without it.

## How it works

```text
 control thread                              audio thread (the device's callback)
 ──────────────                              ───────────────────────────────────
 pads, buttons ───────── ring ─────────────► the instrument ──┬──────────────► + ──► limiter ──► device
 an empty tape ───────── ring ─────────────►                  └──► the loop ───┤
 frees a used one ◄───── ring ──────────────                       the beat ───┘
 shows it ◄───────────── ring ────────────── "recorded from frame n", "a round begins", "undone"
```

1. **A round is read by its position from its own bar.** At 97 beats a minute and 48 000 Hz a bar lasts 118 762.887 frames. So one
   bar has 118 762 frames and another 118 763. A layer that went round in its own length would be 114 frames off
   after a thousand rounds. Here the clock gives the frame of every bar anew, and a round begins on it.
2. **The end is joined to the beginning in the 10 ms before the bar.** The tape also has the 10 ms from before its first frame.
   While the old round fades out, they fade in, and the two gains add up to 1. When the bar begins, the old round is
   silent. So the one frame that is missing or too many lies where nobody hears it, and a drum on the first beat keeps the
   whole of its attack.
3. **The first round needs no old one.** A layer begins to sound while its own last 10 ms are still being recorded. Behind them
   there is nothing on the tape yet, and nothing of it is read: the old round was heard as it was played. Only the 10 ms from
   before the first bar come in, and they were on the tape before the first round began.
4. **It is written and read in one callback.** What the instrument plays goes onto the tape first, and then the loop reads.
   The loop gets the instrument alone, not the beat and not the layers that come round.
5. **What lies over the edges of a loop.** A tape keeps the 10 ms from before its first frame, and they come in at the end of every
   round, while the sound that is there fades out. It also keeps a few frames from behind its last one: one of them is read when
   a round is a frame longer than the recording, and it is almost silent by then.
6. **A layer is one recording, and nothing is added into an old one.** So Undo is exact, and costs nothing: the last layer fades
   out in 10 ms and stays where it is until you record again.

| File | What it holds | Crates |
| --- | --- | --- |
| [`src/clock.rs`](src/clock.rs) | The frame of every bar | `orrery-time` |
| [`src/looper.rs`](src/looper.rs) | The loop | `cantrips` (join), `cantrips-synth` (glide), `runecraft-core` |
| [`src/voice.rs`](src/voice.rs) | The pads and their four sounds | `cantrips-synth` |
| [`src/engine.rs`](src/engine.rs) | The control side, the audio side and the rings between them | `aethergate`, `runecraft-core`, `cantrips` |
| [`src/demo.rs`](src/demo.rs) | Phrases as text, the demo, the WAV file | `scriptorium-codec`, `aethergate` (offline) |
| [`src/selftest.rs`](src/selftest.rs) | The headless checks | `aethergate` (offline), `blueprint-testkit` |
| [`src/main.rs`](src/main.rs) | The terminal, the real device | `aethergate-cpal`, `runecraft-rt` |

### A decision worth copying

**The control side makes the tape, and the audio side gives it back.** A recording needs memory, and the audio thread may not
ask for it. So Record sends an empty tape of the right length along with the order. When nothing reads the tape any more, it
comes back through another ring and is freed where that does no harm.

**A file is made by a second engine.** The layers are on the browser's audio thread alone. Save asks for them, a third of a second
of sound at a time between two callbacks, and lays them into another engine on the page. That one plays the file's round, faster
than real time. What you hear goes on meanwhile.

## The self-test

`--self-test` runs the loop and the whole engine with no device and checks what came out. It prints one line per check and exits
0 only if all pass. `cargo test` runs it too.

**Its role among the blueprints:** this one tests a loop that is written and read in the same callback. A sine is held over the
seam for a thousand rounds, and the biggest step anywhere may be 1 percent bigger than the sine's own steepest.
Why not zero: a round can be one frame longer or shorter than what was recorded. The join spreads that frame over 480,
so there the sine is steeper by a third of a percent. **The deliberate break** rounds the length of a bar once and adds it up: it
is 114 frames off after a thousand rounds, and that has to be noticed.

| Scenario | What it proves |
| --- | --- |
| The seam | At two sample rates. The first seam by itself: before its last 10 ms nothing comes back, then exactly the 10 ms from before the first bar, faded in, and then the bar. The hand that lets go and the layer that comes in are one sine. Then a thousand rounds without a step. With no join a step would be noticed. |
| No drift | After a thousand rounds the first frame is on its bar, sample for sample, and every round began on its bar. The bars are worked out a second time with whole numbers and without Orrery. |
| Layers | Four layers of one, two and four bars are what was played, added up, at three tempos and sample rates. The beat is on none of them. |
| Undo | Pressed in the middle of a block: nothing changes before it, 10 ms later the layer is gone, and after Redo every sample is as if nothing had been pressed. |
| Odd moments | Undo while a layer waits, while it is recorded, and in the 10 ms in which it already comes back. A fifth layer, a level that is no number, Stop, Play, Clear. Every tape comes back. |
| A file | The tapes are copied a piece at a time and laid into a second engine. Its layers are those of the first one, bit for bit, two of them at levels of their own. A layer that begins a bar later is noticed. The round is as long as the longest layer, and what comes after it is what it began with. |
| Block sizes | Blocks of 64, 97, 256 and 1024 frames give the same audio, bit for bit, and the same reports. |
| The demo | It is loud enough and never too loud, nothing is lost, and every bar is as loud as written in the test. |
| Allocations | A minute in which everything is pressed asks for no memory in the callback, and frees none. |

## Gaps

What this app needed and does not have. The first part is for the crates' owners, the second is the app's own limits.

| Gap | What the app does instead |
| --- | --- |
| No component records a loop and plays it back. It would need: a clock that is asked for every bar, the frames before the first one, a join before the bar, memory that comes in and goes out through a queue, and layers that can be taken off. | [`src/looper.rs`](src/looper.rs) has all of that. |
| `cantrips` has clips, but they play a sound that is complete. Here a sound is played while it is still being written. | The loop reads its own tape. |
| No crate has ready drums, a bass and pads to try an app with. | [`src/voice.rs`](src/voice.rs), much as in other blueprints. |

| Limit | Why |
| --- | --- |
| A note that you begin a little before the bar is in the loop only by its last 10 ms before it: at the end of every round it comes in with the join. A note that begins earlier than that is cut there. | A first version. What to do with a note that is early is a question of its own. |
| It records its own pads, and no microphone or guitar. | One purpose. Blueprint 20, the demo tape, records what comes in. |
| The tempo is fixed as long as there are layers. | They were played in it. Another tempo needs a time-stretch. |
| Four layers, and at most four bars each. | The memory is known before the callback needs it. |
| Your layers are gone when you close the page or end the app, or when the browser takes the sound away from the page, as a phone can. The page says so. | They are kept by the audio side alone. Save them before. |
| A saved file cannot be opened here again as layers. | It is one sound. |
| With the beat on, the hi-hat in a file is not the very one that you heard. | No two of its strokes have the same noise. Your layers are the same to the bit. |
| In the terminal `--save` writes the demo and not what you have played. | The page is where one plays by hand. |
| The four sounds and the beat are our own numbers. | The checks measure samples. Nobody has judged them by ear yet. |
| `--demo` and playing by hand were not run through a loudspeaker for this version. | The checks run with no device. |

## License

MIT. See [LICENSE](../../LICENSE).
