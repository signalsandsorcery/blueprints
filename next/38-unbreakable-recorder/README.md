# Blueprint 38: the unbreakable recorder

Record. **Pull the plug.** Start it again: the take is there, whole, and it says how long it is. It is built only from Signals &
Sorcery crates.

- **It says which second is safe,** all the time, beside the one that is being recorded. What is called safe is still there after
  a crash, a power cut or a full disk.
- **At most a second is at risk,** while the disk keeps up.
- **A slow disk is waited out** for ten seconds. If it takes longer, what was lost is silence of the same length, at its
  place, and you are told where.
- **It finishes by itself.** The next start makes a normal WAV file of what was cut off.
- **Nothing is replaced.** A second take of the same name is `take (2).wav`.
- `!` really ends the program, at any moment. No farewell, nothing written out.
- **No microphone is opened unless you ask:** by itself it records an input that sings. `--microphone` takes yours.
- The audio callback never allocates and never touches the disk. The app would stop if it allocated.

It runs in a terminal. It is in [`next/`](../README.md) because the recorder is not on crates.io yet.

## The formula

Crash-safe recorder + audio callback + microphone + a queue with no lock + meter + WAV files + a guard + **the app's own part** = an
unbreakable recorder. Every component is a Rust crate that you can use in your own app.

| Component | It gives | What it does here | Where |
| --- | --- | --- | --- |
| [`scriptorium-record`](https://github.com/signalsandsorcery/scriptorium-audio-media/tree/64de8bb1f9e0d8ce391d6a4e5bc74e487c0644cd/crates/scriptorium-record) at `64de8bb` | A recorder that survives a crash | Takes the sound from the callback, brings it to the disk in an order that a power cut cannot break, and finishes what was cut off. Its simulated disk is what the self-test pulls the plug on. | [`src/take.rs`](src/take.rs) |
| [`aethergate`](https://crates.io/crates/aethergate) 0.2.0 ([source](https://github.com/signalsandsorcery/aethergate-audio-platform)) | The audio callback | Is the one interface the recorder is written for, and says how many frames a device has lost. | [`src/capture.rs`](src/capture.rs) |
| [`aethergate-cpal`](https://crates.io/crates/aethergate-cpal) 0.2.0 ([source](https://github.com/signalsandsorcery/aethergate-audio-platform)) | A microphone | Opens the default input on Windows, macOS and Linux. | [`src/main.rs`](src/main.rs) |
| [`runecraft-core`](https://crates.io/crates/runecraft-core) 0.4.1 ([source](https://github.com/signalsandsorcery/runecraft-audio-core)) | A queue with no lock | Hands a new take to the callback that is already running. | [`src/capture.rs`](src/capture.rs) |
| [`cantrips`](https://github.com/signalsandsorcery/cantrips-audio-dsp/tree/7b56e3a5dd43ae0b6cbf5ff5623dccac33933b03/crates/cantrips) at `7b56e3a` | Meter | Measures the level of the input. | [`src/capture.rs`](src/capture.rs) |
| [`scriptorium-codec`](https://github.com/signalsandsorcery/scriptorium-audio-media/tree/64de8bb1f9e0d8ce391d6a4e5bc74e487c0644cd/crates/scriptorium-codec) at `64de8bb` | WAV files | Reads the finished takes back in the self-test, which compares them with what came in. | [`src/selftest.rs`](src/selftest.rs) |
| [`runecraft-rt`](https://crates.io/crates/runecraft-rt) 0.4.1 ([source](https://github.com/signalsandsorcery/runecraft-audio-core)) | A guard for the audio thread | Stops the program if the audio callback ever asks for memory. | [`src/main.rs`](src/main.rs) |

### The app's own part

- **The callback:** one short function from the device to the take: [`src/capture.rs`](src/capture.rs).
- **The words:** what is said of a take and of what an earlier run left behind: [`src/take.rs`](src/take.rs).

To build it step by step, read the [tutorial](TUTORIAL.md).

## Run it

From the folder `next/` (see the [root README](../../README.md) for what to install):

```sh
cargo run --release -p unbreakable-recorder -- --folder my-takes                 # records an input that sings
cargo run --release -p unbreakable-recorder -- --folder my-takes --pull 5        # pulls its own plug after five seconds
cargo run --release -p unbreakable-recorder -- --folder my-takes --look          # finishes what was cut off, and says what it was
cargo run --release -p unbreakable-recorder -- --folder my-takes --microphone    # records your default input
cargo run --release -p unbreakable-recorder -- --self-test                       # no audio device needed
```

Enter stops. `!` and Enter pulls the plug. The takes go into the folder you name, and without one nothing is written. This is
what it says, from a run with that input:

```text
$ unbreakable-recorder --folder my-takes --pull 5
The input is made up: no microphone is opened unless you ask for it. To record yours, add --microphone.
recording made-up input at 48000 Hz; the disk has room for 23 hours
Enter stops. ! and Enter pulls the plug. Then start it again.
recorded 0:00.8   safe 0:00.4   level -12.1 dB
recorded 0:02.0   safe 0:01.6   level -12.1 dB
recorded 0:02.8   safe 0:02.4   level -12.1 dB
recorded 0:04.0   safe 0:03.6   level -12.1 dB
Abort trap: 6
$ unbreakable-recorder --folder my-takes --look
SAVED FROM AN EARLIER RUN: my-takes/take.wav, 0:04.8, highest level -12.1 dB; it was cut off
```

The app keeps one small file outside of your takes, `.unbreakable-recorder` in your home folder, and says so when it makes it. It holds a number made by
chance, by which it knows its own takes. In a folder that several computers share it leaves the others' alone, because one of
them may still be recording.

## How it works

```text
 device ─► callback ─► ten seconds in memory ─► writer ─► the sound ─► flush ─► the header that claims it
                                                   └────► a small log: gaps, levels, why it ended
```

1. **The callback** copies the sound into memory and is done. A disk may take as long as it wants.
2. **The writer** writes some sound and waits until the disk really has it. Only then does it write the header that says how
   long the take is. So the header never claims what is not there.
3. **"safe"** is what the header claims and the disk has. The app only shows the number.
4. **After a crash** the file ends in `.wavpart`, and is a WAV file that plays as it is. The next start keeps all sound that is
   proven, gives the file its name, and says once what it was.

| File | What it holds | Crates |
| --- | --- | --- |
| [`src/capture.rs`](src/capture.rs) | The callback, and the control side's hold on it | `aethergate`, `runecraft-core`, `cantrips` |
| [`src/take.rs`](src/take.rs) | A take, its report in words, and what was left behind | `scriptorium-record` |
| [`src/selftest.rs`](src/selftest.rs) | The headless checks | `scriptorium-record`, `scriptorium-codec`, `blueprint-testkit` |
| [`src/main.rs`](src/main.rs) | The terminal, the real device | `aethergate-cpal`, `runecraft-rt` |

### A decision worth copying

**The callback runs before there is a take.** Only the opened device knows its rate and its channels, and the take needs both. So
the callback begins with nothing, and gets the take over a queue when it is made. Making files and waiting for them never
happens on the audio thread, and the next take needs no new device.

## The self-test

`--self-test` builds the same recorder, drives its input by hand and checks the files. It prints one line per check and exits 0
only if all pass. `cargo test` runs it too.

**Its role among the blueprints:** this one tests sound that was called safe and is still there after the plug. No other
blueprint tests that. Each frame of the input is a sample that no other frame has, so a take that is right to the bit has every
frame at its place. **The deliberate break** is there too: a disk that says it has written and has not has to be noticed.

| Scenario | What it proves |
| --- | --- |
| What came in | A take on the real disk is the input, bit for bit. A second one of the same name replaces nothing. The callback asks for no memory, not even as a take ends. |
| The plug | A take of four seconds, cut off at each of the disk's 57 operations, in eight ways each: what was not flushed is lost, kept or torn. All that was called safe is there, and no wrong sample with it. |
| At risk | Looked at every 50 ms: never more than 0.8 s. |
| A disk that lies | It loses what it called stored, and the check sees it. |
| Ended for real | Eight recorders on the real disk are ended while they write. What they had called safe is there, bit for bit. The next start says it once. |
| A full disk | The take ends by itself, is a whole file, and says why. |
| A slow disk | Hanging for 9 seconds costs nothing. Of 14 seconds, what is lost is silence in one named place, and what follows is on its frame. |
| Lost input | One lost frame, and 4 800: both are named, silent, and what follows is on its frame. |
| The device goes away | The take is finished, and says so. |
| The made-up input | The app as it is, for a second and a half: the tone is on the disk from the first frame to the last. |

## Gaps

What this app needed and does not have. The first part is for the crates' owners, the second is the app's own limits.

| Gap | What the app does instead |
| --- | --- |
| The recorder's own simulated disk was not for others to use. | Nothing any more: it is now, with the feature `sim`. This app is the reason. |
| Aethergate's simulated device has an input that is always silent, and it cannot lose frames. | An input that sings, on Aethergate's runner: [`made_up_input.rs`](../../crates/blueprint-testkit/src/made_up_input.rs). The blueprints that record share it. |
| A power cut while a take is being made can leave a small log with no sound. The recorder does not know what it is, and says so at every start. | It passes that on. The file can be deleted. |
| No crate makes the number of an installation and keeps it. | [`origin`](src/take.rs) in forty lines. |

| Limit | Why |
| --- | --- |
| It records and does nothing else: no click, no playing along. | One purpose. [Blueprint 06](../../blueprints/06-count-in-recorder/README.md) counts you in, and [Blueprint 20](../../blueprints/20-demo-tape/README.md) plays the other tracks. |
| Of an input the first two channels are recorded. | A take is mono or stereo. |
| It ends when the device goes away, and does not wait for it to come back. | The take is finished, and you are told. |
| `unbreakable-recorder --microphone` has never recorded from a microphone. | The checks run with no device. Whether it opens one, and how a real one sounds, is not known. |
| No real power was cut. | The program was really ended, on a real disk. The power cut is the simulated disk's: it loses, keeps and tears by chance what was not flushed. |

## License

MIT. See [LICENSE](../../LICENSE).
