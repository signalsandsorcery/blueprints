# Blueprint 01: the wave editor

Open a recording, cut it, fade it, repair it down to the single sample, and save it. Every step can be undone. It is built
only from Signals & Sorcery crates on crates.io.

- Cut, copy, paste, delete, trim, fade in and out, gain, normalize and reverse, on any stretch of a WAV or AIFF file.
- **An edit costs nothing.** The audio never changes. An edit is a short list of pieces that says which samples to read, so
  cutting 100 seconds out of ten minutes takes about 2 milliseconds.
- **Undo is exact.** Cut something and paste it back, or undo a thousand edits: the file is there again, bit for bit.
- **What you save is what you heard.** The player and the saved file read the same list with the same code.
- No click where two pieces meet: their sound is faded over for 5 milliseconds. Turn that off, and the join is exactly as
  cut.
- Your files stay on your device.

## The formula

Audio files + sampler, decibels and peak meter + audio callback + loudspeakers + lock-free queue + **the app's own part** =
wave editor. Every component is a Rust crate that you can use in your own app.

| Component | It gives | What it does here | Where |
| --- | --- | --- | --- |
| [`scriptorium-codec`](https://crates.io/crates/scriptorium-codec) 0.3.0 ([source](https://github.com/signalsandsorcery/scriptorium-audio-media)) | Audio files | Reads WAV and AIFF, and writes WAV with 16 or 24 bits or as floats, both in pieces, so that a page can draw in between. | [`src/save.rs`](src/save.rs) |
| [`cantrips`](https://crates.io/crates/cantrips) 0.6.0 ([source](https://github.com/signalsandsorcery/cantrips-audio-dsp)) | Sampler, decibels, peak meter | Converts a copied stretch to another file's sample rate when you paste it there, and finds the largest sample for Normalize. | [`src/sound.rs`](src/sound.rs) |
| [`aethergate`](https://crates.io/crates/aethergate) 0.2.0 ([source](https://github.com/signalsandsorcery/aethergate-audio-platform)) | The audio callback | Is the one interface the engine is written for. It also runs the engine with no device, for the tests. | [`src/engine.rs`](src/engine.rs) |
| [`aethergate-cpal`](https://crates.io/crates/aethergate-cpal) 0.2.0 ([source](https://github.com/signalsandsorcery/aethergate-audio-platform)) | Loudspeakers on a computer | Plays the edit on Windows, macOS and Linux. | [`src/main.rs`](src/main.rs) |
| [`aethergate-web`](https://crates.io/crates/aethergate-web) 0.2.0 ([source](https://github.com/signalsandsorcery/aethergate-audio-platform)) | Loudspeakers in a browser | Plays the same edit in a web page. | [`web/src/lib.rs`](web/src/lib.rs) |
| [`runecraft-core`](https://crates.io/crates/runecraft-core) 0.4.1 ([source](https://github.com/signalsandsorcery/runecraft-audio-core)) | A queue with no lock | Carries each new edit to the audio thread, and back what plays from where. | [`src/engine.rs`](src/engine.rs) |
| [`runecraft-rt`](https://crates.io/crates/runecraft-rt) 0.4.1 ([source](https://github.com/signalsandsorcery/runecraft-audio-core)) | A guard for the audio thread | Stops the program if the audio callback ever asks for memory. | [`src/main.rs`](src/main.rs) |

### The app's own part

- **The list of pieces**, with fades, joins and reading backwards: [`src/edit.rs`](src/edit.rs). No published crate has one
  that counts in samples. A candidate for `procession`, whose regions count in beats.
- **Undo, Redo and the clipboard:** [`src/document.rs`](src/document.rs).
- **The outline of a file**, for the drawn wave: [`src/sound.rs`](src/sound.rs). A candidate for `scriptorium-codec`.
- **A recording to begin with**, from plain arithmetic: [`src/demo.rs`](src/demo.rs).
- **Running an engine inside a browser's audio thread, the clock of what is heard, and handing sounds to it**:
  [`web/src/lib.rs`](web/src/lib.rs) and the shared page scripts. A candidate for `aethergate-web`.

More on these under [Gaps](README.md#gaps). To build it step by step, read the [tutorial](TUTORIAL.md).

## Run it

[`web/`](web/) is the editor to work with, see below. The command line does the same edits, in the order you give them. From
the repository root (see the [root README](../../README.md) for what to install):

```sh
cargo run --release -p wave-editor                                   # hear the recording it comes with
cargo run --release -p wave-editor -- --at 6.6:7.2 --delete --play   # without the noise in its middle
cargo run --release -p wave-editor -- take.wav --at 1.5:9 --trim --at 0:0.5 --fade-in --at all --normalize --save out.wav
cargo run --release -p wave-editor -- --help                         # every edit
cargo run --release -p wave-editor -- --self-test                    # no audio device needed
```

A file that is there already is left alone; `--replace` writes over it.

It plays on Windows, macOS and Linux through the system's default output device. If the device has another sample rate than
the file, the edit is converted to play. A saved file always has the rate of the file you opened.

## Run it in a browser

```sh
rustup target add wasm32-unknown-unknown        # once
cargo run --release -p wave-editor-web          # writes web/dist/wave-editor.html
```

The result is one HTML file of about 470 KB with everything in it. Put it on any web host that serves `https`, or
double-click it. It loads nothing from anywhere and sends nothing.

- A recording is open already, with things to repair: silence at both ends, a noise in the pause, and a second half that is
  too soft. Open your own file with the button, or drop it anywhere on the page.
- Drag across the wave to select. Drag an edge to move it, or hold Shift. A double click selects everything.
- Scroll, or pinch with two fingers, to zoom until you see single samples. The narrow wave on top shows where you are.
- With nothing selected, the fades, Reverse, Normalize and Gain change the whole file.
- **Snap to zero** moves both ends of a selection to the nearest place where the wave rises through zero, if there is one
  within 10 milliseconds.

| Key | What it does |
| --- | --- |
| Space | Play the selection, or from the place you pressed. Again to stop. L turns the loop on and off |
| Ctrl or ⌘ with X, C, V, A, S | Cut, copy, paste, select all, save |
| Ctrl or ⌘ with Z | Undo. With Shift, or Ctrl Y: Redo |
| Delete | Delete the selection |
| ← →, Home, End | Move the place. With Shift: the end of the selection |
| + − | Zoom |
| Escape | Select nothing |

| Browser | Checked |
| --- | --- |
| Chrome 159 on macOS | All of `test.html` |
| WebKit 26 on macOS (Playwright's build, not the Safari app) | All of `test.html` |
| Firefox, Safari itself, Edge, a real phone | Not yet. If a browser refuses the sound, the page says so. |

### How the page works

The engine runs in an AudioWorklet, as in [blueprint 05](../05-all-platform-drum-machine/README.md#how-the-page-works),
with the same shared parts from [`crates/blueprint-web`](../../crates/blueprint-web/).

**The file is open on the page's thread.** It starts the same WebAssembly module a second time, and that one reads the file,
does the edits, draws and saves. The audio thread gets the samples once, when you first press Play. After that each edit is
sent as a short list of numbers, and the sound plays on.

**The wave is [Glyphwork](https://github.com/signalsandsorcery/glyphwork-audio-ui)'s,** our component for audio controls. The times
above it, the zoom and Snap to zero are the page's own.

**The browser's audio runs at the file's own sample rate,** so nothing is converted between the edit and what the worklet
puts out. If your loudspeaker runs at another rate, the browser converts at the very end.

### The page's proof

`cargo test` runs the worklet's functions natively under the guarded allocator, with an empty engine; the self-test counts
with edits in it. The build also writes `web/dist/test.html`,
the same page with one more button. It works the real page and measures what the worklet put out; the loudspeaker stays
silent. The saved files are read by a few lines of the test's own.

| Check | What it proves |
| --- | --- |
| Cut and paste | Pasted where it was cut, the saved file is the opened one, bit for bit. At 48 and 44.1 kHz. |
| Saved is heard | After seven edits, the saved file is what the worklet put out, bit for bit, and then there is silence. |
| Undo and Redo | With every edit undone it is the file; with every edit done again it is what it was. |
| Joins | With smoothing off, exactly the two sides. With it on, only the 5 ms before the join differ. |
| Loop | Three rounds begin on their frames. |
| Speed | In a file of ten minutes, cutting out 100 seconds takes 1.5 to 3 ms in Chrome and WebKit, on an Apple laptop. |
| The page | Dragging, playing and stopping, editing while it plays and during a drag, zooming to 16 samples, the keys, a file it cannot read, pasting from a file at another rate. |
| After a lock | If the browser stops the sound, the page shows it, and one press starts it again. |

## How it works

```text
 the file, never changed   ├───────────────────────────────────────────┤

 a cut in the middle       ├───────────────┤       ├───────────────────┤
 the list                  [0 .. 20 000]           [35 000 .. 60 000]
```

1. **A file becomes a [`Sound`](src/sound.rs):** samples in memory that nothing ever writes to.
2. **An [`Edit`](src/edit.rs) is a list of pieces.** A piece says which frames of a sound to play, in which direction, how
   loud, and with which fades. Every command makes a new list and leaves the old one alone.
3. **Two pieces that follow on from each other become one again.** So a paste where the cut was leaves no join, and nothing
   to smooth.
4. **A join is smoothed when it is read.** Over the last 5 ms before a cut, the next piece rises, read from ahead of its own
   beginning. Its first frame is whole again, so a drum that begins there keeps its attack.
5. **The callback reads the list,** block by block. It adds a fade of its own only where the playing itself jumps: a start in
   the middle, a stop, the turn of a loop, or an edit under the playhead.
6. **Saving reads the same list** from its beginning to its end.

| File | What it holds | Crates |
| --- | --- | --- |
| [`src/sound.rs`](src/sound.rs) | Audio that never changes: reading a file, its outline, another sample rate | `scriptorium-codec`, `cantrips` |
| [`src/edit.rs`](src/edit.rs) | The list of pieces, and reading it | `cantrips` |
| [`src/document.rs`](src/document.rs) | The commands, Undo and Redo, the clipboard | `cantrips` |
| [`src/engine.rs`](src/engine.rs) | The control side, the audio side and the rings between them | `aethergate`, `runecraft-core` |
| [`src/save.rs`](src/save.rs) | Writing the file | `scriptorium-codec` |
| [`src/demo.rs`](src/demo.rs) | The recording to begin with | `scriptorium-codec` |
| [`src/selftest.rs`](src/selftest.rs) | The headless checks | `aethergate` (offline), `blueprint-testkit` |
| [`src/main.rs`](src/main.rs) | The terminal and the real device | `aethergate-cpal`, `runecraft-rt` |
| [`web/`](web/) | The web page | `aethergate-web` |

### A decision worth copying

**A fade is written in the sound's own frames, with whole numbers.** It says "silent at frame 5 000, full at frame 9 000 of
the file" and not "over the first half of this piece". So a faded piece can be cut in two, moved or turned round, and every
sample keeps exactly the level it had. No edit has to know about fades.

## The self-test

`--self-test` does the edits and plays them with no device, and checks what came out. It prints one line per check and
exits 0 only if all pass. `cargo test` runs it too. The file is noise, in which every frame differs from every other. What an
edit should give is worked out beside it by moving samples in a plain list.

**Its role among the blueprints:** this one tests the join between a file and a list of edits over it. The samples are read out of
order, backwards and in pieces while they play, and the list can change under the player. No other blueprint tests that.
**The deliberate break** is under Joins: with smoothing off, a cut in the middle of a wave has to be found as a click.

| Scenario | What it proves |
| --- | --- |
| Cut and paste | At the same place it is the file bit for bit, smoothing on or off, and one piece again. So is a stretch turned round, cut, pasted and turned back. |
| Each edit | Delete, trim, both fades, gain, normalize and reverse: every sample is the expected one. So is a fade across four pieces, one of them backwards, that is then cut and pasted. |
| Undo | 400 edits at random places. Undo gives each of the 400 states back, and at the end the file. Redo gives them again. |
| Joins | Cut half a turn out of a sine: the raw join is a step 26 times as large as the sine's own, and the smoothed one adds none. The same at the edges of a trim, a reversed, a louder and a faded stretch. |
| Zero crossings | A place moves to the nearest one, and stays if there is none. |
| Saving | Floats are exactly what was played. With 24 and 16 bits each sample is the nearest step. |
| Playing | The output is the edit, in even and ragged blocks. A selection and five rounds of a loop begin on their frames. An edit elsewhere is not heard. 60 starts, jumps, loops and stops do not click. |
| Another file | A second of a tone from a 44.1 kHz file is a second in a 48 kHz file, with 99 dB between the tone and the error. |
| Allocations | A minute of starts, stops and loops allocates nothing in the callback. |

The last check compares a fingerprint of the file the app starts with, a guitar take it renders, with the one written down
in [`src/selftest.rs`](src/selftest.rs), bit for bit. It is the same on Windows (x86_64), Ubuntu (x86_64) and macOS (Apple
silicon). If this check fails on your machine, that is worth an issue, with your platform in it.

## Gaps

What this app needed and does not have. The first part is for the crates' owners, the second is the app's own limits.

| Gap | What the app does instead |
| --- | --- |
| No published crate has a list of pieces over audio that counts in samples. `procession` has regions, but they are placed in beats, and they have no gain, no fades and no reverse. | `edit.rs`. |
| No crate holds a history of edits. `tapestry-store` keeps a project safe on a disk, not the steps that led to it. | `document.rs`. |
| `scriptorium-codec` 0.1.0 reads WAV and AIFF, not FLAC, MP3 or AAC. | Other files are refused by name. |
| No published crate changes the length of a stretch without changing its pitch. | There is no such command. |
| No crate makes the outline of a file for drawing. | `Sound::outlined` in `sound.rs`. |
| The sampler is the only thing in `cantrips` that converts a sample rate, so a sound is converted by playing it as a note. | `Sound::converted` in `sound.rs`. |
| `scriptorium-codec` writes 24 and 16 bits without dither. | Nothing. Each sample is the nearest step. |
| `aethergate-web` has no worklet that runs a `Process`, no way to hand it a sound, and no clock for what is heard. | [`crates/blueprint-web`](../../crates/blueprint-web/) and `web/src/lib.rs`. |

| Limit | Why |
| --- | --- |
| In the page a file can have at most 1 GiB. | The page asks for the size first, so a larger file is never read. |
| A file can be 30 million frames long: a little over ten minutes at 48 kHz. | It is held in memory whole, and in a page twice. |
| Of files with more than two channels, the first two are kept. | They are the front left and right. A true mixdown needs the file's channel layout. |
| Names, markers and other notes in a file are not saved again. | Only the sound is read. |
| Edits are lost when the page is closed. It asks before that. | A saved file has only the sound. |

## License

MIT. See [LICENSE](../../LICENSE).
