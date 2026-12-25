# Blueprint 26: the piano roll

Draw notes, hear them, and change them while they sound. Up to sixteen bars go round in a loop. Drag a note that is
sounding and it ends at once, make it longer and it sounds on, and no key ever hangs. It is built only from Signals &
Sorcery crates.

It is in [`next/`](../README.md) because it opens and saves MIDI files with a crate that is not on crates.io yet.

- **Changes while it plays.** Only the note you change is touched. All others sound on, down to the last sample.
- **A drag is one step.** Undo takes back a whole drag, two hundred steps deep. Each step has its name.
- **One note for each key at a time.** Where two would overlap, the earlier one ends as the later one begins.

## The formula

Sequencer + tempo and meter + sampler + MIDI files + loudspeakers + **the app's own notes** = a piano roll. Every component is a Rust
crate that you can use in your own app.

| Component | It gives | What it does here | Where |
| --- | --- | --- | --- |
| [`procession`](https://crates.io/crates/procession) 0.1.0 ([source](https://github.com/signalsandsorcery/procession-timeline-engine)) | A sequencer | Puts every note on its exact frame, and works out what a change means for the notes that sound. | [`src/clip.rs`](src/clip.rs), [`src/engine.rs`](src/engine.rs) |
| [`orrery-time`](https://github.com/signalsandsorcery/orrery-musical-time/tree/8f1e3c6bc7352d15419ccaefa1fafea9d39708bd/crates/orrery-time) at `8f1e3c6` | Tempo and meter | Says on which frame a beat falls. | [`src/clip.rs`](src/clip.rs) |
| [`cantrips`](https://github.com/signalsandsorcery/cantrips-audio-dsp/tree/7b56e3a5dd43ae0b6cbf5ff5623dccac33933b03/crates/cantrips) at `7b56e3a` | A sampler, held keys and a limiter | Plays the piano, one tone for every six keys, keeps a quick tap sounding for 20 ms, and keeps the sum below full level. | [`src/sound.rs`](src/sound.rs), [`src/engine.rs`](src/engine.rs) |
| [`aethergate`](https://crates.io/crates/aethergate) 0.1.0 ([source](https://github.com/signalsandsorcery/aethergate-audio-platform)) | The audio callback | Is the one interface the engine is written for, with a device or without one. | [`src/engine.rs`](src/engine.rs) |
| [`aethergate-cpal`](https://crates.io/crates/aethergate-cpal) 0.1.0 ([source](https://github.com/signalsandsorcery/aethergate-audio-platform)) | Loudspeakers on a computer | Plays it on Windows, macOS and Linux. | [`src/main.rs`](src/main.rs) |
| [`aethergate-web`](https://crates.io/crates/aethergate-web) 0.1.0 ([source](https://github.com/signalsandsorcery/aethergate-audio-platform)) | Loudspeakers in a browser | Plays the same engine in a web page. | [`web/src/lib.rs`](web/src/lib.rs) |
| [`runecraft-core`](https://crates.io/crates/runecraft-core) 0.4.1 ([source](https://github.com/signalsandsorcery/runecraft-audio-core)) | Queues that never lock | Carry the notes from the control side to the audio side. | [`src/engine.rs`](src/engine.rs) |
| [`runecraft-rt`](https://crates.io/crates/runecraft-rt) 0.4.1 ([source](https://github.com/signalsandsorcery/runecraft-audio-core)) | A guard for the audio thread | Stops the program if the audio callback ever asks for memory. | [`src/main.rs`](src/main.rs) |
| [`scriptorium-midi`](https://github.com/signalsandsorcery/scriptorium-audio-media/tree/f2d5139b9c338bce6f1a287b4546b2123a31b673/crates/scriptorium-midi) at `f2d5139` | MIDI files | Reads a file into notes, tempo and meter, and writes the clip as a file. | [`src/midi.rs`](src/midi.rs) |
| [`scriptorium-codec`](https://crates.io/crates/scriptorium-codec) 0.1.0 ([source](https://github.com/signalsandsorcery/scriptorium-audio-media)) | WAV files | Writes what you hear to a file. | [`src/main.rs`](src/main.rs) |

### The app's own part

- **The notes, every change to them, and Undo:** [`src/document.rs`](src/document.rs).
- **The piano:** five overtones for each tone, made with plain arithmetic, behind a trait of three functions: begin a note, end
  it, render. Anything that has these can play in its place: [`src/sound.rs`](src/sound.rs).
- **One region for each note.** That is what lets a change touch one note only: `timeline` in
  [`src/clip.rs`](src/clip.rs).

To build it step by step, read the [tutorial](TUTORIAL.md).

## Run it

From the folder `next/` (see the [root README](../../README.md) for what to install):

```sh
cargo run --release -p piano-roll                        # list the notes of the example
cargo run --release -p piano-roll -- --play              # play them in a loop until Enter
cargo run --release -p piano-roll -- --render notes.wav  # write them to a WAV file
cargo run --release -p piano-roll -- --save notes.mid    # write them to a MIDI file
cargo run --release -p piano-roll -- --open song.mid --render song.wav   # hear a MIDI file of your own
cargo run --release -p piano-roll -- --self-test         # no audio device needed
```

A file that is there already is left alone; `--replace` writes over it.

## Run it in a browser

[`web/`](web/) is where notes are drawn. **Open** takes a MIDI file, also one that is dropped on the page, and **Save**
writes the notes to one. The page says what a file had that the roll does not hold, and why a file was not opened.

```sh
rustup target add wasm32-unknown-unknown   # once
cargo run --release -p piano-roll-web      # writes web/dist/piano-roll.html
```

The result is one HTML file of about 730 KB with everything in it. Put it on any web host that serves `https`, or
double-click it. It loads nothing from anywhere and sends nothing.

| Browser | Checked |
| --- | --- |
| Chrome 159 on macOS | All of `test.html`, and playing from a double-clicked file |
| WebKit 26 on macOS (Playwright's build, not the Safari app) | All of `test.html`, and playing from a double-clicked file |
| Firefox, Safari itself, Edge, a real phone | Not yet. If a browser refuses the sound, the page says so. |

## How it works

```text
 control                                        audio (the device's callback)
 ───────                                        ─────────────────────────────
 Clip ──► Timeline ──► Sequencer ─── ring ───►  Player ──► instrument ──► limiter ──► device
 a key pressed by hand ───────────── ring ──────────────►
```

**The notes on the screen are drawn by [Glyphwork](https://github.com/signalsandsorcery/glyphwork-audio-ui)'s piano roll,**
our component for audio controls. It draws what it is given and says what a hand does: draw, move, lengthen, listen. The
engine makes the change and gives the notes back, so there is one set of rules, it is in Rust, and `cargo test` covers it.

In a browser the same module runs twice. On the page it holds the notes and makes the changes. On the audio thread it plays
them. After each change the page sends all notes across, up to 1,024 of them.

**What happens to a note that sounds when you change it:**

| The change | What you hear |
| --- | --- |
| Taken out, moved, or put on another key | It ends at once. In its new place it is heard the next time round. |
| A new end that is still to come | It sounds on and ends there. |
| A new end that is already past | It ends at once. |
| Another velocity | It sounds on as it began. The new velocity is heard the next time round. |
| Anything done to other notes | Nothing. |

"At once" is a hundredth of a second ahead of the audio, or three of the device's blocks if that is longer.

## The self-test

`--self-test` runs the whole engine with no device. It prints one line per check and exits 0 only if all pass. `cargo test`
runs it too.

**Its role among the blueprints:** this one tests changing notes while they sound. A note that is moved, cut or taken out in
the middle has to end, all others have to sound on, and no key may hang. No other blueprint changes a note that sounds.

| Scenario | What it proves |
| --- | --- |
| Two bars | Every note starts and ends on its frame, and the audio equals that of a sampler that knows nothing of sequencers, to −90 dB. |
| Changed while it sounds | Four long notes, each changed in another way. The audio is that of a list worked out by hand. **The deliberate break:** the note that was taken out sounds on, and the check has to fail. |
| A storm of changes | Half a minute of adding, dragging, cutting, pasting and Undo, about sixteen a second. After each, every key that sounds belongs to a note that is there. After Stop nothing sounds. |
| Tempo and length | The playhead a page draws is where the audio is, through changes of tempo and length. |
| Without a loop | It plays once and stops at the end. |
| Keys by hand | A key sounds from its press until it is let go. One that is let go at once, before the next block, sounds for 20 ms. |
| Block sizes | Blocks of 128 frames and ragged ones give the same audio, bit for bit. |
| Allocations | 21 s of 1,024 notes ask for no memory. |

## Gaps

What this app needed and does not have. The first part is for the crates' owners, the second is the app's own limits.

| Gap | What the app does instead |
| --- | --- |
| `procession` 0.1.0 has no transport that stops at the end of the timeline by itself. | The engine looks for the end each time it compiles, and stops: `pump` in [`src/engine.rs`](src/engine.rs). |
| `procession` 0.1.0 begins a region again when its notes changed, and every note in it. | Each note is a region of its own, on a lane for its key. |
| `scriptorium-midi` is not on crates.io. | The app is in `next/` and names it by a commit. |

| Limit | Why |
| --- | --- |
| A MIDI file is opened into one clip: all its tracks and channels together, its first tempo and meter, its first sixteen bars, and one note for each key at a time. | That is what this roll holds. What a file had beyond it is counted and said, never dropped in silence: [`src/midi.rs`](src/midi.rs). |
| A file on a film's clock, one with no notes, one of more than 1 MiB, and one with more than 1,024 notes in its first sixteen bars are refused, each with its reason. | The first has no bars, and the others are no clip for this roll. |
| Files from other programs have been read with `scriptorium-midi`: three of them, and a second reader of another make found the same notes in each. This blueprint's own tests open only files that they make. | Those three are not in this repository. |
| The page keeps no notes when it is reloaded. | Save writes them to a file. While the notes are in no file, the page asks before it is left. |
| A change of notes asks for memory on the browser's audio thread, between two callbacks. | The sequencer lives there. The callback itself asks for none. |
| One sound. | This blueprint is about the notes. |

## License

MIT. See [LICENSE](../../LICENSE).
