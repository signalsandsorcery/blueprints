# Blueprint 17: the sound check

How steady is the audio of this phone, browser or computer? Press one button. A quiet tone plays for half a minute, and
then you read whether there was a gap, whether the audio thread was ever late, how long the sound takes to the loudspeaker,
and more. The result is a text that you can copy. It is built only from Signals & Sorcery crates on crates.io.

- **A soft tone, and it says so before.** 30 dB below full level, far softer than a song. Or check without it.
- **No limits of our own.** A call is late by the rule of `aethergate`: more than two periods after the one before.
- **"Not measured" is an answer.** Where a system does not tell a figure, the result says that, and nothing is guessed.
- **Nothing is sent anywhere.** The text is yours. It names the browser or the system, and no device by its name.

## The formula

Audio callback with counters + loudspeakers + gain that glides + **the app's own part** = a sound check. Every component is
a Rust crate that you can use in your own app.

| Component | It gives | What it does here | Where |
| --- | --- | --- | --- |
| [`aethergate`](https://crates.io/crates/aethergate) 0.2.0 ([source](https://github.com/signalsandsorcery/aethergate-audio-platform)) | The audio callback, and its counters | Is the one interface the tone is written for. Its counters say how many calls came late. | [`src/watch.rs`](src/watch.rs) |
| [`aethergate-cpal`](https://crates.io/crates/aethergate-cpal) 0.2.0 ([source](https://github.com/signalsandsorcery/aethergate-audio-platform)) | Loudspeakers on a computer | Plays the tone, counts the gaps, and says what the device granted. | [`src/main.rs`](src/main.rs) |
| [`aethergate-web`](https://crates.io/crates/aethergate-web) 0.2.0 ([source](https://github.com/signalsandsorcery/aethergate-audio-platform)) | Loudspeakers in a browser | Plays the same tone in a web page. | [`web/src/lib.rs`](web/src/lib.rs) |
| [`cantrips`](https://crates.io/crates/cantrips) 0.6.0 ([source](https://github.com/signalsandsorcery/cantrips-audio-dsp)) | A gain that glides | Lets the tone come and go with no click, and holds it at its level. | [`src/tone.rs`](src/tone.rs) |
| [`runecraft-rt`](https://crates.io/crates/runecraft-rt) 0.4.1 ([source](https://github.com/signalsandsorcery/runecraft-audio-core)) | A guard for the audio thread | Stops the program if the audio callback ever asks for memory. | [`src/main.rs`](src/main.rs) |

### The app's own part

- **What it means:** the figures as a sentence and as a text: [`src/result.rs`](src/result.rs).
- **The device's block in a browser.** A browser asks for 128 frames at a time, and the device takes more at once. How many
  is learned from when the calls come: `Groups` in [`src/watch.rs`](src/watch.rs). A candidate for `aethergate-web`.
- **The time of each call in a browser**, for the count of late ones: `Watch` in the same file. A candidate for
  `aethergate-web`.
- **How far the sound's clock falls behind:** [`src/main.rs`](src/main.rs) and [`web/page/app.js`](web/page/app.js).

More on these under [Gaps](README.md#gaps). To build it step by step, read the [tutorial](TUTORIAL.md).

## Run it

From the repository root (see the [root README](../../README.md) for what to install):

```sh
cargo run --release -p sound-check                    # half a minute of the tone, then the result
cargo run --release -p sound-check -- --silent        # the same without the tone
cargo run --release -p sound-check -- --seconds 300   # five minutes
cargo run --release -p sound-check -- --self-test     # no audio device needed
```

It plays on Windows, macOS and Linux through the system's default output device.

## Run it in a browser

[`web/`](web/) is the same in a web page.

```sh
rustup target add wasm32-unknown-unknown   # once
cargo run --release -p sound-check-web     # writes web/dist/sound-check.html
```

The result is one HTML file of about 140 KB with everything in it. Put it on any web host that serves `https`, or
double-click it. It loads nothing from anywhere and sends nothing.

| Browser | Checked |
| --- | --- |
| Chrome 159 on macOS | All of `test.html`, and playing from a double-clicked file |
| WebKit 26 on macOS (Playwright's build, not the Safari app) | All of `test.html`, and playing from a double-clicked file |
| Firefox, Safari itself, Edge, a real phone | Not yet. If a browser refuses the sound, the page says so. |

## What each line means

| Line | On a computer | In a browser |
| --- | --- | --- |
| **Gaps** | How often the device had nothing to play, as the system reports it. | The same, where the browser counts it. Many do not. |
| **Late calls** | Calls that began more than two periods after the one before. | The same. The browser's clock counts whole milliseconds, or coarser. |
| **Sound's clock** | How far it fell behind the system's clock. Two clocks never run quite alike: some tenths of a millisecond in half a minute are normal. | The same. |
| **Delay** | From the engine to the loudspeaker, as the system reports it. If it leaves something out, the line says what. | The same. |
| **Sample rate** | What the device was opened with. | What the browser plays at. |
| **Device's block** | Frames the device takes at a time. | The same, learned from when the browser calls. |
| **Engine's block** | The most frames one call asks for. | 128. |
| **Audio thread** | Whether the system runs it before others. | Browsers do not tell. |
| **Page hidden** | | How long another page or app was in front. A browser may then slow it down. |

The first sentence of the result follows from them, in this order:

1. It ended before its time: **stopped**.
2. A gap was counted: **not steady**.
3. Gaps cannot be counted, and the clock fell behind by more than two periods: **not steady**.
4. A call was late: **sometimes late**, and whether that made a gap.
5. Gaps and late calls were counted, and there were none: **steady**.
6. Otherwise **nothing went wrong in what can be measured here**.

## How it works

```text
 the page or the terminal                 audio thread (the device's callback)
 ────────────────────────                 ───────────────────────────────────
 tone on, tone off ───── one switch ────► tone ► gain ──► device
 the result ◄─────────── counters ─────── aethergate's Runner around every call
```

On a computer, `aethergate-cpal` gives each call its time, and `aethergate` counts. In a browser, `aethergate-web` works
the time out from the number of frames, so by that clock no call can be late. The page therefore reads the browser's clock
at each call and gives the time to a second `Runner`, which plays nothing and only counts.

## The self-test

`--self-test` checks the tone, the counting and the sentences with no device. It prints one line per check and exits 0 only
if all pass. `cargo test` runs it too.

**Its role among the blueprints:** this one tests `aethergate` on real devices. Everybody who runs it checks a phone, a
browser or a sound card that we do not have. No other blueprint looks at what the device itself reports.

| Scenario | What it proves |
| --- | --- |
| The tone | At 44.1, 48 and 96 kHz it has its level and its note, comes and goes with no click, and leaves silence. |
| The device's block | It is learned from the times of the calls, from 128 to 4096 frames, with a clock of whole milliseconds. |
| Late calls | Half a minute of a browser's calls: even groups and a little unevenness are not late, and six late turns are six. **The deliberate break:** a single turn 11 ms late in half a minute, and the verdict "steady" has to fall. |
| Allocations | Half a minute of playing and counting asks for no memory. |

The sentences are checked by the tests in [`src/result.rs`](src/result.rs).

## Gaps

What this app needed and does not have. The first part is for the crates' owners, the second is the app's own limits.

| Gap | What the app does instead |
| --- | --- |
| `aethergate-web` 0.1.0 gives each call a time that it works out from the number of frames. `aethergate` counts late calls by that time, so in a browser the count is always 0. | [`src/watch.rs`](src/watch.rs) runs a second `Runner` with the browser's clock. |
| `aethergate-web` 0.1.0 does not say how many frames the device takes at a time, nor the delay. | The first is learned from the calls. The page asks the browser for the second. |
| `aethergate-cpal` 0.1.0 reports the block as the only part of the delay. | The result says "at least", and what is missing. |

| Limit | Why |
| --- | --- |
| It does not hear. A loudspeaker that is broken or turned off is not noticed. | For that it would need the microphone. |
| It cannot say why something was late. | It could be any other app or tab. Close them and check again. |

## License

MIT. See [LICENSE](../../LICENSE).
