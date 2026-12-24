# Blueprint 22: the plug-in clinic

Name a folder, and every audio plug-in in it is opened, played, saved and loaded again. One line says how each one does. A
plug-in that crashes or hangs is a line like any other, because each one runs in a process of its own.

```text
good     Organ (loudest -8.1 dB, 2.3 % of a block's time)
silent   Strings: it opens, but gives no sound
crashed  Old Echo: it crashed while it played
3 plug-ins: 1 good, 1 silent, 1 crashed.
```

It looks only into the folders you name, and nothing leaves your computer. It is in [`next/`](../README.md) because the
Summoner parts it uses are public but not yet on crates.io.

## The formula

[Blueprint 09, the plug-in host](../09-plugin-host/README.md#the-formula) + a meter + **the app's own part** = plug-in clinic.
Every component is a Rust crate that you can use in your own app; the ones that open and play a plug-in are in blueprint
09's list.

| Component | It gives | What it does here | Where |
| --- | --- | --- | --- |
| [`cantrips`](https://github.com/signalsandsorcery/cantrips-audio-dsp/tree/b5a6abf9b870975451c5b6f2e52d2167bf1e9650/crates/cantrips) at `b5a6abf` | Meter | Finds the loudest sample, and so the silent plug-ins. | [`src/exam.rs`](src/exam.rs) |

### The app's own part

- **The examination and its verdicts**, in [`src/exam.rs`](src/exam.rs).
- **Which files are plug-ins**, in [`src/files.rs`](src/files.rs).

To build it step by step, read the [tutorial](TUTORIAL.md).

## Run it

First the checks. They need no plug-in and no sound card:

```sh
cd next
cargo run --release --locked -p plugin-clinic -- --self-test
```

For real plug-ins you need Summoner's host program; [blueprint 09 says how to build it](../09-plugin-host/README.md#run-it).
Then name a folder:

```sh
cargo run --release --locked -p plugin-clinic -- --host <summoner-host> <folder> --report report.txt
```

The program ends with 0 when all are good, 1 when one is not, and 2 when nothing could be examined.

## The verdicts

A verdict is about this computer and this version of the plug-in, on one short phrase. The worst thing found is the verdict.

| Word | What happened |
| --- | --- |
| `good` | It sounds, in time, and keeps its sound. |
| `slow` | It needs more than half of a block's time (512 frames at 48 000 a second, 10.7 ms), on average. A second one like it, and nothing is left. |
| `forgets` | A knob was turned, the sound was saved and loaded in a new process, and the knob is somewhere else. |
| `loud` | A sample more than 24 dB over full scale: a fault, and bad for ears and speakers. |
| `silent` | It opens and answers, but every sample is zero. A sampler with no samples loaded does that. |
| `broken` | Some of its samples are no numbers. In a song they would silence everything after them. |
| `crashed`, `hung` | Its process ended, or it did not answer in time. The line names the step. |
| `refused` | It could not be opened, with the reason: a file for another system, for example. |

## How it works

```text
 a folder ──► the plug-in files in it
                │   one after another
                ▼
 1 look inside ── a process, with a time limit ──► its name, instrument or effect
 2 play        ── a process ────────────────────► the samples, the time for each block
 3 save        ── a process: turn a knob, read the sound
   load        ── a process: give it the sound, where is the knob?
 4 play again  ── a process, with that sound
                │
                ▼
            one line
```

### Three decisions worth copying

**A new process for every step.** A plug-in that has damaged its own memory in one step cannot spoil the next.

**A knob is compared, not the sound.** Many plug-ins never play the same twice: a chorus runs freely, a drum varies. A
knob stands where it stands. When a plug-in has no knob that turns freely, the line says that nothing was compared.

**The time is measured without a sound card.** Each block is waited for, so the figure is the plug-in's work and the way
there and back, and not how the computer's sound happened to run.

## The self-test

`--self-test` examines plug-ins that are sick on purpose. `cargo test` runs it too.

**Its role among the blueprints:** this one tests the join between a saved sound and a new process: a sound saved by one run of
a plug-in is loaded by the next, for every plug-in in a folder. Blueprint 09 does it for the one plug-in that it plays. **The
deliberate break** is the last check with the stand-in: the saved sound is lost on the way, and the clinic has to say that the
plug-in forgets.

| Check | What it proves |
| --- | --- |
| A folder's plug-in files are found, and nothing inside them | Folders in folders, a plug-in inside a plug-in, capital letters, a folder that is not there. |
| Two good ones, a silent one, one that is far too loud, one that crashes | The verdicts with Summoner's stand-in host. |
| A saved sound that is lost on the way | The knob is looked for in the new process, and not only in the old one. |

With [Summoner's own lab plug-ins](../09-plugin-host/README.md#the-self-test) there are more, all real VST3: three good ones,
one that crashes and one that hangs while it is opened, one that refuses its own sound, and one that crashes, hangs, is slow,
or gives samples that are no numbers, by the turn of a knob.

```sh
cargo run --release --locked -p plugin-clinic -- --self-test --host <summoner-host> --plug-ins <folder with summoner-lab-synth.vst3>
```

A check that cannot fail proves nothing. Each of these faults, put in on purpose, turned the self-test red: the sound is never
given to the second process (the good ones then "forget"), a crash is called a hang, a silent plug-in is called good, and the
search goes on inside a plug-in's own folder. With the lab plug-ins also: a slow one and one with broken samples are called
good.

## Gaps

What this app needed and the components do not give yet. Blueprint 09 has [its own list](../09-plugin-host/README.md#gaps).

| Gap | What the app does instead |
| --- | --- |
| No lab plug-in and no stand-in forgets its sound. | The self-test loses the sound itself, between the two processes. |
| `summoner-testkit` can be slow or give broken samples only through a parameter in the block, which an application does not send. | Those verdicts need the lab plug-ins. |
| Summoner says how long a block took from outside, not how long the plug-in itself worked. | The figure includes the way there and back, a small part of a block. |

## License

MIT. See [LICENSE](../../LICENSE).
