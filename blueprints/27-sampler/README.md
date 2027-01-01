# Blueprint 27: the sampler

Drop a sound onto the page and play it over the keys. Set where it starts and ends, let a part of it repeat while a key is
held, and hear no join. It is built only from Signals & Sorcery crates.

- Three sounds come with it. Your own WAV and AIFF files up to 20 minutes, at any sample rate.
- **Find a smooth loop** moves the end of the loop to where it is heard least. The page shows the wave as it goes over the
  join.
- **Fades** at the join, at the beginning of a note and after the key is let go.
- Play with the mouse, with several fingers, on the computer's keys, or press Play for a tune. Hold keeps keys down while you
  drag the loop, and you hear each change at once.
- Your files stay on your device, and are never changed.
- The audio callback never allocates. The app would stop if it did.

## The formula

Sampler and limiter + audio files + audio callback + loudspeakers + lock-free queue + **the app's own part** = a sampler to
play. Every component is a Rust crate that you can use in your own app.

| Component | It gives | What it does here | Where |
| --- | --- | --- | --- |
| [`cantrips`](https://crates.io/crates/cantrips) 0.6.0 ([source](https://github.com/signalsandsorcery/cantrips-audio-dsp)) | A sampler and a limiter | Gives each key its pitch, its loop and its fades, up to 48 notes at once, and keeps the sum below full level. | [`src/patch.rs`](src/patch.rs), [`src/engine.rs`](src/engine.rs) |
| [`scriptorium-codec`](https://crates.io/crates/scriptorium-codec) 0.3.0 ([source](https://github.com/signalsandsorcery/scriptorium-audio-media)) | Audio files | Reads WAV and AIFF a quarter of a second at a time, so that a page can draw in between, and writes the tune. | [`src/sound.rs`](src/sound.rs), [`src/main.rs`](src/main.rs) |
| [`aethergate`](https://crates.io/crates/aethergate) 0.2.0 ([source](https://github.com/signalsandsorcery/aethergate-audio-platform)) | The audio callback | Is the one interface the engine is written for. It also runs the engine with no device, for WAV files and tests. | [`src/engine.rs`](src/engine.rs) |
| [`aethergate-cpal`](https://crates.io/crates/aethergate-cpal) 0.2.0 ([source](https://github.com/signalsandsorcery/aethergate-audio-platform)) | Loudspeakers on a computer | Plays the engine on Windows, macOS and Linux. | [`src/main.rs`](src/main.rs) |
| [`aethergate-web`](https://crates.io/crates/aethergate-web) 0.2.0 ([source](https://github.com/signalsandsorcery/aethergate-audio-platform)) | Loudspeakers in a browser | Plays the same engine in a web page. | [`web/src/lib.rs`](web/src/lib.rs) |
| [`runecraft-core`](https://crates.io/crates/runecraft-core) 0.4.1 ([source](https://github.com/signalsandsorcery/runecraft-audio-core)) | A queue with no lock | Carries keys, sounds and settings to the audio thread, and back which keys the tune holds. | [`src/engine.rs`](src/engine.rs) |
| [`runecraft-rt`](https://crates.io/crates/runecraft-rt) 0.4.1 ([source](https://github.com/signalsandsorcery/runecraft-audio-core)) | A guard for the audio thread | Stops the program if the audio callback ever asks for memory. | [`src/main.rs`](src/main.rs) |

### The app's own part

- **Finding a loop:** it compares the wave before the two ends of the loop and moves one of them until they are most alike:
  [`src/patch.rs`](src/patch.rs).
- **A tune to try a sound with:** [`src/tune.rs`](src/tune.rs).
- **Three sounds,** from plain arithmetic: [`src/demo.rs`](src/demo.rs).
- **Running an engine inside a browser's audio thread, the clock of what is heard, and handing sounds to it**:
  [`web/src/lib.rs`](web/src/lib.rs) and the shared page scripts. A candidate for `aethergate-web`.

To build it step by step, read the [tutorial](TUTORIAL.md).

## Run it

From the repository root (see the [root README](../../README.md) for what to install):

```sh
cargo run --release -p sampler                                              # a tune with the reed
cargo run --release -p sampler -- strings
cargo run --release -p sampler -- voice.wav --root 57 --loop 0.8 1.6 --find --crossfade 40
cargo run --release -p sampler -- bell --save tune.wav                      # no audio device needed
cargo run --release -p sampler -- --self-test                               # no audio device needed
```

A file that is there already is left alone; `--replace` writes over it.

It plays on Windows, macOS and Linux through the system's default output device.

## Run it in a browser

[`web/`](web/) is the same engine with keys to play.

```sh
rustup target add wasm32-unknown-unknown     # once
cargo run --release -p sampler-web           # writes web/dist/sampler.html
```

The result is one HTML file of about 420 KB with everything in it. Put it on any web host that serves `https`, or
double-click it. It loads nothing from anywhere and sends nothing.

- Drag the marks in the wave: blue for what is played, green for what repeats. Or type the places in seconds.
- **Closer** shows the loop large.
- If your sound is out of tune, set **its own key**: the note that was recorded.
- Each sound keeps its loop, fades and tuning while another one is played, a file of yours too: open it again and they are there.
  When the page is loaded again, all sounds begin as they came.
- **Undo** and **Redo**, or Ctrl or Command with Z, go through your last 200 changes to a sound, one by one. Each sound has its own.
- A to K play the white keys and the row above them the black ones. Z and X go an octave down and up. Space plays the tune.

| Browser | Checked |
| --- | --- |
| Chrome 159 on macOS | All of `test.html`, and playing from a double-clicked file |
| WebKit 26 on macOS (Playwright's build, not the Safari app) | All of `test.html`, and playing from a double-clicked file |
| Firefox, Safari itself, Edge, a real phone | Not yet. If a browser refuses the sound, the page says so. |

### How the page works

The engine runs in an AudioWorklet, as in [blueprint 05](../05-all-platform-drum-machine/README.md#how-the-page-works),
with the same shared parts from [`crates/blueprint-web`](../../crates/blueprint-web/).

**A sound is read on the page's thread,** by a second start of the same WebAssembly module, and travels to the audio thread
in pieces. How it is played is ten numbers. They are sent at most once for each picture the screen shows.

**The sliders, the keys and the handles in the wave are [Glyphwork](https://github.com/signalsandsorcery/glyphwork-audio-ui)'s,** our component for audio
controls. A double press sets a slider back, and a screen reader speaks its value with the unit. The keys go down under
several fingers, with the computer's letters, and with the arrows and Enter for who does not see them.

### The page's proof

`cargo test` runs the worklet's functions natively under the guarded allocator: no allocation in a minute. The build also
writes `web/dist/test.html`, the same page with one more button. It works the real page and measures what the worklet put
out; the loudspeaker stays silent.

## How it works

```text
 control thread                              audio thread (the device's callback)
 ──────────────                              ───────────────────────────────────
 file ──► Sound ──► Patch ──► Control ─ ring ─► sampler Pool ──► Limiter ──► device
 keys ───────────────────────────►    ◄─ ring ─ which keys the tune holds
```

1. **A `Patch` says how a sound is played:** from where to where, which part repeats, how it is tuned and how it fades. For
   each key it becomes a `Note` of the sampler.
2. **The sampler reads the sound faster for a higher key** and slower for a lower one, and filters it so that nothing folds
   back into what you hear.
3. **At the end of a loop the sound jumps back.** `Patch::find_loop` puts the end where the wave before it looks like the
   wave before the beginning. Then the crossfade takes care of what is left.
4. **The crossfade has two shapes.** Two waves that are the same are added on straight lines, and stay the same. Two that are
   not would be too quiet in the middle, so they are added with equal power. The app measures which one it is.
5. **The control side keeps every sound** until no note plays it any more. So no memory is freed in the callback.

| File | What it holds | Crates |
| --- | --- | --- |
| [`src/sound.rs`](src/sound.rs) | Reading files, a sound in memory, its outline | `scriptorium-codec`, `cantrips` |
| [`src/patch.rs`](src/patch.rs) | How it is played, and finding a loop | `cantrips` |
| [`src/tune.rs`](src/tune.rs) | The tune | |
| [`src/engine.rs`](src/engine.rs) | The control side, the audio side and the rings between them | `cantrips`, `runecraft-core`, `aethergate` |
| [`src/demo.rs`](src/demo.rs) | Three sounds | |
| [`src/selftest.rs`](src/selftest.rs) | The headless checks | `aethergate` (offline), `blueprint-testkit` |
| [`src/main.rs`](src/main.rs) | The terminal, the real device, the WAV file | `aethergate-cpal`, `runecraft-rt`, `scriptorium-codec` |
| [`web/`](web/) | The web page | `aethergate-web` |

### A decision worth copying

**Measure, and then choose the fade.** Many samplers ask you which shape the crossfade should have. The same comparison that
finds the loop also answers that, so there is nothing to set.

## The self-test

`--self-test` builds the same engine, renders with no device and checks what came out. It prints one line per check and
exits 0 only if all pass. `cargo test` runs it too.

**Its role among the blueprints:** this one tests a sound that repeats inside a held note. No other blueprint tests that.
**The deliberate break** is in the first scenario: a loop that is 37 frames too long and has no fade clicks, and that has to
be noticed.

| Scenario | What it proves |
| --- | --- |
| The loop | A tone of 0.6 seconds goes on for ten seconds as if it had no loop, to −80 dB. Noise repeats to the sample, and is not quieter at the join. |
| The keys | Five notes of sounds at three sample rates have their pitch, to 0.2 hundredths of a half step. |
| Hands | 300 presses and changes make no click. Let go, all is silent and no note hangs. A key let go at once is heard for 20 ms. Forty keys at once stay below full level. |
| The tune | Every key goes down and up on its frame, round after round. |
| Many sounds | 200 sounds, one after the other: each is let go of when nobody hears it any more. |
| Block sizes | Blocks of 128, 256 and ragged sizes give the same audio, bit for bit. |
| The demo | A fingerprint of the three sounds. The reed keeps its level while it is held. |
| Allocations | A minute with the tune and a hand on the keys allocates nothing. |

## Gaps

What this app needed and does not have. The first part is for the crates' owners, the second is the app's own limits.

| Gap | What the app does instead |
| --- | --- |
| `cantrips` does not say where in its sound a note is. | The page works it out from the time, the key and the loop. |
| `cantrips` cannot change the loop of a note that sounds. | When you let go of a mark, the held keys begin again. |
| No crate finds a loop. | `find_loop` in `patch.rs`. A candidate for `cantrips`. |
| No crate finds the pitch of a sound. | You set its own key by ear. |
| No crate reads a file in pieces into memory, or makes its outline for drawing. | `Reader` and `Sound` in `sound.rs`, much as in blueprint 03. |
| `scriptorium-codec` 0.1.0 reads WAV and AIFF, not FLAC, MP3 or AAC, and not the loop points that some WAV files have. | Other files are refused by name. |
| `aethergate-web` has no worklet that runs a `Process`, no way to hand it a sound's samples, and no clock for what is heard. | [`crates/blueprint-web`](../../crates/blueprint-web/) and `web/src/lib.rs`. |

| Limit | Why |
| --- | --- |
| In the page a file can have at most 1 GiB. | The page asks for the size first, so a larger file is never read. |
| One sound for all keys. | Far from its own key a sound gets thin or dull. Many sounds side by side would be another app. |
| No MIDI keyboard. | A browser asks for permission to use one, and not all have it. |
| Of files with more than two channels, the first two are used. | They are the front left and right. A true mixdown needs the file's channel layout. |

## License

MIT. See [LICENSE](../../LICENSE).
