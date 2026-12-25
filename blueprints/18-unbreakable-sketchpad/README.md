# Blueprint 18: the unbreakable sketchpad

Tap in a tune. **Pull the plug in the middle of a save.** Open it again: the tune is there, and so is every step of Undo.

- A loop of four bars. Tap a note while it plays, and it goes to the nearest sixteenth.
- Undo and Redo as far back as the tune goes, also for what you did before the plug was pulled.
- `!` really ends the program, at a step of the save that is picked by chance. No farewell, nothing written out.
- On opening it says what it found and how old that is.
- The screen says `safe` when your last change can no longer be lost. A change of the last moment may be missing after
  the plug. It is never half there.
- Saving never touches the sound: with a save under way it is bit for bit the same as without one.
- A full disk is said in words, and the save is made up for when there is room.
- The tune is a folder with a text file that you can read.

## The formula

Crash-safe store + a queue to the audio thread + audio callback + limiter + loudspeakers + a guard + audio files +
**the app's own part** = an unbreakable sketchpad. Every component is a Rust crate that you can use in your own app.

| Component | It gives | What it does here | Where |
| --- | --- | --- | --- |
| [`tapestry-store`](https://crates.io/crates/tapestry-store) 0.1.0 ([source](https://github.com/signalsandsorcery/tapestry-session-model)) | A project folder that survives a crash | Keeps every edit in a log, and makes the log and the tune's file last together or not at all. Its simulated disk is what the self-test pulls the plug on. | [`src/keep.rs`](src/keep.rs) |
| [`runecraft-core`](https://crates.io/crates/runecraft-core) 0.4.1 ([source](https://github.com/signalsandsorcery/runecraft-audio-core)) | Parts for the audio thread | The queue that takes each new tune to the audio callback without a lock. | [`src/play.rs`](src/play.rs) |
| [`aethergate`](https://crates.io/crates/aethergate) 0.1.0 ([source](https://github.com/signalsandsorcery/aethergate-audio-platform)) | The audio callback | Is the one interface the player is written for, and says how far the ear is behind it. It also runs it with no device, for WAV files and tests. | [`src/play.rs`](src/play.rs) |
| [`cantrips`](https://crates.io/crates/cantrips) 0.5.0 ([source](https://github.com/signalsandsorcery/cantrips-audio-dsp)) | Effects | The limiter at the way out, for a full hand of keys. | [`src/play.rs`](src/play.rs) |
| [`aethergate-cpal`](https://crates.io/crates/aethergate-cpal) 0.1.0 ([source](https://github.com/signalsandsorcery/aethergate-audio-platform)) | Loudspeakers on a computer | Plays the tune on Windows, macOS and Linux. | [`src/main.rs`](src/main.rs) |
| [`runecraft-rt`](https://crates.io/crates/runecraft-rt) 0.4.1 ([source](https://github.com/signalsandsorcery/runecraft-audio-core)) | A guard for the audio thread | Stops the program if the audio callback ever asks for memory. | [`src/main.rs`](src/main.rs) |
| [`scriptorium-codec`](https://crates.io/crates/scriptorium-codec) 0.1.0 ([source](https://github.com/signalsandsorcery/scriptorium-audio-media)) | Audio files | Writes the tune to a WAV file. | [`src/main.rs`](src/main.rs) |

### The app's own part

- **The tune and its edits**, with Undo as an edit like any other: [`src/tune.rs`](src/tune.rs).
- **The keeper:** a thread that saves, and the rule about the word "safe": [`src/keep.rs`](src/keep.rs).
- **The plug:** a door to the disk that counts the steps and ends the program at one of them: [`src/plug.rs`](src/plug.rs).
- **The voice:** a sine that rises fast and falls slowly, and the beat that strikes it: [`src/play.rs`](src/play.rs).

To build it step by step, read the [tutorial](TUTORIAL.md).

## Run it

See the [root README](../../README.md) for what to install.

```sh
cargo run --release -p unbreakable-sketchpad                             # play it and tap into it
cargo run --release -p unbreakable-sketchpad -- --line "a-d-g" --line "!"  # no audio device needed
cargo run --release -p unbreakable-sketchpad -- --render tune.wav
cargo run --release -p unbreakable-sketchpad -- --self-test
```

A file that is there already is left alone; `--replace` writes over it.

The tune is in the folder `my-tune`; `--tune <folder>` takes another. While it plays, type a line and press Enter:

| Line | What it does |
| --- | --- |
| `a` | Taps a note where the music is now. The keys are `a s d f g h j k`, from low to high. |
| `a-d-g` | Several, a sixteenth apart. `-` is a rest. |
| `2 a-d-g` | The same, from the beginning of bar 2. |
| `tempo 96` | 40 to 240 beats a minute. |
| `undo`, `redo` | As far back as the tune goes. |
| `clear` | Every note goes. `undo` brings them back. |
| `!` | **Pulls the plug.** Start the program again afterwards. |
| `list` | The tune as it is now. |

An empty line stops it.

## How it works

```text
 your thread                     the keeper's thread                        the disk
 ───────────                     ───────────────────                        ────────
 a line ──► Sketch ── edit ────► append it ────────────────────────────────► logs/edits.log
              │                  commit the log and the file as one ───────► tune.txt
              │   "safe" ◄────── only after the commit has come back
              │
              └── the new tune ──► queue ──► the audio callback ──► device
```

1. **A line becomes an edit**, one line of text: `put 12 a-d`, `tempo 96`, `undo`. The tune is what the edits make, and
   nothing else is state.
2. **The callback gets a copy of the new tune.** It knows nothing of files.
3. **The keeper writes the edit into the log and commits.** Before the commit has come back, the folder on the disk opens
   as the tune before; after it, as the tune with the edit. There is no moment in between.
4. **Opening reads the log and does every edit again.** So Undo is there too. It then compares the tune with the tune's
   file: the two were committed as one, so they must say the same.

| File | What it holds | Crates |
| --- | --- | --- |
| [`src/tune.rs`](src/tune.rs) | The tune, the edits, Undo | none |
| [`src/keep.rs`](src/keep.rs) | The book in the folder, and the thread that writes it | `tapestry-store` |
| [`src/plug.rs`](src/plug.rs) | A disk that is cut off at a chosen step | `tapestry-store` |
| [`src/play.rs`](src/play.rs) | The beat, the voice, the callback | `aethergate`, `runecraft-core`, `cantrips` |
| [`src/selftest.rs`](src/selftest.rs) | The headless checks | `tapestry-store` (simulated disk), `aethergate` (offline), `blueprint-testkit` |
| [`src/main.rs`](src/main.rs) | The terminal, the real device, the WAV file | `aethergate-cpal`, `runecraft-rt`, `scriptorium-codec` |

### A decision worth copying

**Keep what the user did, not only what came of it.** Most programs save the document and forget how it was made, so Undo
ends with the program. Here the edits are what is kept, Undo is one of them, and it costs one short line each time.

## The self-test

`--self-test` pulls the plug everywhere and looks at what is left. It prints one line per check and exits 0 only if all
pass. `cargo test` runs it too.

**Its role among the blueprints:** this one tests the join between a crash-safe store and a program that plays and undoes.
The store's own tests show that a commit is whole. These show that what the user was told about it is true.
**The deliberate breaks:** an edit is called safe before its save, and the log and the tune's file are saved one after the
other. Both have to be noticed.

| Scenario | What it proves |
| --- | --- |
| Every step | A session of taps, Undo, Redo and Clear is cut at each of its steps on a simulated disk, and what the disk had not kept for good is lost in many different ways. Each time the folder opens, the edits are the user's own in their order, none that was safe is missing, Undo leads back to the empty tune, and the next save works. |
| A killed program | The program starts itself a second time and kills it 40 times in the middle of a save, on the real disk, also while the folder is being made. On Linux the store refuses a disk that is in memory or does not flush; then this check and the last one say NOT TRIED. |
| A full disk, a failing one | At each step of a save the disk is full, or a flush fails. The save says so, and the next one has every edit, none twice. What another program wrote in the meantime is not written over. |
| The beat | A note begins on its frame at tempos and rates that do not divide, after a hundred rounds too. |
| A tap | A little late, it sounds at once. A little early, it sounds on its step. Never twice, and a key struck again does not click. |
| Sound and saving | 200 changes sound, bit for bit, the same with 20 saves under way and with none. Opened again, the tune sounds as before. |

## Gaps

What this app needed and does not have. The first part is for the crates' owners, the second is the app's own limits.

| Gap | What the app does instead |
| --- | --- |
| `tapestry-store` has a door for a browser's disk (`tapestry-opfs`), but it is not on crates.io. | There is no web page. The library builds for the browser; only that door is missing. |
| `tapestry-store` has no ready-made way to end a program at a chosen step on a real disk. | [`src/plug.rs`](src/plug.rs) is one, 170 lines. A candidate for its `sim` module. |

| Limit | Why |
| --- | --- |
| **Ending a program is not a power cut.** On the real disk only the program was killed, never the computer. | For the power cut there is the simulated disk, which is stricter than real ones. A drive that says it has written and has not is beyond any program. |
| In a terminal a tap counts when you press Enter. | A window or a page would take the key itself. |
| The log is never made shorter. | A change is about 20 bytes, and all of them are the way back. |
| A folder in a cloud drive, on a network or in memory is refused. | The store cannot promise anything there. |
| Nobody has judged the sound by ear yet. | Every proof here is a measurement of numbers. |
| It has been played through a device on Windows only, and there only an empty tune. | That was the computer at hand. |

## License

MIT. See [LICENSE](../../LICENSE).
