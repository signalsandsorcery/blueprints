# Blueprint 35: best take

You have played the same four bars three times, and each time something else went wrong. Here the three takes lie under each
other as waves. Swipe across the good part of each, and they become one while you listen. It is built only from Signals & Sorcery
crates.

- **Any stretch from any take,** and it plays round and round while you change it.
- **A cut makes no click, wherever it is,** also when the two takes have nothing to do with each other there.
- **A note that begins on a cut keeps the whole of its attack.** The change is over before the cut.
- **What is saved is what is heard,** to the bit.
- Three takes come with it, each with a wrong note in another bar. Or open your own: WAV or AIFF files whose first frame is
  the downbeat, as [blueprint 20](../20-demo-tape/README.md) writes them with `--record take.wav`.
- The audio callback never allocates. The app would stop if it did.

It runs in a web page and in a terminal. It is in [`next/`](../README.md) because the join is not on crates.io yet.

## The formula

A join + audio files + audio callback + loudspeakers + browser sound + lock-free queue + **the app's own part** = best take. Every component
is a Rust crate that you can use in your own app.

| Component | It gives | What it does here | Where |
| --- | --- | --- | --- |
| [`cantrips`](https://github.com/signalsandsorcery/cantrips-audio-dsp/tree/7b56e3a5dd43ae0b6cbf5ff5623dccac33933b03/crates/cantrips) at `7b56e3a` | A join, clips with fades | Lets one take come in for another before a cut, and one sound for another when you press something. Fades the ends of each take. | [`src/engine.rs`](src/engine.rs), [`src/takes.rs`](src/takes.rs) |
| [`scriptorium-codec`](https://crates.io/crates/scriptorium-codec) 0.1.0 ([source](https://github.com/signalsandsorcery/scriptorium-audio-media)) | Audio files | Reads the takes from WAV and AIFF files, and writes the result. | [`src/takes.rs`](src/takes.rs) |
| [`aethergate`](https://crates.io/crates/aethergate) 0.1.0 ([source](https://github.com/signalsandsorcery/aethergate-audio-platform)) | The audio callback | Is the one interface the engine is written for. It also runs the engine with no device, for tests. | [`src/engine.rs`](src/engine.rs) |
| [`aethergate-cpal`](https://crates.io/crates/aethergate-cpal) 0.1.0 ([source](https://github.com/signalsandsorcery/aethergate-audio-platform)) | Loudspeakers on a computer | Plays the engine on Windows, macOS and Linux. | [`src/main.rs`](src/main.rs) |
| [`aethergate-web`](https://crates.io/crates/aethergate-web) 0.1.0 ([source](https://github.com/signalsandsorcery/aethergate-audio-platform)) | Sound in a browser | Runs the same engine on the page's audio thread. | [`web/src/lib.rs`](web/src/lib.rs) |
| [`runecraft-core`](https://crates.io/crates/runecraft-core) 0.4.1 ([source](https://github.com/signalsandsorcery/runecraft-audio-core)) | A queue with no lock | Carries takes, plans and orders to the audio thread, and back where in the round it is. | [`src/engine.rs`](src/engine.rs) |
| [`runecraft-rt`](https://crates.io/crates/runecraft-rt) 0.4.1 ([source](https://github.com/signalsandsorcery/runecraft-audio-core)) | A guard for the audio thread | Stops the program if the audio callback ever asks for memory. | [`src/main.rs`](src/main.rs) |

### The app's own part

- **The plan:** which take is heard from where, what a swipe does to it, a cut that is dragged, and undo:
  [`src/plan.rs`](src/plan.rs).
- **The player:** it goes round, and takes a new plan at any moment: [`src/engine.rs`](src/engine.rs).
- **The page:** what a swipe and a pulled cut do: [`web/page/app.js`](web/page/app.js). The waves with their colours and cuts, and the
  slider, are [Glyphwork](https://github.com/signalsandsorcery/glyphwork-audio-ui)'s, our component for audio controls.
- **Three takes to try it with**, from plain arithmetic: [`src/demo.rs`](src/demo.rs).

To build it step by step, read the [tutorial](TUTORIAL.md).

## Run it

From the folder `next/` (see the [root README](../../README.md) for what to install):

```sh
cargo run --release -p best-take-web                               # builds the page, and prints where it is
cargo run --release -p best-take                                   # take A, with its wrong note in bar 2
cargo run --release -p best-take -- --use B 2.5 5                  # bar 2 from take B: no wrong note is left
cargo run --release -p best-take -- --use B 2.5 5 --save best.wav  # no audio device needed
cargo run --release -p best-take -- a.wav b.wav c.wav --use C 0 3.2 --use B 7.5 10
cargo run --release -p best-take -- --self-test                    # no audio device needed
```

A file that is there already is left alone; `--replace` writes over it.

In the page: swipe across a stretch of a take and it is heard from there. Drag a cut in the upper wave to move it, tap any
wave to go to a place. `A`, `B` and `C` take that take from the place that is heard to the next cut, `Z` takes the last
change back, and Space plays. Save WAV gives you the result.

In a terminal, times are in seconds from the first frame. A later `--use` goes over an earlier one. It plays on Windows, macOS and Linux
through the system's default output device, which must have the takes' sample rate; `--save` takes any from 8 to 192 kHz.

## How it works

```text
 control thread                          audio thread (the device's callback)
 ──────────────                          ───────────────────────────────────
 files ──► Takes ──┐                    what is heard now ──┐
                   ├─► Control ─ ring ─►                    ├─► Join ──► device
 swipe ──► Plan ───┘          ◄─ ring ─  what comes after it ┘
```

1. **A plan is a short list:** from this frame on, this take. Swiping, dragging and undoing change the list and no sound.
2. **The sound is made while it plays.** For each frame the player looks up which take is heard, and reads it there. In the
   10 ms before a cut it reads the next take as well, and the two gains add up to 1.
3. **The takes' ends are made ready once,** when they are read: up from silence in the first 3 ms, down to it in the last
   10 ms. So the round has no step where it begins again, whichever takes are heard there.
4. **Every change is the same thing to the player:** a new plan, Play, Stop, another place. What is heard now goes, and what
   comes after it is joined to it, by the same join. Where the old plan and the new one say the same, nothing changes at all.
5. **The saved file is made by the function that the player calls.** The two cannot differ.

| File | What it holds | Crates |
| --- | --- | --- |
| [`src/plan.rs`](src/plan.rs) | The pieces, swiping, dragging, undo | `cantrips` |
| [`src/takes.rs`](src/takes.rs) | Reading and writing files, three takes in memory | `scriptorium-codec`, `cantrips` |
| [`src/engine.rs`](src/engine.rs) | The sound of a plan, the control side, the audio side and the rings between them | `cantrips`, `runecraft-core`, `aethergate` |
| [`src/demo.rs`](src/demo.rs) | Three takes of one melody | none |
| [`src/selftest.rs`](src/selftest.rs) | The headless checks | `aethergate` (offline), `blueprint-testkit` |
| [`src/main.rs`](src/main.rs) | The terminal, the real device | `aethergate-cpal`, `runecraft-rt` |
| [`web/`](web/) | The page. Its audio thread has one copy of the engine; the page itself has another, for the files, the plan and Undo | `aethergate-web` |

### A decision worth copying

**One function makes the sound, for the ear and for the file.** It has no state: takes, plan and place go in, samples come
out. So a plan can change at any frame, blocks can have any size, and a test can ask for any stretch of it.

## The self-test

`--self-test` builds the same engine, renders with no device and checks what came out. It prints one line per check and
exits 0 only if all pass. `cargo test` runs it too.

The page has a test of its own, `web/dist/test.html`: it renders in the browser, compares every sample with the takes and
with the saved file, and works the real controls.

**Its role among the blueprints:** this one tests a cut between two recordings, at any sample. No other blueprint tests that.
The first scenario puts the same take in all three lanes, so that no cut may change anything. **The deliberate break** is there
too: one lane that lies a single frame late has to be noticed.

| Scenario | What it proves |
| --- | --- |
| One take three times | 1000 plans with cuts at any frame give the take, bit for bit. So does the player, while it gets a new plan every 1.3 ms for two rounds. |
| Two tones | 480 cuts at every phase between two tones: no step beyond the tone's own and the join's slope, and never louder than the louder of the two. |
| Own samples | Outside of the joins every sample is the chosen take's own, and the first one after a cut is whole, also with 60 cuts 10 ms apart. A cut, and Play, come in at their height on each of the 480 frames, and a join that is one frame late is noticed. |
| The loop's end | A cut dragged to within 10 ms of the end, or of the beginning, where the round comes round as well: no click, and the file is what is heard. |
| Two performances | The same phrase played twice. A cut in a rest is not there at all. For one in a held note see [Gaps](#gaps). |
| Hands | A minute of swipes, dragged cuts, jumps, Stop and Play makes no click. |
| Stop and play | It stands where it was stopped, and the first sample at the place you go to is whole. |
| Block sizes | Blocks of 128, 256 and ragged sizes give the same audio, bit for bit, while the plan changes. |
| The demo | With bar 2 from take B none of the three wrong notes is left. A fingerprint of the result. |
| Allocations | A minute with a hand on every control allocates nothing, and takes that are exchanged are not freed in the callback. |

## Gaps

What this app needed and does not have. The first part is for the crates' owners, the second is the app's own limits.

| Gap | What the app does instead |
| --- | --- |
| A cut in a held note can be heard as a short dip, because two performances are never in step. In the demo's long note the 10 ms of the join are 1.7 dB softer than the softer take, in the middle of 200 cuts, and 2.9 dB in the worst. If two waves are exactly opposite, they cancel out for a moment: below half their level for 3.5 ms. | Nothing. Cut in a rest, or just before a new note. |
| No crate looks for the best place for a cut near the one you chose. | The cut is where you put it. |
| No crate converts a sample rate for a whole take. | The takes must be at one rate, and in a terminal the device too. |

| Limit | Why |
| --- | --- |
| It records nothing. | One purpose. [Blueprint 20](../20-demo-tape/README.md) records takes that lie on their downbeat. |
| A take cannot be moved in time. | It would hide that one lies wrong. Blueprint 20 moves one with `--shift`. |
| Three takes, 64 pieces, at most five minutes. | A plan has a fixed size, so that it can go to the audio thread as it is. |
| A piece lasts at least 10 ms. What would be left of a neighbour and is shorter goes with it. | So each cut has its whole join to itself. |
| Of a file its first channel is taken. | A take is one voice or one instrument. |
| `best-take` without `--save` was not run through a loudspeaker for this version. The demo's melody has not been judged by ear. | The checks run with no device. |
| The page was not tried on a real phone or in Firefox. | It was measured in Chrome and WebKit, at the sizes of a desktop, a phone, a small phone and one on its side. |

## License

MIT. See [LICENSE](../../LICENSE).
