# Blueprint 36: tracks from disk

Open a folder of long recordings and hear them together, up to 24 at once and as long as you like. Go anywhere in the hour and
all of them come in on the same frame. It is built only from Signals & Sorcery crates.

- **An hour of 24 tracks starts at once.** Two seconds of each are read ahead; the rest stays on the disk.
- **After a jump the tracks are together, to the frame.** The old place plays on until all have the new one.
- **When the disk is late, nothing clicks and nobody slips.** A track fades out in 5 ms, and comes back where it should be by
  then.
- **One bad file does not stop the others.** You are told which one it is.
- A song of 24 tracks and an hour comes with it, made up while it plays. Or name your own folder of WAV and AIFF files.
- The audio callback never allocates and never reads a file. The app would stop if it allocated.

It has two forms: a web page, and an app for the terminal. It is in [`next/`](../README.md) because the stream is not on crates.io yet.

## The formula

Sound from a file while it is read + audio files + a join + audio callback + loudspeakers + lock-free queue + **the app's own
part** = tracks from disk. Every component is a Rust crate that you can use in your own app.

| Component | It gives | What it does here | Where |
| --- | --- | --- | --- |
| [`scriptorium-stream`](https://github.com/signalsandsorcery/scriptorium-audio-media/tree/f2d5139b9c338bce6f1a287b4546b2123a31b673/crates/scriptorium-stream) at `f2d5139` | A file that plays while it is read | Has a reader for the audio thread and a feeder for the disk's thread, for each track, and says which track needs the disk most. | [`src/track.rs`](src/track.rs), [`src/feeding.rs`](src/feeding.rs) |
| [`scriptorium-codec`](https://github.com/signalsandsorcery/scriptorium-audio-media/tree/f2d5139b9c338bce6f1a287b4546b2123a31b673/crates/scriptorium-codec) at `f2d5139` | Audio files | Finds the sound in WAV and AIFF files, and writes the result. | [`src/track.rs`](src/track.rs), [`src/main.rs`](src/main.rs) |
| [`cantrips`](https://github.com/signalsandsorcery/cantrips-audio-dsp/tree/7b56e3a5dd43ae0b6cbf5ff5623dccac33933b03/crates/cantrips) at `7b56e3a` | A join | Is the 5 ms in which the sound falls and rises when you jump, stop or play. | [`src/engine.rs`](src/engine.rs) |
| [`aethergate`](https://crates.io/crates/aethergate) 0.2.0 ([source](https://github.com/signalsandsorcery/aethergate-audio-platform)) | The audio callback | Is the one interface the engine is written for. It also runs the engine with no device, for tests. | [`src/engine.rs`](src/engine.rs) |
| [`aethergate-cpal`](https://crates.io/crates/aethergate-cpal) 0.2.0 ([source](https://github.com/signalsandsorcery/aethergate-audio-platform)) | Loudspeakers on a computer | Plays the engine on Windows, macOS and Linux. | [`src/main.rs`](src/main.rs) |
| [`aethergate-web`](https://crates.io/crates/aethergate-web) 0.2.0 ([source](https://github.com/signalsandsorcery/aethergate-audio-platform)) | Loudspeakers in a browser | Runs the same engine in a web page, on the browser's audio thread. | [`web/src/lib.rs`](web/src/lib.rs) |
| [`runecraft-core`](https://crates.io/crates/runecraft-core) 0.4.1 ([source](https://github.com/signalsandsorcery/runecraft-audio-core)) | A queue with no lock | Carries orders to the audio thread, and back where in the song it is. | [`src/engine.rs`](src/engine.rs) |
| [`runecraft-rt`](https://crates.io/crates/runecraft-rt) 0.4.1 ([source](https://github.com/signalsandsorcery/runecraft-audio-core)) | A guard for the audio thread | Stops the program if the audio callback ever asks for memory. | [`src/main.rs`](src/main.rs) |

### The app's own part

- **Together after a jump:** every track prepares the new place, and all go there in one step: [`src/engine.rs`](src/engine.rs).
- **The loop of the disk's thread:** [`src/feeding.rs`](src/feeding.rs).
- **A file that is made up while it is read**, and a song of 24 of them: [`src/paper.rs`](src/paper.rs),
  [`src/demo.rs`](src/demo.rs).
- **The disk of a web page:** the engine asks the page for the bytes it needs next, and the page reads them from your file:
  [`web/src/lib.rs`](web/src/lib.rs), [`web/page/`](web/page/).

To build it step by step, read the [tutorial](TUTORIAL.md).

## Run it

From the folder `next/` (see the [root README](../../README.md) for what to install):

```sh
cargo run --release -p tracks-from-disk                                           # the song that comes with it
cargo run --release -p tracks-from-disk -- my-folder                              # all WAV and AIFF files in it, by name
cargo run --release -p tracks-from-disk -- my-folder --at 59:30                   # from there on
cargo run --release -p tracks-from-disk -- --at 10:00 --for 20 --render part.wav  # no audio device needed
cargo run --release -p tracks-from-disk -- --self-test                            # no audio device needed
```

A file that is there already is left alone; `--replace` writes over it.

While it plays, type a time and Enter, such as `42:10`, and it goes there. `m 3` mutes track 3 or lets it be heard again, `p`
stops and plays, `q` quits. The files must have one sample rate, and the device must have it too; `--render` takes any from 8 to
192 kHz.

## Run it in a browser

```sh
rustup target add wasm32-unknown-unknown         # once
cargo run --release -p tracks-from-disk-web      # writes 36-tracks-from-disk/web/dist/tracks-from-disk.html
```

The result is one HTML file of about 240 KB with everything in it. Put it on any web host, or double-click it. It loads
nothing from anywhere and sends nothing.

Press **Play** and go anywhere in the hour with the long slider. Each track shows how much of its two seconds is there. Press a
track to mute it. **Open tracks**, or drop your files on the page: up to 24 WAV or AIFF files with one sample rate, and their
size does not matter. The page reads only what is heard next, and says how much that was so far.

**Slow the disk** makes each read take longer. At 30 ms, 24 tracks are too many for it: some fade out, the page says how late
they are, and they come back on their frame. After that, slide it back.

A page cannot read a file on the audio thread. There the engine asks for a piece of a file, at most four at once, and the page
brings them one after the other. So a jump does not have to wait for a long row of pieces that nobody needs any more.

The build also writes `web/dist/test.html`, the same page with one more button, which works the real controls and reports.

| Browser | Checked |
| --- | --- |
| Chrome 159 on macOS | All of `test.html`, and a script that presses the page's own controls at 1200, 844, 390 and 320 wide |
| WebKit 26 on macOS (Playwright's build, not the Safari app) | The same |

`cargo test --release -p tracks-from-disk-web` calls the engine's functions in the order the page does, for a minute with 24
tracks, jumps and mutes: the callback asks for no memory, and no track is late.

## How it works

```text
 the disk's thread             the device's callback                         control
 ─────────────────             ─────────────────────                         ───────
 Feeder ─ two seconds ─► Reader ─┐
 Feeder ─ two seconds ─► Reader ─┼─► sum ─► fall and rise ─► device
 Feeder ─ two seconds ─► Reader ─┘                ▲ ◄──── orders ─── ring ─── Control
```

1. **Two halves for each track.** The feeder reads the file into a buffer of two seconds. The reader takes from it and never
   waits. No sample goes through a lock.
2. **One thread reads for all.** Half a second at a time, for the track that has least left.
3. **A jump is prepared.** Each track loads the new place into a second buffer while the first one plays. When all have it, the
   sound falls in 5 ms, all readers go there in the same step, and the sound rises. The rise ends where the place begins, so a
   note there keeps its attack.
4. **A late disk is no accident.** A track with nothing left fades out, and its clock runs on. What comes from the disk later is
   played where it belongs, not where it was missing.
5. **Nobody waits for ever.** A track that has not got the new place within a second comes in by itself, on its frame.

| File | What it holds | Crates |
| --- | --- | --- |
| [`src/track.rs`](src/track.rs) | A file becomes a reader and a feeder | `scriptorium-stream`, `scriptorium-codec` |
| [`src/feeding.rs`](src/feeding.rs) | The loop of the disk's thread | `scriptorium-stream` |
| [`src/engine.rs`](src/engine.rs) | The control side, the audio side and the rings between them | `scriptorium-stream`, `cantrips`, `runecraft-core`, `aethergate` |
| [`src/paper.rs`](src/paper.rs), [`src/demo.rs`](src/demo.rs) | Files that are made up while they are read | `scriptorium-codec` |
| [`src/selftest.rs`](src/selftest.rs) | The headless checks | `aethergate` (offline), `blueprint-testkit` |
| [`src/main.rs`](src/main.rs) | The terminal, the folder, the real device | `aethergate-cpal`, `runecraft-rt` |
| [`web/`](web/) | The engine in a browser's audio thread, and the page that reads the files | `aethergate-web`, `scriptorium-stream` |

### A decision worth copying

**Prepare first, then go.** A jump that goes at once has to be silent until the disk has answered, and with 24 files each answers
at another time. Here the old place is heard until the last file has answered. So a slow disk makes a jump later and never
ragged.

## The self-test

`--self-test` builds the same engine, renders with no device and checks what came out. It prints one line per check and
exits 0 only if all pass. `cargo test` runs it too.

**Its role among the blueprints:** this one tests sound that is read while it plays, by many readers that stay together. No other
blueprint tests that. Each test track is noise that no other track has and that never repeats, so a sum that is right to the
bit has every track in it on its own frame. **The deliberate break** is there too: one track of 24 that lies a single frame late
has to be noticed.

The disk of the test counts its time instead of waiting, so it hangs for three seconds in the same way in every run.

| Scenario | What it proves |
| --- | --- |
| Together | 24 tracks of an hour from the first frame on and after 7 jumps, to the bit. |
| A jump on a slow disk | With 8 ms a read the old place plays on until all have the new one: 195 ms. |
| A disk that hangs | Three seconds with nothing from the disk: 1.7 s of it are not heard at all. Then the tracks go and come without a click, and are back on their frames. |
| A busy disk | 12 seconds with a disk that works three quarters of its time: no frame is late. |
| A bad place | One file that cannot be read from its 20th second on: 23 tracks play on to the bit, and the file is named. A jump back brings it in again with the others. |
| Mute, the end, Stop and Play | A muted track keeps its place. Tracks of different lengths each play to their last frame. Play goes on where it stood. |
| Hands | Twenty seconds of jumps, mutes, Stop and Play makes no click, and after it all tracks are together. |
| Block sizes | Blocks of 128, 441, 512 and ragged sizes give the same audio, bit for bit. |
| A thread | The app's own thread feeds 24 tracks from slow sources while a clock runs, and ends with the player. |
| A file on the disk | A WAV file of an hour, played from its 3590th second. Hardly any of it was ever written, so it takes no room. |
| The demo | A fingerprint of 8 seconds from its tenth minute. |
| Allocations | 40 seconds with a hand on every control: neither the callback nor the reading allocates. |
| Refusals | Two sample rates, 25 files, a text file and a jump past the end are refused in words. |

## Gaps

What this app needed and does not have. The first part is for the crates' owners, the second is the app's own limits.

| Gap | What the app does instead |
| --- | --- |
| The stream has no jump for several readers together. Each one comes in when its own place is loaded. | It waits until all are prepared, and seeks all in one step: `Audio::decide` in [`src/engine.rs`](src/engine.rs). |
| A reader that waits for one place prepares no other. After a place that one file could not give, a jump back would always wait the whole second for that track. | A track that is not heard goes to the new place at once, and waits there for the others: `Line::prepare` in [`src/engine.rs`](src/engine.rs). |
| A track that has failed does not come back by itself when its file can be read again. | The next jump tries it again. |
| No crate converts a sample rate while a file is read. | All files must have one rate, and the device too. |

| Limit | Why |
| --- | --- |
| In the web page some files that others can open are refused: those with more than 256 KB in front of their sound. | The page hands the header to the engine in one piece. |
| No faders, no meters. | One purpose. [Blueprint 28](../../blueprints/28-mixer/README.md) is the mixer. |
| All files begin together. | They are the tracks of one recording. [Blueprint 29](../../blueprints/29-arranger/README.md) places sounds on a timeline. |
| Of a file the first two channels are played. | A track is mono or stereo. |
| About 18 MB for 24 mono tracks at 48 kHz, twice that for stereo. | Two seconds that play and two seconds to jump to, for each. |
| `tracks-from-disk` without `--render` was not run through a loudspeaker for this version. The demo has not been judged by ear. | The checks run with no device. |
| It was not tried with a slow disk that is real, such as one on a network. | The test's disk is slow by the clock of the test. |

## License

MIT. See [LICENSE](../../LICENSE).
