# Blueprint 04: the slow-downer

Open a song and slow it down. The pitch stays. Drag across the hard part and it repeats, and with one switch it gets a
little faster each time, until you play it at full speed. It is built only from Signals & Sorcery crates.

- WAV and AIFF files up to 20 minutes, or the solo that comes with it.
- **Any speed from 50 to 100 %**, while it plays, with no click and no change of pitch.
- **Any pitch from an octave lower to an octave higher**, in semitones, with no change of speed: for a singer, or for a guitar
  that is tuned differently.
- **Any part repeats.** Cut it where you like: its end is joined to its beginning, and its edges move while it plays.
- **Faster each time:** by 1 to 10 % a round, up to the speed you choose.
- Your files stay on your device, and the app changes none of them.
- The audio callback never allocates. The app would stop if it did.

## The formula

Time-stretch and gain + audio files + audio callback + loudspeakers + lock-free queue + **the app's own part** =
slow-downer. Every component is a Rust crate that you can use in your own app.

| Component | It gives | What it does here | Where |
| --- | --- | --- | --- |
| [`cantrips`](https://crates.io/crates/cantrips) 0.6.0 ([source](https://github.com/signalsandsorcery/cantrips-audio-dsp)) | Time-stretch, gain | Plays the song at another speed or another pitch, repeats a part and joins its end to its beginning. Fades Play and Pause. | [`src/engine.rs`](src/engine.rs) |
| [`scriptorium-codec`](https://crates.io/crates/scriptorium-codec) 0.3.0 ([source](https://github.com/signalsandsorcery/scriptorium-audio-media)) | Audio files | Reads WAV and AIFF a quarter of a second at a time, so that a page can draw in between. | [`src/song.rs`](src/song.rs) |
| [`aethergate`](https://crates.io/crates/aethergate) 0.2.0 ([source](https://github.com/signalsandsorcery/aethergate-audio-platform)) | The audio callback | Is the one interface the engine is written for. It also runs the engine with no device, for WAV files and tests. | [`src/engine.rs`](src/engine.rs) |
| [`aethergate-cpal`](https://crates.io/crates/aethergate-cpal) 0.2.0 ([source](https://github.com/signalsandsorcery/aethergate-audio-platform)) | Loudspeakers on a computer | Plays the engine on Windows, macOS and Linux. | [`src/main.rs`](src/main.rs) |
| [`aethergate-web`](https://crates.io/crates/aethergate-web) 0.2.0 ([source](https://github.com/signalsandsorcery/aethergate-audio-platform)) | Loudspeakers in a browser | Plays the same engine in a web page. | [`web/src/lib.rs`](web/src/lib.rs) |
| [`runecraft-core`](https://crates.io/crates/runecraft-core) 0.4.1 ([source](https://github.com/signalsandsorcery/runecraft-audio-core)) | A queue with no lock | Carries your orders and the song to the audio thread, and back where in the song it is. | [`src/engine.rs`](src/engine.rs) |
| [`runecraft-rt`](https://crates.io/crates/runecraft-rt) 0.4.1 ([source](https://github.com/signalsandsorcery/runecraft-audio-core)) | A guard for the audio thread | Stops the program if the audio callback ever asks for memory. | [`src/main.rs`](src/main.rs) |

### The app's own part

- **Getting faster:** it notices each new round and sets the next speed: [`src/engine.rs`](src/engine.rs).
- **The song in memory and its outline**, for the drawn wave: [`src/song.rs`](src/song.rs). Reading a file in pieces and
  its outline are in [blueprint 03](../../blueprints/03-media-player/README.md) too. A candidate for `scriptorium-codec`.
- **A solo to practise**, from plain arithmetic: [`src/demo.rs`](src/demo.rs).
- **Running an engine inside a browser's audio thread, the clock of what is heard, and handing files to it**:
  [`web/src/lib.rs`](web/src/lib.rs) and the shared page scripts. A candidate for `aethergate-web`.

To build it step by step, read the [tutorial](TUTORIAL.md).

## Run it

From the repository root (see the [root README](../../README.md) for what to install):

```sh
cargo run --release -p slow-downer                                  # the demo solo at 70 %
cargo run --release -p slow-downer -- --run --speed 50 --faster 5    # its hard bar, faster each time
cargo run --release -p slow-downer -- song.wav --part 61.5 66        # a part of your own song, in seconds
cargo run --release -p slow-downer -- song.wav --pitch -2 --speed 100   # two semitones lower, as fast as it was
cargo run --release -p slow-downer -- song.wav --speed 80 --render slow.wav   # no audio device needed
cargo run --release -p slow-downer -- --self-test                    # no audio device needed
```

A file that is there already is left alone; `--replace` writes over it.

It plays on Windows, macOS and Linux through the system's default output device. In a terminal the song and the device must
have the same sample rate; `--render` and the page take any.

## Run it in a browser

[`web/`](web/) is the same engine in a web page, and the best way to use it.

```sh
rustup target add wasm32-unknown-unknown        # once
cargo run --release -p slow-downer-web          # writes web/dist/slow-downer.html
```

The result is one HTML file with everything in it. Put it on any web host that serves `https`, or double-click it. It loads
nothing from anywhere and sends nothing. In the page a file can have at most 1 GiB.

- Drag across the wave to choose a part. Drag its edges to move them, and tap to go to a place.
- **Closer** shows the part large, with the whole song above it.
- Space plays and pauses, ↑ and ↓ change the speed by 5 %, ← and → go 2 seconds, `[` and `]` begin and end the part where
  you hear it, Escape chooses the whole song. A double press on a knob sets it back.
- **Save** gives the part, or the whole song if none is chosen, as a WAV file with 24 bits: once, at the speed and the pitch on
  the knobs. It fades out within a hundredth of a second after the part. The volume and **Faster each time** are not in it.

### How the page works

The engine runs in an AudioWorklet, as in [blueprint 05](../../blueprints/05-all-platform-drum-machine/README.md#how-the-page-works),
with the same shared parts from [`crates/blueprint-web`](../../crates/blueprint-web/).

**The sound runs at the song's sample rate.** The page asks the browser for exactly that rate, and the browser converts it
for the loudspeaker. So the app converts nothing.

**Files are read on the page's thread,** by a second start of the same WebAssembly module. The samples go to the audio
thread in pieces and are only copied there.

**The wave and the knobs are [Glyphwork](https://github.com/signalsandsorcery/glyphwork-audio-ui)'s,** our component for audio controls.
They turn with the mouse, a finger or the arrow keys, and a screen reader speaks their value with the unit.

**The line follows the loudspeaker.** The engine reports where it is twenty times a second and at each change. The page
draws from that, the speed and the browser's own clock.

### The page's proof

`cargo test --release -p slow-downer-web` runs the worklet's functions natively under the guarded allocator: no allocation in a
minute with a part that repeats and gets faster. The build also writes `web/dist/test.html`, the same page with one more button. It works the real
page and measures what the worklet put out; the loudspeaker stays silent. A saved part is the same samples as the sound.

## How it works

```text
 control thread                          audio thread (the device's callback)
 ──────────────                          ───────────────────────────────────
 file ──► Song ──► Control ── ring ──►  Audio ──► Stretch ──► Gain ──► device
                           ◄─ ring ───  where it is, how fast, which round
```

1. **`Stretch` copies short pieces of the song,** 35 ms long, that overlap by half. Slowed down, neighbouring pieces begin
   closer together in the song than they are heard. Each begins where the sound fits best to the piece before, so the waves
   run on and the pitch stays. Around the start of a drum it lays the pieces so that the hit is in one of them alone.
2. **Another pitch is the same thing and a second step.** To play three semitones higher, the song is first stretched by as much
   as three semitones make, and then read faster by the same amount. The two cancel out in time, and the pitch is left.
3. **A part may be cut anywhere.** In the last 10 ms of a round the 10 ms from before the part fade in, and the two gains add up
   to 1. So the next round begins with its first sample whole, and `Stretch` lays its pieces across the end as if the part were
   written out again and again.
4. **The engine works in steps of 64 frames,** however large the device's blocks are. After each step it looks where in the
   song it is. If that is further back than before, a new round has begun, and the next speed is set.
5. **The callback reports** place, speed and round with the frame on which they hold.

| File | What it holds | Crates |
| --- | --- | --- |
| [`src/song.rs`](src/song.rs) | Reading files, the song in memory, its outline | `scriptorium-codec`, `cantrips` |
| [`src/engine.rs`](src/engine.rs) | The control side, the audio side and the rings between them | `cantrips`, `runecraft-core`, `aethergate` |
| [`src/demo.rs`](src/demo.rs) | A solo as a WAV file | `scriptorium-codec` |
| [`src/selftest.rs`](src/selftest.rs) | The headless checks | `aethergate` (offline), `blueprint-testkit` |
| [`src/main.rs`](src/main.rs) | The terminal, the real device, the WAV file | `aethergate-cpal`, `runecraft-rt`, `scriptorium-codec` |
| [`web/`](web/) | The web page | `aethergate-web` |

### A decision worth copying

**The engine has its own step.** What happens "at the start of the next block" depends on the size of the block, and that
is another one on every device. With a step of 64 frames inside the engine, the same orders give the same samples
everywhere, and the self-test can say so bit for bit. An order waits at most 1.3 ms longer.

## The self-test

`--self-test` builds the same engine, renders with no device and checks what came out. It prints one line per check and
exits 0 only if all pass. `cargo test` runs it too.

**Its role among the blueprints:** this one tests a speed that changes across the end of a part that repeats. No other blueprint
tests that. The part is cut where the tone is opposite to itself, which is the worst place there is. **The deliberate break** is
in the third scenario: a part that is cut off at its end, and not joined to its beginning, has to be noticed.

| Scenario | What it proves |
| --- | --- |
| Speed | At 100 % the song is not changed, bit for bit. At 50, 70 and 95 % it takes as long as it should, and a tone keeps its pitch to 0.1 %. |
| Pitch | 12 and 5 semitones lower, 7 and 12 higher: right to 0.1 %, and as long as before. |
| Faster each time | Twelve rounds from 50 by 5 up to 100 %, at the song's pitch, 5 semitones higher and 7 lower. Each has its length and its pitch, and no step is more than 1 % larger than the tone's own. |
| Drums | A loop of 32 hits, three rounds, of which the second and the third are looked at. A hit is heard once if around its place, from 25 ms before to 40 ms after, there is exactly one attack at least a tenth as steep as the steepest. At 100, 75 and 50 % that is so for all 64: none has no attack, and none has two. |
| Hands | 40 jumps, speeds, pitches and parts while it plays make no step larger than the tone's own. Pause fades to silence, and Play goes on from there. |
| The end | It stops, and Play begins again. A song at another rate than the device's is refused in words. |
| Block sizes | Blocks of 128, 256 and ragged sizes give the same audio, bit for bit, also while it gets faster. |
| The demo | A fingerprint of its hard bar, practised for twelve seconds, three semitones higher. |
| Allocations | A minute with a hand on every control allocates nothing. |

## Gaps

What this app needed and does not have. The first part is for the crates' owners, the second is the app's own limits.

| Gap | What the app does instead |
| --- | --- |
| Nobody has judged the time-stretch by ear yet. The checks measure tones and a drum loop that was made for them. | Listen to your own music, and tell us. |
| A tone below 200 Hz can waver a little where the speed changes at the end of a part: at 110 Hz up to 4 % steeper than it is. | Nothing. It makes no click. |
| No published crate plays a file from the disk while it is read. | A song is held in memory whole, so 20 minutes is the longest. |
| No published crate converts a whole song's sample rate as a stream. | The page runs at the song's rate. In a terminal the two rates must be equal. |
| `scriptorium-codec` 0.1.0 reads WAV and AIFF, not FLAC, MP3 or AAC. | Other files are refused by name. |
| No crate reads a file in pieces into memory, or makes its outline for drawing. | `Reader` and `Song` in `song.rs`, much as in blueprint 03. |
| `aethergate-web` has no worklet that runs a `Process`, no way to hand it a file's samples, and no clock for what is heard. | [`crates/blueprint-web`](../../crates/blueprint-web/) and `web/src/lib.rs`. |

| Limit | Why |
| --- | --- |
| Of files with more than two channels, the first two are played. | They are the front left and right. A true mixdown needs the file's channel layout. |
| A new speed is heard up to 35 ms after the round has begun. | It begins with the next piece of the time-stretch. |
| Not below half the speed. | `Stretch` is tested down to there. |
| The page forgets the song and the part when you close it. | It is for practising. **Save** and, in a terminal, `--render` write a file of the sound. |
| Playing through a loudspeaker from a terminal was not run for this version. | The checks run with no device. |

## License

MIT. See [LICENSE](../../LICENSE).
