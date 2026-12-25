# Blueprint 29: the arranger

Place sounds on a timeline. Move them, cut them, repeat them, and pull one over the other so that they fade into each other.
All of it while it plays. It is built only from Signals & Sorcery crates.

- Seven sounds and a short song come with it. Your own WAV and AIFF files up to 20 minutes, at any sample rate.
- **Five tracks.** Where two clips on one track overlap, one fades into the other.
- **Cut anywhere:** the parts together sound exactly as before, sample for sample. Also in the middle of a fade.
- **Changes while it plays** make no click and never stop the sound.
- Undo for the last 200 steps. A drag is one step. Your files are never changed.
- **Save** writes what you hear as a WAV file. If it is too loud for a file, all of it is turned down, just enough.
- The audio callback never allocates. The app would stop if it did.

It is in [`next/`](../README.md) because its clips are not on crates.io yet.

## The formula

Clips and gain + audio files + audio callback + loudspeakers + lock-free queue + **the app's own part** = arranger. Every
component is a Rust crate that you can use in your own app.

| Component | It gives | What it does here | Where |
| --- | --- | --- | --- |
| [`cantrips`](https://github.com/signalsandsorcery/cantrips-audio-dsp/tree/7b56e3a5dd43ae0b6cbf5ff5623dccac33933b03/crates/cantrips) at `7b56e3a` | Clips, sampler, gain | A clip is a part of a sound with a level and two fades. It is cut, and it is added to what plays. The sampler brings a file to the song's sample rate. | [`src/arrangement.rs`](src/arrangement.rs), [`src/document.rs`](src/document.rs), [`src/sound.rs`](src/sound.rs) |
| [`scriptorium-codec`](https://crates.io/crates/scriptorium-codec) 0.1.0 ([source](https://github.com/signalsandsorcery/scriptorium-audio-media)) | Audio files | Reads WAV and AIFF a quarter of a second at a time, so that a page can draw in between, and writes the saved song. | [`src/sound.rs`](src/sound.rs), [`src/save.rs`](src/save.rs) |
| [`aethergate`](https://crates.io/crates/aethergate) 0.1.0 ([source](https://github.com/signalsandsorcery/aethergate-audio-platform)) | The audio callback | Is the one interface the engine is written for. It also runs the engine with no device, for tests. | [`src/engine.rs`](src/engine.rs) |
| [`aethergate-cpal`](https://crates.io/crates/aethergate-cpal) 0.1.0 ([source](https://github.com/signalsandsorcery/aethergate-audio-platform)) | Loudspeakers on a computer | Plays the engine on Windows, macOS and Linux. | [`src/main.rs`](src/main.rs) |
| [`aethergate-web`](https://crates.io/crates/aethergate-web) 0.1.0 ([source](https://github.com/signalsandsorcery/aethergate-audio-platform)) | Loudspeakers in a browser | Plays the same engine in a web page. | [`web/src/lib.rs`](web/src/lib.rs) |
| [`runecraft-core`](https://crates.io/crates/runecraft-core) 0.4.1 ([source](https://github.com/signalsandsorcery/runecraft-audio-core)) | A queue with no lock | Carries each new arrangement to the audio thread, and back where in the song it is. | [`src/engine.rs`](src/engine.rs) |
| [`runecraft-rt`](https://crates.io/crates/runecraft-rt) 0.4.1 ([source](https://github.com/signalsandsorcery/runecraft-audio-core)) | A guard for the audio thread | Stops the program if the audio callback ever asks for memory. | [`src/main.rs`](src/main.rs) |

### The app's own part

- **The arrangement:** clips on tracks, and what happens where two overlap: [`src/arrangement.rs`](src/arrangement.rs).
- **Every change and the way back:** [`src/document.rs`](src/document.rs).
- **Changing it while it plays,** without a click: [`src/engine.rs`](src/engine.rs).
- **Seven sounds and a song,** from plain arithmetic: [`src/demo.rs`](src/demo.rs).
- **Running an engine inside a browser's audio thread, the clock of what is heard, and handing sounds to it**:
  [`web/src/lib.rs`](web/src/lib.rs) and the shared page scripts. A candidate for `aethergate-web`.

To build it step by step, read the [tutorial](TUTORIAL.md).

## Run it

From the folder `next/` (see the [root README](../../README.md) for what to install):

```sh
cargo run --release -p arranger                          # the song that comes with it
cargo run --release -p arranger -- --save song.wav       # the same as a file, no audio device needed
cargo run --release -p arranger -- --place 1 0 drums.wav --place 2 4 bass.wav --fade 0.5 2 --again
cargo run --release -p arranger -- --self-test           # no audio device needed
```

A file that is there already is left alone; `--replace` writes over it.

It plays on Windows, macOS and Linux through the system's default output device. `--help` lists what else can be done to a
clip.

## Run it in a browser

[`web/`](web/) is the same engine with the timeline to work on by hand.

```sh
rustup target add wasm32-unknown-unknown     # once
cargo run --release -p arranger-web          # writes web/dist/arranger.html
```

The result is one HTML file of about 480 KB with everything in it. Put it on any web host that serves `https`, or
double-click it. It loads nothing from anywhere and sends nothing.

- Press a sound to place it at the line, or drag it onto a track. Drop your own files onto the timeline.
- Drag a clip to move it. Drag its ends to show more or less of the sound. Drag the dots in its upper corners to fade.
- Drag the bar numbers to move the line. Drag an empty place to move the view.
- Space plays and stops, C cuts, R repeats, Delete takes away, ← and → move the line, `,` and `.` choose a clip, Shift with
  the arrows moves it, + and − show less or more, Ctrl or ⌘ with Z is Undo.

| Browser | Checked |
| --- | --- |
| Chrome 159 on macOS | All of `test.html`, and playing from a double-clicked file |
| WebKit 26 on macOS (Playwright's build, not the Safari app) | All of `test.html`, and playing from a double-clicked file |
| Firefox, Safari itself, Edge, a real phone | Not yet. If a browser refuses the sound, the page says so. |

### How the page works

The engine runs in an AudioWorklet, as in [blueprint 05](../../blueprints/05-all-platform-drum-machine/README.md#how-the-page-works),
with the same shared parts from [`crates/blueprint-web`](../../crates/blueprint-web/).

**The document is on the page's thread,** in a second start of the same WebAssembly module. It holds every sound and every
step of Undo.

**Each sound travels once.** After that a change is eleven numbers for each clip, and a drag sends them once for each
picture the screen shows.

**Everything is at 48 000 Hz.** A file with another rate is brought to it when it is read.

**The sliders, and the display of bar, beat and time, are [Glyphwork](https://github.com/signalsandsorcery/glyphwork-audio-ui)'s,** our component for audio controls.
A double press sets one back, and a screen reader speaks its value with the unit.

### The page's proof

`cargo test` runs the worklet's functions natively under the guarded allocator: no allocation in a minute. The build also
writes `web/dist/test.html`, the same page with one more button. It works the real page and measures what the worklet put
out; the loudspeaker stays silent.

## How it works

```text
 control thread                                audio thread (the device's callback)
 ──────────────                                ───────────────────────────────────
 a change ──► Document ──► Arrangement ─ ring ─► the new one fades in  ┐
                 │                               the old one fades out ┴──► device
                 └─ Undo: the arrangements before
                                       ◄─ ring ─ where it is
```

1. **An arrangement never changes.** Every edit makes a new list of clips. The sounds are shared, so a list is small, and
   Undo only keeps the lists before.
2. **`Arrangement::read` gives the sound at any frame,** and needs nothing but the frame. The engine plays with it, and Save
   writes with it. That is why the two are the same.
3. **Where two clips overlap,** the first one falls exactly as the second one rises. Between two sounds the loudness stays the
   same (equal power). Between two parts of one sound that still lie as they did, the two levels add up to one instead, so
   the sound does not change at all.
4. **While it plays,** a new arrangement and the old one are both read for five milliseconds, one falling and one rising. What
   is the same in both is not changed by that.
5. **The callback reports** where it is at each start, turn and end, with the frame on which that holds, and when it was too
   loud.

| File | What it holds | Crates |
| --- | --- | --- |
| [`src/sound.rs`](src/sound.rs) | Reading files, a sound in memory, its outline | `scriptorium-codec`, `cantrips` |
| [`src/arrangement.rs`](src/arrangement.rs) | Clips on tracks and their sound | `cantrips` |
| [`src/document.rs`](src/document.rs) | Every change, Undo and Redo | `cantrips` |
| [`src/engine.rs`](src/engine.rs) | The control side, the audio side and the rings between them | `runecraft-core`, `aethergate`, `cantrips` |
| [`src/save.rs`](src/save.rs) | The WAV file | `scriptorium-codec` |
| [`src/demo.rs`](src/demo.rs) | Seven sounds and a song | |
| [`src/selftest.rs`](src/selftest.rs) | The headless checks | `aethergate` (offline), `blueprint-testkit` |
| [`src/main.rs`](src/main.rs) | The terminal, the real device | `aethergate-cpal`, `runecraft-rt` |
| [`web/`](web/) | The web page | `aethergate-web` |

### A decision worth copying

**A fade remembers what was cut off it.** When a clip is cut in the middle of its fade, both parts need a piece of one fade,
not a fade of their own. So a fade has its length and how much of it lies outside of the clip. Then a cut changes no sample,
and the self-test can say so bit for bit.

## The self-test

`--self-test` builds the same engine, renders with no device and checks what came out. It prints one line per check and
exits 0 only if all pass. `cargo test` runs it too.

**Its role among the blueprints:** this one tests cuts to the sample. A song that is cut into hundreds of parts and put
together again is the same song. No other blueprint tests that. **The deliberate break** is in the first scenario: one part
that is one frame late has to be noticed.

| Scenario | What it proves |
| --- | --- |
| Cuts | The song cut in about 200 places is the same, bit for bit. So it is when every part was moved away and back. |
| Into itself | A clip is cut and one part is pulled over the other. The sound does not change. |
| Heard and saved | What the engine plays, what Save writes and the arrangement are the same samples. Too loud is told, and turned down in the file. |
| Hands | 200 moves, trims, levels and Undos while it plays make no step larger than the tones and a 5 ms fade can make. |
| Round and round | Each round begins on its frame. |
| Block sizes | Blocks of 128, 256 and ragged sizes give the same audio, bit for bit. |
| The demo | A fingerprint of its song, but for the places where one sound fades into another: those are a sine, whose last bit differs between systems. There the sound is what a sum by hand gives, to −120 dB. |
| Allocations | A minute with a new arrangement in every block allocates nothing on the audio side. |

## Gaps

What this app needed and does not have. The first part is for the crates' owners, the second is the app's own limits.

| Gap | What the app does instead |
| --- | --- |
| No published crate has a timeline of clips over audio, counted in samples. `procession` is one for notes. | `arrangement.rs` and `document.rs`. |
| No published crate plays a file from the disk while it is read. | A sound is held in memory whole, so 20 minutes is the longest. |
| No crate converts a sound's sample rate in one call. | `Sound::converted` plays it through the sampler as one long note. |
| No crate reads a file in pieces into memory, or makes its outline for drawing. | `Reader` and `Sound` in `sound.rs`, much as in blueprint 03. |
| `scriptorium-codec` 0.1.0 reads WAV and AIFF, not FLAC, MP3 or AAC. | Other files are refused by name. |
| `aethergate-web` has no worklet that runs a `Process`, no way to hand it a sound's samples, and no clock for what is heard. | [`crates/blueprint-web`](../../crates/blueprint-web/) and `web/src/lib.rs`. |

| Limit | Why |
| --- | --- |
| In the page a file can have at most 1 GiB. | The page asks for the size first, so a larger file is never read. |
| An arrangement is not kept when the page is closed, and cannot be saved as one. Only its sound can. | It would need a file format, with the sounds in it. |
| The tempo is only a grid. It does not change the sounds. | That needs a time-stretch. |
| Where two clips fade into each other they cannot be cut. | Each part would need its own share of that fade. |
| Of files with more than two channels, the first two are used. | They are the front left and right. A true mixdown needs the file's channel layout. |

## License

MIT. See [LICENSE](../../LICENSE).
