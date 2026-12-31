# Blueprint 30: the clip launcher

A grid of loops. Press one while the others play: it waits, and begins on the next bar. So you build a song out of pieces,
live, in a browser or in a terminal. It is built only from Signals & Sorcery crates.

- **Twenty loops** on five tracks come with it. They all use the same five notes, so every one fits every other one.
- **A scene** is a whole row: one press starts it everywhere on the same bar.
- **To the frame:** a clip begins on exactly the frame that the bar begins on, at any tempo and any sample rate.
- **Changed your mind?** What still waits can be taken back.
- **No clicks:** a clip that has to go falls silent in the five milliseconds before the bar.
- **Save** writes what you have played as a WAV file, sample for sample.
- The audio callback never allocates. The app would stop if it did.

It is in [`next/`](../README.md) because its clips are not on crates.io yet.

## The formula

Musical time + clips + audio callback + loudspeakers + lock-free queue + audio files + **the app's own part** = clip
launcher. Every component is a Rust crate that you can use in your own app.

| Component | It gives | What it does here | Where |
| --- | --- | --- | --- |
| [`orrery-time`](https://crates.io/crates/orrery-time) 0.4.1 ([source](https://github.com/signalsandsorcery/orrery-musical-time)) | Musical time | Says on which frame a beat falls, with no error that grows. | [`src/set.rs`](src/set.rs) |
| [`cantrips`](https://crates.io/crates/cantrips) 0.6.0 ([source](https://github.com/signalsandsorcery/cantrips-audio-dsp)) | Clips | Adds each round of a loop to what plays, and fades out the one that goes. | [`src/engine.rs`](src/engine.rs) |
| [`aethergate`](https://crates.io/crates/aethergate) 0.2.0 ([source](https://github.com/signalsandsorcery/aethergate-audio-platform)) | The audio callback | Is the one interface the engine is written for. It also runs the engine with no device, for tests and for saving. | [`src/engine.rs`](src/engine.rs) |
| [`aethergate-cpal`](https://crates.io/crates/aethergate-cpal) 0.2.0 ([source](https://github.com/signalsandsorcery/aethergate-audio-platform)) | Loudspeakers on a computer | Plays the engine on Windows, macOS and Linux. | [`src/main.rs`](src/main.rs) |
| [`aethergate-web`](https://crates.io/crates/aethergate-web) 0.2.0 ([source](https://github.com/signalsandsorcery/aethergate-audio-platform)) | Loudspeakers in a browser | Plays the same engine in a web page. | [`web/src/lib.rs`](web/src/lib.rs) |
| [`runecraft-core`](https://crates.io/crates/runecraft-core) 0.4.1 ([source](https://github.com/signalsandsorcery/runecraft-audio-core)) | A queue with no lock | Carries what you press to the audio thread, and back what waits, begins and ends. | [`src/engine.rs`](src/engine.rs) |
| [`runecraft-rt`](https://crates.io/crates/runecraft-rt) 0.4.1 ([source](https://github.com/signalsandsorcery/runecraft-audio-core)) | A guard for the audio thread | Stops the program if the audio callback ever asks for memory. | [`src/main.rs`](src/main.rs) |
| [`scriptorium-codec`](https://crates.io/crates/scriptorium-codec) 0.3.0 ([source](https://github.com/signalsandsorcery/scriptorium-audio-media)) | Audio files | Writes what you have played. | [`src/performance.rs`](src/performance.rs) |

### The app's own part

- **What happens on the bar:** what waits, what goes, what begins again: [`src/engine.rs`](src/engine.rs).
- **The grid and its twenty loops,** written as lines of text: [`src/set.rs`](src/set.rs), [`src/loops.rs`](src/loops.rs).
- **A performance as a list of presses,** and playing it once more for the file:
  [`src/performance.rs`](src/performance.rs).

To build it step by step, read the [tutorial](TUTORIAL.md).

## Run it

From the folder `next/` (see the [root README](../../README.md) for what to install):

```sh
cargo run --release -p clip-launcher                                    # play by hand
cargo run --release -p clip-launcher -- --demo                          # a performance that comes with it
cargo run --release -p clip-launcher -- --play "1:1 5:2 9:c3 13:-"      # your own, written down
cargo run --release -p clip-launcher -- --demo --tempo 97.3 --save song.wav   # as a file, no audio device needed
cargo run --release -p clip-launcher -- --self-test                     # no audio device needed
```

A file that is there already is left alone; `--replace` writes over it, also as `save --replace <file>` while you play by hand.

It plays on Windows, macOS and Linux through the system's default output device. By hand you type a press and Enter:

| Press | What happens |
| --- | --- |
| `2` | Scene 2 begins on the next bar. A track that has nothing in that row ends. |
| `c2` | The clip of track C in scene 2 begins on the next bar. |
| `c-`, `-` | Track C ends on the next bar, or every track. |
| `c.` | Track C goes on as it is: what waited there is taken back. |
| `.` | Silence, now. |
| `save song.wav` | Writes what you have played since the first clip. |

`--play` takes the same presses, each with the bar that it happens on.

## Run it in a browser

[`web/`](web/) is the same engine in a web page: the grid, a tempo, and Save. Press a clip that waits to take it back, and one
that plays to end it. **Undo** is one more press: what played before comes back on the next bar, and the file has it as you heard it.
In silence only the tempo can be taken back. If you have played something that is in no file, the browser asks before the page is left or loaded again.

```sh
cargo run --release -p clip-launcher-web         # writes 30-clip-launcher/web/dist/clip-launcher.html
```

The result is one HTML file with everything in it. Put it on any web host that serves `https`, or double-click it. The
build also writes `web/dist/test.html`, the same page with one more button, which works the real controls and reports.

`cargo test --release -p clip-launcher-web` calls the engine's functions in the order the page does, and counts that a
minute of playing asks for no memory.

## How it works

```text
 control thread                               audio thread (the device's callback)
 ──────────────                               ───────────────────────────────────
 a press ─────────────── ring ──────────────► it waits
                                              ... 5 ms before the bar: what has to go falls silent
                                              on the bar's frame: the block is split, the clip begins ──► device
                        ◄── ring ──────────── "waits until frame n", "begins", "ends", "beat 17"
```

1. **The audio thread decides.** A program that starts a sound "in 1.2 seconds" is late by as much as the system is busy.
   Here a press is only put in the queue. The audio thread knows the frame of the next bar and splits its block there.
2. **Every bar's frame is worked out from the first one.** At 97.3 beats a minute and 44 100 Hz a bar lasts 108 776.978 frames.
   A clock that adds up rounded bars is wrong by a little more on every bar. Orrery rounds each bar by itself.
3. **A round ends when its bars are over, not when its sound is.** The next round begins on the frame of its bar. So a loop of one
   bar and a loop of four bars are still together after an hour.
4. **The old clip leaves before the bar, the new one begins on it.** A new clip needs no fade, so its first drum hit is whole. If you
   press in the last five milliseconds, the new clip is still on time, and the old one fades out behind the bar.
5. **With nothing playing, the first clip begins at once.** The bars are counted from it.

| File | What it holds | Crates |
| --- | --- | --- |
| [`src/set.rs`](src/set.rs) | The grid and the clock | `orrery-time`, `cantrips` |
| [`src/loops.rs`](src/loops.rs) | Twenty loops, written as text | |
| [`src/engine.rs`](src/engine.rs) | The control side, the audio side and the rings between them | `aethergate`, `runecraft-core`, `cantrips` |
| [`src/performance.rs`](src/performance.rs) | What was pressed, written performances, the WAV file | `scriptorium-codec`, `aethergate` (offline) |
| [`src/selftest.rs`](src/selftest.rs) | The headless checks | `aethergate` (offline), `blueprint-testkit` |
| [`src/main.rs`](src/main.rs) | The terminal, the real device | `aethergate-cpal`, `runecraft-rt` |

### A decision worth copying

**Save the presses, not the sound.** The app does not record. It keeps a list of what was pressed on which frame. To save, the
same engine plays that list once more with no device, much faster than you can listen. The list is small, and the
self-test shows that the file is what was heard, bit for bit.

## The self-test

`--self-test` builds the same engine, renders with no device and checks what came out. It prints one line per check and
exits 0 only if all pass. `cargo test` runs it too.

**Its role among the blueprints:** this one tests starts to the frame. A clip that is started by hand while others play
begins on the frame of its bar. The self-test works that frame out a second time with whole numbers and without
Orrery. **The deliberate break** is in the first scenario: a start that is one frame late has to be noticed.

| Scenario | What it proves |
| --- | --- |
| On its bar | 120 starts at six tempos and five sample rates, pressed at any time: the frame is the bar's, and from it on the samples are the clip's. |
| Round and round | Loops of one, two and three bars begin every round on its bar, 120 bars long. |
| A scene | All its clips begin on one frame, an empty track ends there, and Stop is silent from the bar on. |
| Waiting | A clip that waits says so, and until which frame. Taken back, the sound is the same as if nothing had been pressed. |
| Late hands | 400 presses, more than half of them in the last five milliseconds before a bar, make no step larger than the tones and the fades can make. |
| Saved | The file is what was heard, sample for sample, also when it began at an odd time. |
| Block sizes | Blocks of 128, 256 and ragged sizes give the same audio, bit for bit. |
| The loops | One clip on every track stays below full level, and a fingerprint of the demo. |
| Allocations | A minute with a press in every block allocates nothing on any thread. |

## Gaps

What this app needed and does not have. The first part is for the crates' owners, the second is the app's own limits.

| Gap | What the app does instead |
| --- | --- |
| No published crate starts things on the next bar while others play. `procession` plays a timeline that is known beforehand. | `engine.rs`: what waits, and the split of the block. |
| `cantrips` has clips, but none that goes round. | A new clip for each round. |
| No crate has ready drums, a bass and pads to try an app with. | `loops.rs`, much as in blueprints 13, 26 and 29. |

| Limit | Why |
| --- | --- |
| The loops are its own. Your files cannot be put in the grid. | A file has its own tempo, and changing that needs a time-stretch. |
| A press happens on the next bar, never on the next beat or in four bars. | One rule is enough to learn it, and it is one line to change. |
| In the page, Save writes what you played since it was last silent. | A performance begins with the first clip and ends with the last. |
| Another tempo means another set, and everything halts for it. | The loops are made for the tempo, note by note. |
| Four beats in a bar. | The loops are written in sixteenths, sixteen to a bar. |

## License

MIT. See [LICENSE](../../LICENSE).
