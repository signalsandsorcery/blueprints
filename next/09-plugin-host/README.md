# Blueprint 09: the plug-in host

Open one audio plug-in, hear it at once, see its window, and keep its sound in a file. The plug-in runs in a program of
its own: when it crashes, this one says so, goes on, and brings the plug-in back with its sound.

- Any VST3 plug-in, instrument or effect, that you name by its path; on macOS an Audio Unit (`.component`) too. It never
  looks into the system's plug-in folders.
- An instrument plays a built-in phrase, or the keys you type: `asdf` is C D E F.
- An effect works on a plucked sound that the program makes itself.
- `window` opens the plug-in's own window. `save` and `load` keep and bring back its sound.
- `--render` writes the phrase to a WAV file, with no sound card.
- The audio callback never allocates, takes a lock or waits for the plug-in.

It is in [`next/`](../README.md) because it needs `summoner-scan`, which is public but not yet on crates.io.

## The formula

Plug-in process + what is in a file + block by block to the plug-in + audio callbacks + loudspeakers + lock-free queue +
**the app's own part** = plug-in host. Every component is a Rust crate that you can use in your own app.

| Component | It gives | What it does here | Where |
| --- | --- | --- | --- |
| [`summoner`](https://github.com/signalsandsorcery/summoner-plugin-host/tree/515fbb026768d2ddaf844e771ee6767098d6a203/crates/summoner) at `515fbb0` | The plug-in in a process of its own | Starts the program that holds the plug-in, notices a crash or a hang, starts it again with its sound, and opens the window. | [`src/host.rs`](src/host.rs) |
| [`summoner-scan`](https://github.com/signalsandsorcery/summoner-plugin-host/tree/515fbb026768d2ddaf844e771ee6767098d6a203/crates/summoner-scan) at `515fbb0` | What is in a plug-in file | Finds the plug-ins in the file you name, in a separate process with a time limit. | [`src/find.rs`](src/find.rs) |
| [`summoner-proto`](https://github.com/signalsandsorcery/summoner-plugin-host/tree/515fbb026768d2ddaf844e771ee6767098d6a203/crates/summoner-proto) at `515fbb0` | The words both programs speak | Names a plug-in, the size of a block, and checks the bytes of a saved sound. | [`src/host.rs`](src/host.rs) |
| [`summoner-rt`](https://github.com/signalsandsorcery/summoner-plugin-host/tree/515fbb026768d2ddaf844e771ee6767098d6a203/crates/summoner-rt) at `515fbb0` | Block by block to the plug-in | Hands each block and its notes to the plug-in and takes the sound back, without ever waiting. | [`src/player.rs`](src/player.rs) |
| [`summoner-testkit`](https://github.com/signalsandsorcery/summoner-plugin-host/tree/515fbb026768d2ddaf844e771ee6767098d6a203/crates/summoner-testkit) at `515fbb0` | A stand-in for the plug-in's program | Lets the self-test run with no plug-in. | [`src/stand_in.rs`](src/stand_in.rs) |
| [`runecraft-contracts`](https://crates.io/crates/runecraft-contracts) 0.4.1 ([source](https://github.com/signalsandsorcery/runecraft-audio-core)) | Small agreements between crates | Tells Summoner that this app wants no checksums of the sounds. | [`src/host.rs`](src/host.rs) |
| [`aethergate`](https://crates.io/crates/aethergate) 0.1.0 ([source](https://github.com/signalsandsorcery/aethergate-audio-platform)) | The audio callback | Is the one interface that the player is written for, and runs it with no device in the self-test. | [`src/player.rs`](src/player.rs) |
| [`aethergate-cpal`](https://crates.io/crates/aethergate-cpal) 0.1.0 ([source](https://github.com/signalsandsorcery/aethergate-audio-platform)) | Loudspeakers | Opens the default output on Windows, macOS and Linux. | [`src/main.rs`](src/main.rs) |
| [`runecraft-core`](https://crates.io/crates/runecraft-core) 0.4.1 ([source](https://github.com/signalsandsorcery/runecraft-audio-core)) | A queue with no lock | Brings notes and new chains into the callback, and used chains out of it. | [`src/player.rs`](src/player.rs) |
| [`runecraft-rt`](https://crates.io/crates/runecraft-rt) 0.4.1 ([source](https://github.com/signalsandsorcery/runecraft-audio-core)) | A guard for the audio thread | Stops the program if the callback ever asks for memory. | [`src/main.rs`](src/main.rs) |
| [`cantrips`](https://github.com/signalsandsorcery/cantrips-audio-dsp/tree/7b56e3a5dd43ae0b6cbf5ff5623dccac33933b03/crates/cantrips) at `7b56e3a` | Meter | Says how loud a rendered file is. | [`src/main.rs`](src/main.rs) |
| [`scriptorium-codec`](https://crates.io/crates/scriptorium-codec) 0.1.0 ([source](https://github.com/signalsandsorcery/scriptorium-audio-media)) | Audio files | Writes the WAV file of `--render`. | [`src/main.rs`](src/main.rs) |

### The app's own part

- **What happened, in plain words**: every state of the plug-in as a sentence, in [`src/host.rs`](src/host.rs).
- **Keys as notes, and the plucked sound**, in [`src/phrase.rs`](src/phrase.rs) and [`src/player.rs`](src/player.rs).

To build it step by step, read the [tutorial](TUTORIAL.md).

## Run it

First the checks. They need no plug-in and no sound card:

```sh
cd next
cargo run --release --locked -p plugin-host -- --self-test
```

To open a plug-in you also need Summoner's host program, the one that holds the plug-in. It is not released as a binary
yet, so build it once. It needs git and a C++ compiler, and fetches Steinberg's VST3 SDK:

```sh
git clone https://github.com/signalsandsorcery/summoner-plugin-host
cd summoner-plugin-host
git checkout 515fbb026768d2ddaf844e771ee6767098d6a203
cargo build-host
```

Its last line says where the program is. Then name both. With the host program copied beside `plugin-host`, `--host` is
not needed:

```sh
cargo run --release --locked -p plugin-host -- --host summoner-plugin-host/target.noindex/host/summoner-host <plug-in.vst3>
```

With `--render phrase.wav` it writes the phrase to a file. A file that is there already is left alone; `--replace` writes over it.

Without it, it plays the phrase as soon as the plug-in is ready. Then type:

| Line | What it does |
| --- | --- |
| `play` | the built-in phrase |
| `asdf` and other keys | plays them one after another: `a` is middle C, `w e t y u` are the black keys, `-` is a rest |
| `window` | opens the plug-in's window, or closes it |
| `save <file>`, `load <file>` | keeps the plug-in's sound, brings it back. A file that exists is never replaced |
| `again` | starts the plug-in once more after too many crashes |
| `quit` | ends both programs |

## How it works

```text
 this program                                                        Summoner's host program
 ────────────                                                        ───────────────────────
 control thread (Host) ── commands ──────────────────────────────►   the plug-in, its window, its sound
        ▲        │     ◄─ events: ready, crashed, closed, a sound ──        ▲
        │ meter  │ notes, chains (runecraft-core rings)                     │ blocks in shared memory
        │        ▼                                                          ▼
 audio callback (Player) ── this block's notes and input ────────►   the plug-in's audio thread
        │                 ◄─ the last block's sound ───────────────
        ▼
 the sound card
```

### Three decisions worth copying

**The callback plays the block before.** It hands a block over and takes the previous one back. So it never waits, and a
plug-in that is slow, hung or gone is a short fade to silence. The price is one block of delay.

**A sound that was read is given back at once.** Summoner starts a crashed plug-in with the last sound it was *given*.
[`src/host.rs`](src/host.rs) therefore answers every read with `KeepState`. Summoner also reads the sound when the
plug-in's window closes, so what you changed there survives a crash too.

**Notes wait in frames, not in milliseconds.** The control thread sends a whole phrase at once, and the callback counts
the frames. A busy computer cannot make the phrase stumble.

## The self-test

`--self-test` puts a thread in the place of the sound card and Summoner's stand-in in the place of the plug-in. The
stand-in's "plug-ins" are so simple that every sample is known. It is this same program, started a second time.
`cargo test` runs the checks too.

What only this blueprint tests: other people's plug-in windows and saved sounds in a program that is not Signals & Sorcery
Studio.

| Check | What it proves |
| --- | --- |
| The notes are held exactly as long as written | The instrument's sound equals, sample for sample, a reference made from the list of notes. |
| The effect works on exactly the plucked sound | Its output is the plucked sound, halved, to within −120 dB. |
| Notes in, sound out, silence after | Through the callback, for an instrument and an effect. |
| A saved sound comes back | Two sounds that differ. The first is loaded again and plays the same samples. |
| A file that is no sound is refused | In words, and the plug-in's sound stays as it was. |
| A crash is survived | The program is ended in the middle of a phrase. The audio goes on, the crash is said, the plug-in is back with its sound and plays as loud as before. |
| The window opens and closes | The plug-in's program says so itself. |

With Summoner's own lab plug-ins (`tools/build-plugins.sh --fetch` in its repository) the same checks run on real VST3
plug-ins, and three more: one that hangs while it plays, one that hangs while it is opened, and a file that is no plug-in.

```sh
cargo run --release --locked -p plugin-host -- --self-test --host <summoner-host> --plug-ins <folder with summoner-lab-synth.vst3>
```

Checked on Windows 11 and on macOS (Apple silicon) with Rust 1.99.1. On macOS four of the lab's Audio Units were also opened
and rendered by hand; the self-test has none. The self-test was also run against seven deliberately broken programs: the sound that
was read not given back, a loaded sound not sent, the end of a note lost, the new chain after a crash not played, the effect
given no sound, the window never closed, and a hang called a crash. At least one check failed each time; the last one shows
only with the lab plug-ins.

## Gaps

What this app needed and the components do not give yet. Each is a question for the component's owner.

| Gap | What the app does instead |
| --- | --- |
| `summoner-scan` is not on crates.io. Without it a program cannot learn what is in a plug-in file. | It is named by a commit, so the app is in `next/`. |
| Summoner's host program is not released as a binary, and `cargo install` cannot build it, because the VST3 SDK has to be fetched first. | You build it once, as above. |
| Summoner cannot read or write `.vstpreset` files, the format in which VST3 programs exchange sounds. | A saved sound is a file of this app. Other programs cannot read it. |
| Summoner's bytes do not say which plug-in they are from, and a plug-in may take a stranger's sound without a word. | The app writes the plug-in's number and name before the bytes, and refuses the sound of another plug-in by name ([`src/sound_file.rs`](src/sound_file.rs)). |
| That a sound has to be given back with `KeepState` to survive a crash is not in Summoner's README, only at the command itself. | See the second decision above. |
| Summoner says when a window is closed or missing, but not when it is open. | The app says "Opening its window." |
| `NoStateHash`, which nearly every small app wants, is in `runecraft-contracts` and not in `summoner`. | One more component in the list. |
| No component reads single key presses in a terminal, or a MIDI keyboard. | You type a line of keys and press Enter. |

## License

MIT. See [LICENSE](../../LICENSE).
