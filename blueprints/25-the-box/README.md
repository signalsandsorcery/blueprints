# Blueprint 25: the box

A drum box for a small computer with no screen, such as a Raspberry Pi. Switch it on and it plays.

- Six beats on four sets of drums. The keys, or later your own buttons, start and stop it and change the beat.
- It goes on for days.
- Pull the power out and put it back: it plays the beat that it played before.
- No sound card yet, or its cable came loose? It waits, and goes on when the card is there.
- It writes to its memory card only when you press a key.

**Tested on a Mac and on Linux without a sound card, not yet on a Raspberry Pi.** It was written for one. It is an ordinary
terminal program with nothing in it that belongs to one kind of computer. If you try it on a small computer, tell us how it
went.

## The formula

Drum machine + audio callback + loudspeakers + a guard + **the app's own part** = the box.

The drum machine is [blueprint 05](../05-all-platform-drum-machine/README.md#the-formula), used as a library and not
changed. It brings the sampler, the sequencer, the musical time, the queue and the samples. The box adds:

| Component | It gives | What it does here | Where |
| --- | --- | --- | --- |
| [`aethergate`](https://crates.io/crates/aethergate) 0.1.0 ([source](https://github.com/signalsandsorcery/aethergate-audio-platform)) | The audio callback | Says when the sound card is gone, and lets the test put a pretended card in the place of the real one. | [`src/machine.rs`](src/machine.rs) |
| [`aethergate-cpal`](https://crates.io/crates/aethergate-cpal) 0.1.0 ([source](https://github.com/signalsandsorcery/aethergate-audio-platform)) | Loudspeakers on a computer | Plays through ALSA on a small Linux computer, and on Windows and macOS. | [`src/main.rs`](src/main.rs) |
| [`runecraft-rt`](https://crates.io/crates/runecraft-rt) 0.4.1 ([source](https://github.com/signalsandsorcery/runecraft-audio-core)) | A guard for the audio thread | Shows that hours of playing take no more memory than the first minute. | [`src/main.rs`](src/main.rs) |

### The app's own part

- **Remembering through a power cut**: [`src/store.rs`](src/store.rs), two files written in turn.
- **Playing without anybody watching**: [`src/machine.rs`](src/machine.rs) opens the sound card again whenever it is gone.
  A candidate for `aethergate`.
- **The beats and the keys**: [`src/beats.rs`](src/beats.rs).

To build it step by step, read the [tutorial](TUTORIAL.md).

## Run it

From the repository root (see the [root README](../../README.md) for what to install):

```sh
cargo run --release -p the-box                              # play; press keys
cargo run --release -p the-box -- --state /tmp/box          # remember in this folder
cargo run --release -p the-box -- --self-test               # no sound card needed
cargo run --release -p the-box -- --self-test --hours 72    # three days, as fast as the computer can
```

Press Enter after each key. They are all on a number pad, so a small USB one will do:

| Key | What it does |
| --- | --- |
| Enter alone, or `p` | Stop, or play again |
| `1` to `6` | This beat |
| `+` or `n`, `-` or `b` | The next beat, the beat before |
| `*` or `d` | The same beat on other drums |
| `q` | Leave. The next start goes on from here. |

A stopped box is still stopped after a power cut. It always begins with the first step of the bar.

### On a small computer

Not tried on one yet, as said above.

1. Install what the [root README](../../README.md#try-it) says for Linux and build the program there with
   `cargo build --release -p the-box`. Take a 64-bit system: nobody has looked
   at a 32-bit one.
2. [`the-box.service`](the-box.service) starts it with the computer. The file says where to copy it and what to change.
   `journalctl -u the-box` shows what the box says.

### Buttons instead of keys

The box reads lines from its standard input, and a line is a key. So a button is anything that writes a line:

```sh
your-button-reader | the-box
```

If the reader ends, the box plays on.

## How it works

```text
 keys ──► Machine ──► the engine of blueprint 05 ──► sound card
             │              ▲
             │              └── opened again whenever it is gone
             └──► saving thread ──► box.a, box.b
```

1. **What should be playing is kept apart from what plays it.** [`State`](src/beats.rs) is three small values: the beat, the
   drums, and whether it plays. A key changes the state. Whenever there is a new engine, it is brought to the state.
2. **One loop does it all.** A hundred times a second `Machine::turn` sends the engine its next notes and looks whether the
   sound card is still asking for sound. If not, it closes the card and tries it once a second.
3. **Saving has a thread of its own.** A memory card can take a second to answer. The notes are sent 100 ms ahead and cannot
   wait for it.

### Three decisions worth copying

**Two files, written in turn.** A power cut destroys at most the file that is being written, and the other one still holds
what was true before. Each has a number that counts up and a checksum, and the newer whole one counts. There is no
renaming, and no guess about what the file system does first.

**No trouble ends the program.** Without a memory card it plays and says that it will forget. Without a sound card it waits.
The service starts it again if it ever does end.

**The log stays small.** The same trouble is written once and not every second. A box that waits a week for its sound card
must not fill its memory card with that.

## The self-test

`--self-test` runs the same box against a pretended sound card. It prints one line per check and exits 0 only if all pass.
`cargo test` runs it too.

| Scenario | What it proves |
| --- | --- |
| Switched on | With nothing remembered it plays within a tenth of a second. Told to expect another beat, the check notices. |
| Keys | After each of 13 keys the box plays exactly what it should: every drum on its frame, or silence. The state is on the disk. |
| Half-written files | The writing is cut after every single byte, with the rest missing or full of zeros. The box finds what was true before, or already the new. |
| Power cuts | The program is really killed 12 times while it saves, and started again. Nothing that was said to be saved is lost. Then the box plays the beat it finds. |
| The sound card goes and comes | The card is gone for a day of the box's time and a key is pressed meanwhile. When it is back, the box plays the new beat. The log has four lines. A card that falls silent without a word is opened again. |
| No sound card at all | Switched on before the card is ready, the box waits for it. |
| The long run | Six hours in 6/8 at 133.7 beats a minute, where no step falls on a round number. Every hit is on its frame, the last bar equals the twentieth sample for sample, and playing allocates no memory. |

**Its role among the blueprints:** this one tests a program that nobody watches: a sound card that goes and comes back, power cuts,
and days without a stop. No other blueprint tests that. **The deliberate break** is in the first scenario: the check is told to
expect another beat than the box plays, and that has to be noticed.

Killing a program is not the same as pulling the plug: the system still writes what the program had given it. The
half-written files stand for the plug. Only a real plug, a real memory card and a real sound card can show the rest.

## Gaps

What this app needed and the published crates do not give yet. Each is a question for the crate's owner, not a defect of
this app.

| Gap | What the app does instead |
| --- | --- |
| `aethergate` has nothing that keeps a stream alive: open it again when it stopped, notice when it only fell silent. | `Machine::turn` in `machine.rs`. |
| `aethergate`'s fake devices either run on the real clock or allocate in each call. Neither can play days in a minute and count allocations. | A host of thirty lines around `Offline`, in `selftest.rs`. |
| Blueprint 05's engine always starts at the beginning of the bar. | The box begins the bar again after a power cut. |
| A single key press without Enter, and the pins of a small computer, need crates that are not ours. | One line is one key, and a button is any program that writes lines. |

## License

MIT. See [LICENSE](../../LICENSE).
