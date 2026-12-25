# Blueprint 19: a patch bay

Oscillators, filters and echoes that you join with cables, **while they sound**. Pull a cable and put it somewhere else:
nothing clicks, nothing stops, and an echo goes on ringing after its input is gone.

- Three kinds of module: an oscillator that sounds steadily or on the beat, a filter, an echo. Up to 32 modules and 128
  cables.
- Any module can feed several others, and several can feed one.
- A cable fades in or out in 5 ms, and a knob glides to its new value in 20 ms.
- A cable that would lead the sound in a circle is refused in words, with the way round: `echo1 > filter1 > echo1`.
- In a terminal you rewire it by typing: `osc1 > filter1` puts a cable in, `osc1 x filter1` takes it away.
- [In a web page](#run-it-in-a-browser) you drag cables from socket to socket, and Undo takes a change back while it plays.
- A patch is a few lines of text. Save it, load it, or write one by hand.
- A limiter is last: no sample leaves above -3 dBFS.
- The audio callback never allocates. The app would stop if it did.

It is in [`next/`](../README.md) because its oscillator and filter are from the synth kit, which is public but not yet on
crates.io.

## The formula

Synth kit + echo and limiter + audio graph + audio callback + loudspeakers + a guard + audio files + **the app's own
part** = a patch bay. Every component is a Rust crate that you can use in your own app.

| Component | It gives | What it does here | Where |
| --- | --- | --- | --- |
| [`leyline`](https://github.com/signalsandsorcery/leyline-audio-graph/tree/d5df71f884b91dbc224404bc371f817584dfc416/crates/leyline) at `d5df71f` | An audio graph that can change while it runs | Runs the modules in the right order, adds up what meets in one socket, fades every cable that comes or goes, and keeps each module's memory through all of it. | [`src/bay.rs`](src/bay.rs) |
| [`cantrips-synth`](https://github.com/signalsandsorcery/cantrips-audio-dsp/tree/7b56e3a5dd43ae0b6cbf5ff5623dccac33933b03/crates/cantrips-synth) at `7b56e3a` | A synth kit | The sound of the oscillator, its envelope and the filter, and the glide of every knob. | [`src/module.rs`](src/module.rs) |
| [`cantrips`](https://github.com/signalsandsorcery/cantrips-audio-dsp/tree/7b56e3a5dd43ae0b6cbf5ff5623dccac33933b03/crates/cantrips) at `7b56e3a` | Effects | The echo, and the limiter at the way out. | [`src/module.rs`](src/module.rs) |
| [`aethergate`](https://crates.io/crates/aethergate) 0.1.0 ([source](https://github.com/signalsandsorcery/aethergate-audio-platform)) | The audio callback | Is the one interface the bay is written for. It also runs it with no device, for WAV files and tests. | [`src/bay.rs`](src/bay.rs) |
| [`aethergate-cpal`](https://crates.io/crates/aethergate-cpal) 0.1.0 ([source](https://github.com/signalsandsorcery/aethergate-audio-platform)) | Loudspeakers on a computer | Plays the bay on Windows, macOS and Linux. | [`src/main.rs`](src/main.rs) |
| [`aethergate-web`](https://crates.io/crates/aethergate-web) 0.1.0 ([source](https://github.com/signalsandsorcery/aethergate-audio-platform)) | Loudspeakers in a browser | Plays the same bay in a web page. | [`web/src/lib.rs`](web/src/lib.rs) |
| [`runecraft-rt`](https://crates.io/crates/runecraft-rt) 0.4.1 ([source](https://github.com/signalsandsorcery/runecraft-audio-core)) | A guard for the audio thread | Stops the program if the audio callback ever asks for memory. | [`src/main.rs`](src/main.rs) |
| [`scriptorium-codec`](https://crates.io/crates/scriptorium-codec) 0.1.0 ([source](https://github.com/signalsandsorcery/scriptorium-audio-media)) | Audio files | Writes what the bay plays to a WAV file. | [`src/main.rs`](src/main.rs) |

### The app's own part

- **The patch:** modules, knobs and cables as plain data, every rule about them, and the words for a refusal:
  [`src/patch.rs`](src/patch.rs). The same words are the commands you type and the lines of a saved patch.
- **The modules:** which parts of the kit each one is made of, and how it turns a knob without a click:
  [`src/module.rs`](src/module.rs).
- **The turn:** what is new since the last look, and in which form it goes to the graph: [`src/bay.rs`](src/bay.rs).

To build it step by step, read the [tutorial](TUTORIAL.md).

## Run it

From the folder `next/` (see the [root README](../../README.md) for what to install):

```sh
cd next
cargo run --release -p patch-bay                              # the patch and the modules there are
cargo run --release -p patch-bay -- --play                    # play it, and type to rewire it
cargo run --release -p patch-bay -- --render bay.wav          # no audio device needed
cargo run --release -p patch-bay -- --render bay.wav --replace --at 2 "osc1 x filter1" --at 4 "osc1 > out"
cargo run --release -p patch-bay -- --self-test               # no audio device needed
```

A file that is there already is left alone; `--replace` writes over it, also with `save --replace <file>` while it plays.

While it plays, type a line and press Enter:

| Line | What it does |
| --- | --- |
| `add echo` | A new module: `osc`, `filter` or `echo`. It answers with its name. |
| `filter1 > echo2` | Puts a cable in. |
| `filter1 x echo2` | Takes a cable away. |
| `osc1 pitch=220 shape=sine` | Turns knobs. |
| `remove echo2` | Takes a module away, with its cables. |
| `list` | The patch as it is now. |
| `save my.patch`, `load my.patch` | Keeps the patch, or goes over to another while it sounds. |
| `help` | The modules and their knobs. |

An empty line stops it. It plays on Windows, macOS and Linux through the system's default output device.

## Run it in a browser

[`web/`](web/) is the same bay in a web page: drag a cable from socket to socket, pull one out of an input and put it somewhere
else, or press it to take it away. A cable that cannot go in says why while it is still in your hand. Undo and Redo work while it
plays, and the page keeps your patch for the next visit.

```sh
cargo run --release -p patch-bay-web         # writes 19-patch-bay/web/dist/patch-bay.html
```

The result is one HTML file with everything in it. Put it on any web host that serves `https`, or double-click it. The
build also writes `web/dist/test.html`, the same page with one more button, which works the real controls and reports.

`cargo test --release -p patch-bay-web` calls the engine's functions in the order the page does, rewires the bay 320 times, and
counts that no callback asks for memory.

## The modules

| Module | Knobs |
| --- | --- |
| `osc` | `pitch` 20 to 5000 Hz, `shape` sine, triangle, saw or pulse, `level` 0 to 1, `beat` 0 to 32 hits in a bar of two seconds (0 is a steady tone), `pan` -1 to 1 |
| `filter` | `cutoff` 20 to 20 000 Hz, `resonance` 0.5 to 20, `kind` low, band or high |
| `echo` | `time` 0.02 to 2 s, `feedback` 0 to 0.95, `mix` 0 to 1 |
| `out` | `level` 0 to 1 |

## How it works

```text
 control thread                                              audio thread (the device's callback)
 ──────────────                                              ───────────────────────────────────
 a line ──► Patch ── turn() ──► a description of all of it ──►  the graph ──► device
                                (or one knob's new value)       fades what comes and goes
```

1. **A line changes the patch.** The patch is a list of modules and a list of cables, nothing else. It refuses what cannot
   be, and is unchanged after a refusal.
2. **A turn compares the patch with what the graph was told last.** If a module or a cable is new or gone, it describes the
   whole patch again. If only a knob has moved, it sends the knob.
3. **The graph works the change out on the control side:** the order in which the modules run, the buffers, the fades. The
   audio side takes the result over between two blocks. A module that is in both descriptions goes on where it was: an
   oscillator's wave, a filter's ringing, an echo's last two seconds.
4. **What was cut comes back** to the control side, which frees it at the next turn.

| File | What it holds | Crates |
| --- | --- | --- |
| [`src/patch.rs`](src/patch.rs) | Modules, knobs, cables, commands, refusals | none |
| [`src/module.rs`](src/module.rs) | The sound of each module | `cantrips-synth`, `cantrips`, `leyline` |
| [`src/bay.rs`](src/bay.rs) | The turn, and both sides of the engine | `leyline`, `aethergate` |
| [`web/src/lib.rs`](web/src/lib.rs) | The bay as functions a page can call | `aethergate-web` |
| [`src/selftest.rs`](src/selftest.rs) | The headless checks | `aethergate` (offline), `blueprint-testkit` |
| [`src/main.rs`](src/main.rs) | The terminal, the real device, the WAV file | `aethergate-cpal`, `runecraft-rt`, `scriptorium-codec` |

### A decision worth copying

**Say what you want, not what to change.** No code here adds a cable to a running graph. A command changes plain data, and
one function makes the graph equal to the data. So loading another patch, undoing five steps or moving one cable are the
same thing, and a change that has to wait needs no queue: the next turn looks again at what is wanted by then.

## The self-test

`--self-test` builds the same bay, renders with no device and checks what came out. It prints one line per check and
exits 0 only if all pass. `cargo test` runs it too.

**Its role among the blueprints:** this one tests the join between an audio graph and somebody who keeps rewiring it. The
others build a graph once and play it. Here every check is about what a change must not touch.
**The deliberate break** is in the second scenario: one cable of the half that nobody should touch is pulled and put
back, and the comparison has to notice.

| Scenario | What it proves |
| --- | --- |
| By hand | The built-in patch gives, sample for sample, what the same chain gives when it is written out from the kit's oscillator, filter and delay, with no graph. |
| The other half | One half of the bay plays on the left, the other on the right. The left is rewired 60 times, with modules added and taken away. The right is bit for bit as if nobody had touched anything. |
| The first cable | The first change of all pulls out a cable of the patch the bay began with, on the top of the wave. It fades like any other. |
| A thousand moves | A cable goes between two filters 1000 times, 900 of them inside the fade of the move before. No step is larger than the tone's own and a fade's together, nothing is louder than the tone at rest, and half a second later the sound equals that of a bay which was built that way at once. Memory asked for in the callback would have ended the program. A cable cut without a fade is seen. |
| Turned round | Two filters in a row change places 100 times, with no click, though the old cables and the new ones together would be a circle. |
| Knobs | Eight knobs jump, each while a tone sounds. Each is heard, and none clicks, the echo's time included. |
| A circle | It is refused with the way round, and the sound goes on bit for bit. |
| A loaded patch | The same patch loaded over itself changes no sample, not even in the echo's tail. Another patch sounds as it does when it is the first. |
| A full bay | 32 modules are exchanged for 32 others every 1.3 ms. When there is no room left to fade, the change waits. The last one is what sounds. |
| Block sizes | Ragged blocks give the same samples as even ones. |

## Gaps

What this app needed and does not have. The first part is for the crates' owners, the second is the app's own limits.

| Gap | What the app does instead |
| --- | --- |
| `cantrips-synth` is not on crates.io. | The app is in `next/` and names it by a commit. |
| `leyline`'s `would_cut` is not in the version on crates.io, which is called `leyline-audio-graph`. It says beforehand which old cable a change would cut without a fade, as when `a > b` is turned round to `b > a`. | The app names it by a commit too. `Bay::let_in` asks it, and puts the new cables in when the old one has faded, 5 ms later. |
| `cantrips`' `StereoDelay` jumps when its time changes. | The echo closes for 20 ms, changes its time, and opens again. |
| There is no ready-made way to hand a block to a device with one channel or with more than two. | A few lines at the end of `Audio::block`, the same as in other blueprints. A candidate for `aethergate`. |

| Limit | Why |
| --- | --- |
| Nobody has judged the sound by ear yet. | Every proof here is a measurement of numbers. |
| A knob's new value is heard from the next block on, not on a frame of your choice. | It is an instrument for the hand. The graph can do it: `Time::At`. |
| An echo loses what is in it when its time is changed. | It closes its feedback for that moment. |
| A sound cannot lead back into itself, except inside the echo. | A graph needs an order. A circle needs a delay of at least one block, and this app does not hide one in a cable. |
| In a browser a change is worked out on the thread that makes the sound, between two callbacks, because a page has no other way to that engine. | It is worked out once, however many lines it has. |
| A module that is taken away is gone within 5 ms, an echo's tail with it. | Take its input away first and let it ring. |
| It has been played through a device on Windows only, with the level at 0. | That was the computer at hand. |

## License

MIT. See [LICENSE](../../LICENSE).
