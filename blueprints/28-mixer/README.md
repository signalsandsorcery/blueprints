# Blueprint 28: the mixer

Eight tracks play a small song in a loop. Pull it apart: solo the bass, throw the strings to the left, put another effect in
the drums while they play. It is built only from Signals & Sorcery crates. One of
them has a part that is not on crates.io yet, so the build takes that one from its public repository.

- **Every strip has** a fader, pan, mute, solo, one effect before the fader, and two sends: an echo and a room.
- **Effects change while it plays.** The old one fades into the new one in a hundredth of a second. The other tracks do not
  lose a sample.
- **The bass makes room for the kick.** Put Duck into a track, and it steps aside with each beat of the kick.
- **The sum is exact.** With no effects and no sends, what you hear is the eight tracks times their levels, and nothing else.

## The formula

Audio graph + effects + loudspeakers + **the app's own strips and song** = a mixer. Every component is a Rust crate that you
can use in your own app.

| Component | It gives | What it does here | Where |
| --- | --- | --- | --- |
| [`leyline-audio-graph`](https://crates.io/crates/leyline-audio-graph) 0.6.0 ([source](https://github.com/signalsandsorcery/leyline-audio-graph)) | An audio graph | Runs tracks, effects, strips and sends in the right order, and fades one effect into another. | [`src/graph.rs`](src/graph.rs) |
| [`cantrips`](https://crates.io/crates/cantrips) 0.6.0 ([source](https://github.com/signalsandsorcery/cantrips-audio-dsp)) | The effects, the faders and the meters | Gain and pan that glide, two filters, a compressor, an echo, a room, meters, and a limiter at the end. | [`src/graph.rs`](src/graph.rs) |
| [`aethergate`](https://crates.io/crates/aethergate) 0.2.0 ([source](https://github.com/signalsandsorcery/aethergate-audio-platform)) | The audio callback | Is the one interface the engine is written for, with a device or without one. | [`src/engine.rs`](src/engine.rs) |
| [`aethergate-cpal`](https://crates.io/crates/aethergate-cpal) 0.2.0 ([source](https://github.com/signalsandsorcery/aethergate-audio-platform)) | Loudspeakers on a computer | Plays it on Windows, macOS and Linux. | [`src/main.rs`](src/main.rs) |
| [`aethergate-web`](https://crates.io/crates/aethergate-web) 0.2.0 ([source](https://github.com/signalsandsorcery/aethergate-audio-platform)) | Loudspeakers in a browser | Plays the same engine in a web page. | [`web/src/lib.rs`](web/src/lib.rs) |
| [`runecraft-rt`](https://crates.io/crates/runecraft-rt) 0.4.1 ([source](https://github.com/signalsandsorcery/runecraft-audio-core)) | A guard for the audio thread | Stops the program if the audio callback ever asks for memory. | [`src/main.rs`](src/main.rs) |
| [`scriptorium-codec`](https://crates.io/crates/scriptorium-codec) 0.3.0 ([source](https://github.com/signalsandsorcery/scriptorium-audio-media)) | WAV files | Writes the mix to a file, in the terminal and in the page. | [`src/main.rs`](src/main.rs) |

### The app's own part

- **What the hands can set,** and what mute and solo mean: [`src/settings.rs`](src/settings.rs).
- **Which node is connected to which:** `describe` in [`src/graph.rs`](src/graph.rs).
- **The song:** eight tracks, four bars, made with plain arithmetic: [`src/music.rs`](src/music.rs).

To build it step by step, read the [tutorial](TUTORIAL.md).

## Run it

From the repository root (see the [root README](../../README.md) for what to install):

```sh
cargo run --release -p mixer                                    # list the tracks and their settings
cargo run --release -p mixer -- --play                          # play the mix until Enter
cargo run --release -p mixer -- --play --solo bass,kick         # only these two
cargo run --release -p mixer -- --play --insert strings=duck    # another effect
cargo run --release -p mixer -- --render mix.wav                # write it to a WAV file
cargo run --release -p mixer -- --self-test                     # no audio device needed
```

A file that is there already is left alone; `--replace` writes over it.

## Run it in a browser

[`web/`](web/) is the same engine in a web page: eight strips and the master, each with a fader and a meter, and Undo.
**Save** gives the four bars as a WAV file with 24 bits, with the mix as it is then. It is their second round, so the echo and the
room of the end are in the beginning, and the file goes round.

```sh
cargo run --release -p mixer-web         # writes 28-mixer/web/dist/mixer.html
```

The result is one HTML file with everything in it. Put it on any web host that serves `https`, or double-click it. The
build also writes `web/dist/test.html`, the same page with one more button, which works the real controls and reports.

`cargo test --release -p mixer-web` calls the engine's functions in the order the page does, and counts that a minute
of playing with a hand on a fader asks for no memory.

## How it works

```text
 track ─► effect ─► fader, pan ─┬────────────────► master ─► limiter ─► device
                                ├─► echo ───────►  ▲
                                └─► room ──────────┘
```

**A knob** is a parameter of a node. It glides to its new place in ten milliseconds.

**An effect** is a node. To exchange it, the control side describes the whole graph again with that one node changed. The
graph engine compares the two descriptions. What stayed plays on with everything it remembers, the tails of the echo and the
room among it. The old effect fades out while the new one fades in, and the two fades always add up to one.

**Duck** is a compressor with a second wire. It turns its own track down, and what it listens to is the kick. The graph adds the
wire when Duck is put in, and keeps both ways equally late.

**Mute and solo** move the fader. So nothing clicks, and an echo that has begun rings on.

## The self-test

`--self-test` runs the whole engine with no device. It prints one line per check and exits 0 only if all pass. `cargo test`
runs it too.

**Its role among the blueprints:** this one tests changing the graph while it plays. No other blueprint puts nodes in and
takes them out in the middle of the sound.

| Scenario | What it proves |
| --- | --- |
| The sum | The mix equals the eight tracks times their levels, added up with plain arithmetic, to −90 dB. The master never passes −1 dB, even with every fader at the top. |
| Changed while it plays | The bass gets sixty new effects, some before the last has faded in. The other seven tracks stay what they are, to −90 dB, and nothing clicks. An effect put in where another was is, after a second, what it is when it was there from the start. **The deliberate break:** without the fade between two effects the check for clicks has to fail. |
| The sends | The echo and the room equal the same effects called by hand, to −90 dB. |
| The kick and the bass | A bass with Duck in it equals the same compressor called by hand with the kick as its key, to −90 dB, also when nobody hears the kick. It goes 13 dB down and is back within a beat. |
| Solo and mute | The eight solos add up to the whole. With all muted it is silent. |
| A moving fader | Faders, pan and mute thrown from end to end do not click. |
| Meters | They show the loudest sample of what is heard. |
| Block sizes | Blocks of 128 frames and ragged ones give the same audio, bit for bit. |
| Allocations | 21 s with a knob moved every 5 ms ask for no memory, and 400 new effects ask for none in the callback. |

## Gaps

What this app needed and does not have. The first part is for the crates' owners, the second is the app's own limits.

| Gap | What the app does instead |
| --- | --- |
| `cantrips` had no reverb. | One was written for `cantrips` itself. It is on that repository's main branch and in no release yet, so this blueprint names the commit. |

| Limit | Why |
| --- | --- |
| A new effect asks for memory on the browser's audio thread, between two callbacks. | The graph's control side lives there. The callback itself asks for none. |
| An effect has no knobs. | This blueprint is about the strips. |
| Duck listens to the kick and to nothing else. It hears it in front of the kick's fader, so it goes on when the kick is muted. | One wire shows how it is done. To hear the bass without it, choose another effect. |
| No drive among the effects. | `cantrips` has one since; it came after this blueprint. [Blueprint 08](../08-pedalboard/README.md) uses it. |
| An effect that is new remembers nothing. The squeeze is up to 6 dB too loud for some thousandths of a second, until it has pulled the first loud note back. The slap has no echo for its first ninth of a second. | Each effect starts empty when it is put in, as one that is switched on does. Both fade in with the rest, so nothing clicks. |
| Play before the eight tracks are there is remembered: the music begins at the beginning when they arrive. | A page makes its tracks at the first press, which takes a moment. |
| A number outside a knob's range is brought into it, and one that is no number turns the knob to where it is silent or in the middle. | A page can send anything. |
| The terminal sets a mix when it starts and cannot change it while it plays. | The faders are on the page. |
| The page was checked in Chrome and in WebKit on a Mac only: not in Firefox, not on Windows or Linux, and not on a real phone, where only the layout at 390 pixels was looked at. | Those were the browsers at hand. |
| Nobody has heard the page or the mix: the checks ran with the loudspeaker silent. | They measure samples. "Our mix" is our own numbers, new, and not yet judged by ear. |
| It has its own eight tracks and opens no files. | The [media player](../../blueprints/03-media-player/) shows how to open files. |

## License

MIT. See [LICENSE](../../LICENSE).
