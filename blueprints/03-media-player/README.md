# Blueprint 03: the media player

Open some audio files and play them. One follows the other with no gap, a jump to any place makes no click, and any
stretch can be repeated. It is built only from Signals & Sorcery crates on crates.io.

- WAV and AIFF files, at any sample rate from 8 to 192 kHz, one after another.
- **No gap.** The first frame of a file comes right after the last frame of the one before it. Two files that were cut from
  one recording are that recording again, bit for bit.
- **No click.** A jump lands on its exact frame, and for 5 milliseconds the old place fades into the new one.
- Repeat any stretch, and move its edges while it plays.
- Make all files equally loud, if you like. Without that, the samples are not changed at all.
- Your files stay on your device.
- The audio callback never allocates. The app would stop if it did.

## The formula

Sampler and loudness meter + audio files + audio callback + loudspeakers + lock-free queue + **the app's own part** = media
player. Every component is a Rust crate that you can use in your own app.

| Component | It gives | What it does here | Where |
| --- | --- | --- | --- |
| [`cantrips`](https://crates.io/crates/cantrips) 0.6.0 ([source](https://github.com/signalsandsorcery/cantrips-audio-dsp)) | Sampler, loudness meter | Plays a file as one long note from any frame, fades one place into another, converts the sample rate, and measures how loud a file is. | [`src/engine.rs`](src/engine.rs) |
| [`scriptorium-codec`](https://crates.io/crates/scriptorium-codec) 0.3.0 ([source](https://github.com/signalsandsorcery/scriptorium-audio-media)) | Audio files | Reads WAV and AIFF a quarter of a second at a time, so that a page can draw in between. | [`src/track.rs`](src/track.rs) |
| [`aethergate`](https://crates.io/crates/aethergate) 0.2.0 ([source](https://github.com/signalsandsorcery/aethergate-audio-platform)) | The audio callback | Is the one interface the engine is written for. It also runs the engine with no device, for WAV files and tests. | [`src/engine.rs`](src/engine.rs) |
| [`aethergate-cpal`](https://crates.io/crates/aethergate-cpal) 0.2.0 ([source](https://github.com/signalsandsorcery/aethergate-audio-platform)) | Loudspeakers on a computer | Plays the engine on Windows, macOS and Linux. | [`src/main.rs`](src/main.rs) |
| [`aethergate-web`](https://crates.io/crates/aethergate-web) 0.2.0 ([source](https://github.com/signalsandsorcery/aethergate-audio-platform)) | Loudspeakers in a browser | Plays the same engine in a web page. | [`web/src/lib.rs`](web/src/lib.rs) |
| [`runecraft-core`](https://crates.io/crates/runecraft-core) 0.4.1 ([source](https://github.com/signalsandsorcery/runecraft-audio-core)) | A queue with no lock | Carries your orders and whole files to the audio thread, and back what plays from where. | [`src/engine.rs`](src/engine.rs) |
| [`runecraft-rt`](https://crates.io/crates/runecraft-rt) 0.4.1 ([source](https://github.com/signalsandsorcery/runecraft-audio-core)) | A guard for the audio thread | Stops the program if the audio callback ever asks for memory. | [`src/main.rs`](src/main.rs) |

### The app's own part

- **What plays next, and when:** the frame on which a file or a loop is over, worked out in whole numbers:
  [`src/engine.rs`](src/engine.rs).
- **The outline of a file**, for the drawn wave: [`src/track.rs`](src/track.rs). A candidate for `scriptorium-codec`.
- **Three pieces of music to begin with**, from plain arithmetic: [`src/demo.rs`](src/demo.rs).
- **Running an engine inside a browser's audio thread, the clock of what is heard, and handing files to it**:
  [`web/src/lib.rs`](web/src/lib.rs) and the shared page scripts. A candidate for `aethergate-web`.

More on these under [Gaps](README.md#gaps). To build it step by step, read the [tutorial](TUTORIAL.md).

## Run it

From the repository root (see the [root README](../../README.md) for what to install):

```sh
cargo run --release -p media-player                          # three pieces to begin with
cargo run --release -p media-player -- one.wav two.aiff      # your own files
cargo run --release -p media-player -- --even *.wav          # all equally loud
cargo run --release -p media-player -- --render all.wav one.wav two.wav   # no audio device needed
cargo run --release -p media-player -- --self-test           # no audio device needed
```

A file that is there already is left alone; `--replace` writes over it.

While it plays, type a letter and Enter: `p` pauses, `n` and `b` go to the next file and the one before, `s 83.5` goes to a
second, `l 10 14.2` repeats a stretch, `l` ends that, `q` quits.

It plays on Windows, macOS and Linux through the system's default output device.

## Run it in a browser

[`web/`](web/) is the same engine in a web page, and the best way to use it.

```sh
rustup target add wasm32-unknown-unknown        # once
cargo run --release -p media-player-web         # writes web/dist/media-player.html
```

The result is one HTML file of about 430 KB with everything in it. Put it on any web host that serves `https`, or
double-click it. It loads nothing from anywhere and sends nothing.

- Press Play, or open your own files. You can also drop them anywhere on the page.
- Press the wave to go to a place. Drag across it to repeat a stretch, and drag an edge of the stretch to move it.
- Space plays and pauses, ← and → go 5 seconds, ↑ and ↓ change the file, `[` and `]` set the edges of a loop, Escape ends
  it.

| Browser | Checked |
| --- | --- |
| Chrome 159 on macOS | All of `test.html` |
| WebKit 26 on macOS (Playwright's build, not the Safari app) | All of `test.html` |
| Firefox, Safari itself, Edge, a real phone | Not yet. If a browser refuses the sound, the page says so. |

### How the page works

The engine runs in an AudioWorklet, as in [blueprint 05](../05-all-platform-drum-machine/README.md#how-the-page-works),
with the same shared parts from [`crates/blueprint-web`](../../crates/blueprint-web/).

**Files are read on the page's thread.** It starts the same WebAssembly module a second time, decodes a file with it in
pieces, and sends the pieces to the audio thread. There they are only copied, into room that was made when the first one
came. So the sound that plays is not held up.

**Only two files are in the engine:** the one that plays and the one after it. The others wait on the disk, so the list can
be as long as you like.

**The line follows the loudspeaker.** The engine reports each start, jump and stop with its frame. The page draws from
that and the browser's own clock, so the line is where you hear, not where the engine computes.

### The page's proof

`cargo test` runs the worklet's functions natively under the guarded allocator: no allocation in a minute with two files
and ten jumps. The build also writes `web/dist/test.html`, the same page with one more button. It works the real page and
measures what the worklet put out; the loudspeaker stays silent.

| Check | What it proves |
| --- | --- |
| No gap | Two files of noise, at 48 and 44.1 kHz: the output is both, bit for bit. One frame of silence between them would show. |
| Exact jumps | After the 5 ms fade the output is the file from the frame asked for, bit for bit. Three rounds of a loop the same. |
| The page | Opening files, one it cannot read, Space, the arrows, a press and a drag on the wave, the change to the next file, the end of the list, many presses at once. |
| In another tab | While the page is hidden, two files end and the third plays. The page has followed. |
| After a lock | If the browser stops the sound, the page shows it, and one press goes on from there. |
| Speed | A file whose rate must be converted takes 0.3 to 0.6 % of one core, measured over a minute of it on an Apple laptop. |

## How it works

```text
 control thread                          audio thread (the device's callback)
 ──────────────                          ───────────────────────────────────
 file ──► Track ──► Control ─── ring ──►  Audio ──► sampler Pool ──► device
                            ◄── ring ───  what plays, from which frame on
```

1. **A file becomes a `Track`:** samples in memory and their rate. The engine does not know what kind of file it was. A new
   kind of source has to make a `Track`, and nothing else changes.
2. **A track that plays is one note** of the `cantrips` sampler. It starts on any frame of the track, and it plays a file
   of any rate at the right speed.
3. **Each block, the callback asks one question:** on which frame is this file, or this loop, over? If that is inside the
   block, the next note starts there.
4. **A jump is two notes.** The new one rises for 5 ms exactly as the old one falls, so their sum has no step.
5. **The callback reports** each start and stop with its frame, for the page and the terminal.

| File | What it holds | Crates |
| --- | --- | --- |
| [`src/track.rs`](src/track.rs) | Reading files; their outline and loudness | `scriptorium-codec`, `cantrips` |
| [`src/engine.rs`](src/engine.rs) | The control side, the audio side and the rings between them | `cantrips`, `runecraft-core`, `aethergate` |
| [`src/demo.rs`](src/demo.rs) | Three pieces of music as WAV files | `scriptorium-codec` |
| [`src/selftest.rs`](src/selftest.rs) | The headless checks | `aethergate` (offline), `blueprint-testkit` |
| [`src/main.rs`](src/main.rs) | The terminal, the real device, the WAV file | `aethergate-cpal`, `runecraft-rt`, `scriptorium-codec` |
| [`web/`](web/) | The web page | `aethergate-web` |

### A decision worth copying

**Memory is never freed on the audio thread, and there is no code there for it.** A track travels as a shared handle
(`Arc`), and the control side keeps one of its own. When the audio thread drops its handle, it only counts down. The control
side frees the track later, once its handle is the last.

## The self-test

`--self-test` builds the same engine, renders with no device and checks what came out. It prints one line per check and
exits 0 only if all pass. `cargo test` runs it too. The files are noise, in which every frame differs from every other, so a
sample says which frame of which file it is.

**Its role among the blueprints:** this one tests the join between two files. One ends and the next begins inside one block of the
audio device, at the same or another sample rate, and not a frame may be missing. No other blueprint tests that. **The
deliberate break** is in the second scenario: one frame of silence at the cut has to be noticed.

| Scenario | What it proves |
| --- | --- |
| No gap | Two files in blocks of 128, 256 and ragged sizes: the output is both, bit for bit, on both channels, and then silence. |
| One recording in two files | The demo's two halves are the whole recording again. One frame of silence at the cut would show. |
| Jumps | Three jumps land on their exact frames. In the fade every sample lies between the old one and the new one. 59 jumps in a sine make no step larger than the fade's own. |
| Pause | It falls silent, goes on where it stood, and a jump while it stands makes no sound. |
| Loops | Four rounds begin on their frames; without the loop it plays on; a whole file repeats with no gap. |
| Other sample rates | Files at 22.05, 44.1 and 96 kHz on a 48 kHz device: the right pitch, 99 dB or more below a true sine, and the next file on its frame. |
| Levels | Each file has its own level from its first frame. |
| Allocations | A minute with jumps, loops, pauses and changes of file allocates nothing. |

The second scenario also compares a fingerprint of the rendered audio with the one written down in
[`src/selftest.rs`](src/selftest.rs), bit for bit. It is the same on Windows (x86_64), Ubuntu (x86_64) and macOS (Apple
silicon). If this check fails on your machine, that is worth an issue, with your platform in it.

## Gaps

What this app needed and does not have. The first part is for the crates' owners, the second is the app's own limits.

| Gap | What the app does instead |
| --- | --- |
| Songs with scenes (`.sasplay`) cannot be opened, because the crates that read them and decide what comes next are not on crates.io yet. | The engine plays a `Track` and does not ask where it came from, so such a song can be one more source later. |
| No published crate changes the speed without changing the pitch. | There is no speed control. |
| `scriptorium-codec` 0.1.0 reads WAV and AIFF, not FLAC, MP3 or AAC. | Other files are refused by name. |
| No published crate plays a file from the disk while it is read. | A file is held in memory whole, so 20 minutes is the longest. |
| No crate makes the outline of a file for drawing. | `Scan` in `track.rs`. |
| The sampler converts each note's sample rate by itself, so where two files of another rate than the device's meet, the last and first few samples do not know of each other. Measured with a sine cut in two: 59 dB below it for 44.1 kHz files, 39 dB for 22.05 kHz. At the device's own rate it is exact. | Nothing. |
| `aethergate-web` has no worklet that runs a `Process`, no way to hand it a file's samples, and no clock for what is heard. | [`crates/blueprint-web`](../../crates/blueprint-web/) and `web/src/lib.rs`. |

| Limit | Why |
| --- | --- |
| In the page a file can have at most 1 GiB. | The page asks for the size first, so a larger file is never read. |
| Of files with more than two channels, the first two are played. | They are the front left and right. A true mixdown needs the file's channel layout. |
| The list is not kept when the page is closed. | A page may not open files again by itself. |

## License

MIT. See [LICENSE](../../LICENSE).
