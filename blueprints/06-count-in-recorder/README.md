# Blueprint 06: the count-in recorder

A metronome counts you in, then the input is recorded from the downbeat. The take is lined up with what you heard:
its first sample is the moment the downbeat left the speaker, as closely as the devices let anyone tell. Built only
from Signals & Sorcery crates on crates.io.

- A click on every beat, a higher one on the first beat of each bar.
- 30 to 300 beats per minute, 1 to 12 beats a bar, 0 to 4 bars of count-in, 1 to 64 bars recorded.
- **No microphone is opened unless you ask:** by itself it records a made-up input that sings. `--microphone` takes yours.
- The input level, ten times a second, while it counts in and records.
- The take lined up with the output, written as a 24-bit WAV file if you ask for one.
- Every input frame is accounted for. Frames that did not arrive are counted, laid down as silence of the same
  length so everything after stays in place, and named: either the device lost them or this app had no room for
  them.
- Neither audio callback allocates, takes a lock or waits. The app would stop if one allocated.

## The formula

Musical time + audio callbacks + microphone and loudspeakers + lock-free queue + meter + audio files + **the app's own
part** = count-in recorder. Every component is a Rust crate that you can use in your own app.

| Component | It gives | What it does here | Where |
| --- | --- | --- | --- |
| [`orrery-time`](https://crates.io/crates/orrery-time) 0.4.1 ([source](https://github.com/signalsandsorcery/orrery-musical-time)) | Musical time | Says on which frame each click falls. | [`src/click.rs`](src/click.rs) |
| [`aethergate`](https://crates.io/crates/aethergate) 0.2.0 ([source](https://github.com/signalsandsorcery/aethergate-audio-platform)) | The audio callbacks | Is the one interface that the playing side and the recording side are written for, and runs both with no device in the self-test. | [`src/engine.rs`](src/engine.rs) |
| [`aethergate-cpal`](https://crates.io/crates/aethergate-cpal) 0.2.0 ([source](https://github.com/signalsandsorcery/aethergate-audio-platform)) | Microphone and loudspeakers | Opens the default input and output on Windows, macOS and Linux. | [`src/main.rs`](src/main.rs) |
| [`runecraft-core`](https://crates.io/crates/runecraft-core) 0.4.1 ([source](https://github.com/signalsandsorcery/runecraft-audio-core)) | A queue with no lock | Brings the recorded frames, and the time of every callback, out of the audio threads. | [`src/engine.rs`](src/engine.rs) |
| [`runecraft-rt`](https://crates.io/crates/runecraft-rt) 0.4.1 ([source](https://github.com/signalsandsorcery/runecraft-audio-core)) | A guard for the audio thread | Stops the program if a callback ever asks for memory. | [`src/main.rs`](src/main.rs) |
| [`cantrips`](https://crates.io/crates/cantrips) 0.6.0 ([source](https://github.com/signalsandsorcery/cantrips-audio-dsp)) | Meter | Measures the peak and the average level of the input. | [`src/recorder.rs`](src/recorder.rs) |
| [`scriptorium-codec`](https://crates.io/crates/scriptorium-codec) 0.3.0 ([source](https://github.com/signalsandsorcery/scriptorium-audio-media)) | Audio files | Writes the take to a WAV file. | [`src/main.rs`](src/main.rs) |

### The app's own part

- **What makes it a recorder:** the click, the count-in, and the take with its gaps, in [`src/recorder.rs`](src/recorder.rs).
- **Lining up an input with an output that run on two clocks**, in [`src/recorder.rs`](src/recorder.rs). A candidate for
  `aethergate`: see [Gaps](README.md#gaps).

To build it step by step, read the [tutorial](TUTORIAL.md).

## Run it

From the repository root (see the [root README](../../README.md) for what to install):

```sh
cargo run --release -p count-in-recorder                          # count in one bar, record two of a made-up input, report
cargo run --release -p count-in-recorder -- --microphone          # the same with your default input
cargo run --release -p count-in-recorder -- --microphone --tempo 96 --bars 4 --out take.wav
cargo run --release -p count-in-recorder -- --render clicks.wav   # no audio device needed
cargo run --release -p count-in-recorder -- --self-test           # no audio device needed
```

A file that is there already is left alone; `--replace` writes over it.

The clicks play through the system's default output, on Windows, macOS and Linux. **Changed:** the app used to record the
default input at once. Starting a program should not record anybody, so it now counts in over a made-up input and says so;
with `--microphone` it does what it did.

While it runs it prints a level line every 100 ms (`count-in 3/4`, then `recording 1.4/4.0 s`, each with the input's
peak and RMS in dBFS; below −100 dB it says −100.0, and `-inf` for no signal at all). At the end it reports what
happened. From a real run with a microphone (Windows 11, built-in sound card):

```text
input: 442 calls, 0 frames dropped (the app's ring was full), 0 frames lost (the device), 0 clock jumps; output: 431 calls
lined up: downbeat at output frame 109056, take from input frame 116264; latency used: output 480 frames, input 0 frames; call timing spread: output 7.8, input 25.4 frames over 201 and 200 calls
take: 2.00 s at 48000 Hz, peak -21.7 dBFS, rms -50.2 dBFS, 0 gap(s)
```

## How it works

```text
 output callback (Player)          control thread (Recorder)            input callback (Capture)
 ────────────────────────          ─────────────────────────            ────────────────────────
 click on each beat ──► device                                          device ──► blocks of frames
 (frame, time) ── ring ──────────► lines up the two clocks ◄──────────── ring ── (frame, time, frames)
                                   lays the input down, gaps and all
                                   the take, from the downbeat
```

1. **Where each beat falls.** [`src/click.rs`](src/click.rs) asks the tempo map (`orrery-time`) for each beat's
   frame. The clicks are tones made with `+ − × ÷` only.
2. **The output callback.** It plays the clicks, starting a quarter of a second after its first call, and hands the
   control thread each call's device frame and time over a `runecraft-core` ring.
3. **The input callback.** It copies the input into fixed-size blocks, stamped with device frame and time, onto
   another ring. When that ring is full, the block's frames are counted as dropped. Nothing is dropped silently.
4. **Lining up.** An input and an output are two streams on two device clocks, and their frame counts say nothing
   about each other. The bridge is time, read from one clock by both callbacks. [`src/recorder.rs`](src/recorder.rs)
   works out when the downbeat was heard (output call time, plus the buffer, plus what the device reports), and
   which input frame was captured then (input call time, minus what the device reports).
5. **The device is `aethergate`.** Both callbacks implement one trait, `Process`. `aethergate-cpal` runs them on the
   system's devices. `aethergate`'s own runner runs them in the self-test, and its offline renderer runs the player
   for `--render`.

| File | What it holds | Crates |
| --- | --- | --- |
| [`src/click.rs`](src/click.rs) | The clicks and the beat grid | `orrery-time` |
| [`src/engine.rs`](src/engine.rs) | The two callbacks and the rings between them and the control thread | `aethergate`, `runecraft-core` |
| [`src/recorder.rs`](src/recorder.rs) | The control side: lining up, gaps, levels, the take | `cantrips` (the meter) |
| [`src/selftest.rs`](src/selftest.rs) | Simulated devices and the headless checks | `aethergate` (runner, offline), `blueprint-testkit` |
| [`src/main.rs`](src/main.rs) | The terminal, the real devices, the WAV files | `aethergate-cpal`, `runecraft-rt`, `scriptorium-codec` |

### Three decisions worth copying

**A callback is never early.** Calls arrive late when the machine is busy, never before their time. So each clock
line is taken from the *earliest* call near the downbeat, and late calls do not move it. How late the others were is
printed as the timing spread: that is the honest error bar on the alignment.

**A gap keeps its length.** Input is laid down by device frame, not appended. A missing stretch becomes silence of
the same length, so the bars after it are still where they were played.

**Every callback's work is fixed.** No callback waits for the other or for the control thread. Each does bounded
arithmetic, pushes to a lock-free ring, and returns. The control thread has room for the whole session reserved
before the first beat, so it does not allocate while recording either.

## The self-test

`--self-test` runs both callbacks against a pair of simulated devices, wired output to input as a cable would be. It
prints one line per check and exits 0 only if all pass. `cargo test` runs it too. The two simulated devices have
different periods (256 and 480 frames), count frames from unrelated numbers, start at different times and report
latencies, so nothing lines up by accident.

**Its role among the blueprints:** this one tests the join between two devices, one that plays and one that records, each with a
clock and a delay of its own. No other blueprint in this folder records. **The deliberate break** is under Aligned take: a take one
frame late has to be noticed.

| Scenario | What it proves |
| --- | --- |
| Click track | Every click is on its beat's frame, with accents on the bars, at 133.7 bpm where no beat is a round number. |
| Block sizes | The track rendered in blocks of 64, of 256 and of ragged sizes is the same audio. |
| Aligned take | The take starts on the input frame captured as the downbeat sounded, and both channels *equal* the click track from the downbeat on, sample for sample. |
| Late calls | Calls on both devices arrive up to 4 and 6 ms late, differently on each side. The take is still exact, and the lateness is measured. |
| Capture times | A backend that gives each input call's capture time is used directly. The take is exact. |
| Input overrun | The control thread stops reading for 1.6 s and the ring overflows. Every dropped frame is counted and named as this app's, the gap is silent, and the rest of the take equals the click track, in place. |
| Frames the device lost | The device loses a call and says so. The gap is counted, named as the device's, and everything else stays in place. |
| Made-up input | What is recorded without `--microphone`: it sings, and arrives as a microphone would. |
| Allocations | Two seconds of counting in and recording, both callbacks and the control side, allocate nothing. |
| Callback cost | What one call of each callback costs, through `aethergate`'s runner. |

The whole self-test was also run against five deliberately broken recorders: output latency ignored, the average call
taken as the line, a dropped block not counted, a gap not filled, blocks skipped without a count. At least one check
failed each time.

**Callback cost** (Windows 11, x86_64, Rust 1.99.1, release build): output 196 ns per call of 256 frames with
clicks sounding (5.3 ms of audio); input 1.4 µs per call of 480 frames (10 ms of audio), most of it copying the
block onto the ring.

**Fingerprint.** `--render` and the self-test print a fingerprint of the click track. The clicks are made with
`+ − × ÷` only, so it is the same on every platform measured so far, and the self-test fails if it is another:

| Platform | `--render` at defaults (120 bpm) | Self-test (133.7 bpm) |
| --- | --- | --- |
| Windows 11, x86_64, Rust 1.99.1 (debug and release) | `3ef84a60add063e9` over 5.53 s | `89bd64531882f239` over 238149 frames |
| Ubuntu 26.04, Rust 1.99.1 (CI) | the same | the same |
| macOS 15, Apple silicon, Rust 1.99.1 (CI) | the same | the same |

A different value on your machine is worth an issue, with your platform in it.

## Gaps

What this app needed and the published crates do not give yet. Each is a question for the crate's owner, not a
defect of this app.

| Gap | What the app does instead |
| --- | --- |
| `aethergate-cpal` 0.1.0 gives an input stream and an output stream no shared clock: each stream's `IoTime::host_ns` counts from its own start, `clock_domain` is `None` and `capture_time` is `false`, so `host_ns` is when a call began. | Both callbacks read the app's own monotonic clock at the start of each call. The take is lined up to within the printed timing spread (tens of frames on a quiet machine), not to the frame. |
| `aethergate-cpal` 0.1.0 reports only `buffer_frames` (the period). The device's own output and input latencies are unknown. | They count as 0, so the take can start late by the devices' hidden latency, typically a few milliseconds. Only a loop from output to input can measure that. |
| `aethergate` has no duplex stream: one callback with the input and the output of one device on one clock. | Two streams, lined up by time. Drift between the two device clocks during a long take is not corrected. |
| `aethergate` has no "the right host for this platform". An app names a backend crate. | `main.rs` names `aethergate-cpal`. |

## License

MIT. See [LICENSE](../../LICENSE).
