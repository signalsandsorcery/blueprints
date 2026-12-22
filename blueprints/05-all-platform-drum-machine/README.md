# Blueprint 05: the all-platform drum machine

A drum machine small enough to read in one sitting, built only from Signals & Sorcery crates on crates.io.

- Eight pads: kick, snare, closed hat, open hat, clap, two toms, rim.
- One bar of sixteenth-note steps, each off, a hit or an accent.
- Swing from 50 % (straight) to 75 %.
- 4/4 or 7/8.
- Tempo, swing and steps can change while it plays. A change is heard three blocks later (16 ms at blocks of 256
  frames), and nothing before it is disturbed.
- Every hit starts on its exact output frame, at any block size.
- The closed hat fades the open hat out, as on a real kit.
- A limiter keeps the output under −3 dBFS.
- The audio callback never allocates. The app would stop if it did.

It needs no sample files: the eight sounds are synthesized at start-up.

## Run it

From the repository root (see the [root README](../../README.md) for what to install):

```sh
cargo run --release -p all-platform-drum-machine                       # play; type commands
cargo run --release -p all-platform-drum-machine -- --tempo 96 --swing 62
cargo run --release -p all-platform-drum-machine -- --meter 7/8
cargo run --release -p all-platform-drum-machine -- --seconds 10       # play ten seconds, report, exit
cargo run --release -p all-platform-drum-machine -- --render beat.wav  # no audio device needed
cargo run --release -p all-platform-drum-machine -- --self-test        # no audio device needed
```

While it plays, type a command and press Enter:

```text
> show
4/4 at 120 bpm, swing 50%
        1 . . . 2 . . . 3 . . . 4 . . .
kick    X . . . x . . . . . x . x . . .
snare   . . . . X . . . . . . . X . . .
hat     x . x . x . x . x . x . x . x .
...
> clap 7            toggle step 7 of the clap: off, hit, accent, off
> kick 3 X          set step 3 of the kick to an accent (X accent, x hit, . off)
> hat xxxxxxxxxxxxxxxx
> tempo 96.5
> swing 62
> meter 7/8
> stop
> play
> status
> quit
```

It plays on Windows, macOS and Linux through the system's default output device.

## How it works

```text
 control thread                                 audio thread (the device's callback)
 ──────────────                                 ───────────────────────────────────
 Pattern ──► Timeline ──► Sequencer             Player ──► sampler Pool ──► Limiter ──► device
                             │ events with                ▲
                             │ exact frames               │
                             └──────── ring ──────────────┘
```

1. **A pattern becomes notes.** [`src/pattern.rs`](src/pattern.rs) turns steps into notes at tick positions in a
   one-bar region. Swing is arithmetic on ticks: the second sixteenth of each eighth note moves later.
2. **The sequencer turns ticks into frames.** `procession` plays the region in a loop one bar long. It asks the
   tempo map (`orrery-time`) which output frame each tick falls on and emits events stamped with that frame, a
   little ahead of the audio (100 ms).
3. **A ring carries the events.** `runecraft-core`'s single-producer, single-consumer ring moves them to the audio
   thread without a lock.
4. **The callback plays them.** A `procession` player hands each block the events that fall in it, with their
   offset in the block. A note-on starts a voice of the `cantrips` sampler at that offset. The mix goes through the
   `cantrips` limiter.
5. **The device is `aethergate`.** The app implements one trait, `Process`. `aethergate-cpal` runs it on the
   system's audio device. `aethergate`'s offline renderer runs the very same object with no device, which is how
   `--render` and `--self-test` work.

Start reading at [`src/engine.rs`](src/engine.rs). It is the whole design in one file.

| File | What it holds | Crates |
| --- | --- | --- |
| [`src/kit.rs`](src/kit.rs) | The eight sounds, made with plain arithmetic | `cantrips` (the note settings only) |
| [`src/pattern.rs`](src/pattern.rs) | Steps, swing and meter, as a timeline | `procession`, `orrery-time` |
| [`src/engine.rs`](src/engine.rs) | The control side, the audio side and the ring between them | `procession`, `cantrips`, `runecraft-core`, `aethergate` |
| [`src/selftest.rs`](src/selftest.rs) | The headless checks | `aethergate` (offline), `blueprint-testkit` |
| [`src/main.rs`](src/main.rs) | The terminal, the real device, the WAV file | `aethergate-cpal`, `runecraft-rt`, `scriptorium-codec` |

### Three decisions worth copying

**The device owns the sample rate.** The engine is built inside `Process::prepare`, when the device has said what
it grants, and the control half comes back through a channel. Nothing guesses a rate before the device has
answered, and the sounds are synthesized at the granted rate, so the sampler never resamples.

**Only the sequencer says which frame a tick is.** The app never multiplies a tempo by a sample rate. When the
tempo changes mid-bar, the sequencer answers with the frame the change takes effect on, and everything after
follows from the tempo map.

**A change is asked for slightly ahead of the audio.** An edit is given to the sequencer with a frame three
blocks ahead. The sequencer takes back the events it had already sent for later frames and sends new ones. So an
edit is heard quickly, and the audio thread never has to be interrupted or locked.

## The self-test

`--self-test` builds the same engine, renders with no device and checks what came out. It prints one line per
check and exits 0 only if all pass. `cargo test` runs it too.

| Scenario | What it proves |
| --- | --- |
| 4/4 straight | Four bars of the demo beat. Every hit is on the frame worked out from the tempo map, and the first bar's kicks are on frames worked out by hand. The audio equals a reference to 90 dB or better. |
| Block sizes | The same four bars in blocks of 64, of 256 and of ragged sizes give the same samples and the same hits. |
| 7/8 with swing | 133.7 beats per minute, 62 % swing: nothing lands on a round number, and every hit is still exact. A bar is three and a half beats, to the frame, every time. |
| Hi-hat choke | The closed hat fades the open hat to silence within 10 ms: a fade, not a cut. |
| Changes while playing | A tempo change mid-bar, then an edit of the steps. Hits before each change are untouched, hits after are exact, and the audio still equals the reference. |
| Limiter | Every pad at full level on one step would peak far above the ceiling. The output stays under it. |
| Allocations | Four bars of playing allocate nothing, on the audio side or the control side. |

The reference in these checks is made the simplest way there is: paste each sound into an empty buffer at its
frame, times its gain. The engine's output minus that reference is the *null test*. A hit one frame out, a wrong
gain or a click leaves a residual far above the limit.

The 4/4 scenario also prints a fingerprint of the rendered audio. The sounds are made with `+ − × ÷` only, so the
fingerprint is meant to be the same on every platform. Compare yours with another machine's.

First measured value: `af8f2daf325b861f` over 389568 frames (Windows 11, x86_64, Rust 1.99.1; the same in the debug
and the release build). A different value on your machine is worth an issue, with your platform in it.

## Gaps

What this app needed and the published crates do not give yet. Each is a question for the crate's owner, not a
defect of this app.

| Gap | What the app does instead |
| --- | --- |
| `procession` has no swing or groove. | Swing is tick arithmetic in `pattern.rs`. |
| There is no ready-made "control thread" loop for `procession`: compile to the lookahead, push into a ring, pop into a player. Every app writes the same eighty lines. | `Control::pump` and `Audio::block` in `engine.rs`. |
| The `cantrips` sampler has choke groups but no velocity layers and no round-robin. | One sound per pad; velocity only changes the gain. |
| `aethergate` has no "the right host for this platform". An app names a backend crate. | `main.rs` names `aethergate-cpal`, which covers Windows, macOS and Linux. |
| The phone and browser hosts need their own entry points (an app bundle, a web page), and `runecraft-rt` does not build for the browser, so the allocation guard cannot be installed there. | This first cut is the desktop app. The library has no platform code, so a phone or browser front end can reuse it as it is. |
| No pad or step-grid widget is published. | A terminal. |
| `cantrips::math` uses each system's own maths library, so its results can differ in the last bit between platforms. | The kit uses its own arithmetic sine and decay. |

## License

MIT. See [LICENSE](../../LICENSE).
