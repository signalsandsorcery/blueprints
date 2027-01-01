# Blueprint 05: the all-platform drum machine

A drum machine small enough to read in one sitting, built only from Signals & Sorcery crates on crates.io.

- Eight pads: kick, snare, closed hat, open hat, clap, two toms, rim.
- Six styles: rock, house, hip hop, swing, a waltz and a ballad. A style brings its beat, tempo and swing, and the kit that suits it.
- Eight samples for each pad. Three kits are made of them (acoustic, electronic, trap), and a fourth is synthesized. A kit
  changes the sounds alone.
- Shuffle gives one drum, or all of them, another sound while the steps stay.
- Undo takes back every change of the beat and of the sounds, so that a style never costs you a beat of your own.
- One bar of sixteenth-note steps, each off, a hit or an accent.
- Swing from 50 % (straight) to 75 %.
- 4/4, 3/4 or 6/8. A bar of 3/4 and one of 6/8 have twelve steps each: the first has three beats of four steps, the second two of
  six. The tempo counts quarter notes in every meter.
- Tempo, swing, steps and sounds can change while it plays. A change of the steps is heard three blocks later (16 ms at blocks of 256
  frames), and nothing before it is disturbed.
- Every hit starts on its exact output frame, at any block size.
- The closed hat fades the open hat out, as on a real kit.
- A limiter keeps the output under −3 dBFS.
- The audio callback never allocates. The app would stop if it did.

The samples are in [`samples/`](samples/) and in the program itself, so it opens no file. Signals & Sorcery made them with
its own open-source sample generator and Stable Audio 3. [Their README](samples/README.md) has the prompt of each and
says how they were chosen and prepared.

## The formula

Sampler + musical time + sequencer + audio callback + loudspeakers + lock-free queue + audio files + **the app's own part**
= drum machine. Every component is a Rust crate that you can use in your own app.

| Component | It gives | What it does here | Where |
| --- | --- | --- | --- |
| [`cantrips`](https://crates.io/crates/cantrips) 0.6.0 ([source](https://github.com/signalsandsorcery/cantrips-audio-dsp)) | Sampler, limiter | Plays every hit from its exact sample on, lets the closed hat fade the open one, and keeps the mix under −3 dBFS. | [`src/engine.rs`](src/engine.rs) |
| [`orrery-time`](https://crates.io/crates/orrery-time) 0.4.1 ([source](https://github.com/signalsandsorcery/orrery-musical-time)) | Musical time | Says on which sample a sixteenth note falls, at any tempo, in 4/4, 3/4 and 6/8. | [`src/pattern.rs`](src/pattern.rs) |
| [`procession`](https://crates.io/crates/procession) 0.2.0 ([source](https://github.com/signalsandsorcery/procession-timeline-engine)) | Sequencer | Plays the steps as a loop one bar long, and takes back what it had already sent when you change them. | [`src/engine.rs`](src/engine.rs) |
| [`aethergate`](https://crates.io/crates/aethergate) 0.2.0 ([source](https://github.com/signalsandsorcery/aethergate-audio-platform)) | The audio callback | Is the one interface the engine is written for. It also runs the engine with no device, for WAV files and tests. | [`src/engine.rs`](src/engine.rs) |
| [`aethergate-cpal`](https://crates.io/crates/aethergate-cpal) 0.2.0 ([source](https://github.com/signalsandsorcery/aethergate-audio-platform)) | Loudspeakers on a computer | Plays the engine on Windows, macOS and Linux. | [`src/main.rs`](src/main.rs) |
| [`aethergate-web`](https://crates.io/crates/aethergate-web) 0.2.0 ([source](https://github.com/signalsandsorcery/aethergate-audio-platform)) | Loudspeakers in a browser | Plays the same engine in a web page. | [`web/src/lib.rs`](web/src/lib.rs) |
| [`runecraft-core`](https://crates.io/crates/runecraft-core) 0.4.1 ([source](https://github.com/signalsandsorcery/runecraft-audio-core)) | A queue with no lock | Carries notes, taps and Shuffle to the audio thread, which never waits. | [`src/engine.rs`](src/engine.rs) |
| [`runecraft-rt`](https://crates.io/crates/runecraft-rt) 0.4.1 ([source](https://github.com/signalsandsorcery/runecraft-audio-core)) | A guard for the audio thread | Stops the program if the audio callback ever asks for memory. | [`src/main.rs`](src/main.rs) |
| [`scriptorium-codec`](https://crates.io/crates/scriptorium-codec) 0.3.0 ([source](https://github.com/signalsandsorcery/scriptorium-audio-media)) | Audio files | Reads the samples, and writes the beat to a WAV file, in the terminal and in the page. | [`src/kit.rs`](src/kit.rs) |

The 64 drum samples come from the Signals & Sorcery drum pack, which we made with our own open-source generator and
Stable Audio 3. [Which ones, and their prompts](samples/README.md).

### The app's own part

- **What makes it a drum machine:** eight pads and sixteen steps, the styles and the kits, Shuffle and Undo, the synthesized
  kit, the terminal and the page.
- **Swing**, because the sequencer has none: arithmetic on ticks in [`src/pattern.rs`](src/pattern.rs). A candidate for
  `procession`.
- **Which step sounds on this frame**, for the light: `step_at` in [`src/engine.rs`](src/engine.rs). A candidate for
  `procession`.
- **The loop that feeds the audio thread** from the sequencer: `pump` in [`src/engine.rs`](src/engine.rs). A candidate for
  `procession`.
- **Running an engine inside a browser's audio thread, and the clock of what is heard**:
  [`web/src/lib.rs`](web/src/lib.rs) and the shared page scripts. A candidate for `aethergate-web`.

More on these under [Gaps](README.md#gaps). To build it step by step, read the [tutorial](TUTORIAL.md).

## Run it

From the repository root (see the [root README](../../README.md) for what to install):

```sh
cargo run --release -p all-platform-drum-machine                       # play; type commands
cargo run --release -p all-platform-drum-machine -- --style hiphop
cargo run --release -p all-platform-drum-machine -- --tempo 96 --swing 62
cargo run --release -p all-platform-drum-machine -- --meter 3/4 --kit electronic
cargo run --release -p all-platform-drum-machine -- --seconds 10       # play ten seconds, report, exit
cargo run --release -p all-platform-drum-machine -- --render beat.wav  # no audio device needed
cargo run --release -p all-platform-drum-machine -- --self-test        # no audio device needed
```

A file that is there already is left alone; `--replace` writes over it.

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
> style house       rock, house, hiphop, swing, waltz or ballad: beat, tempo, swing and kit
> kit trap          acoustic, electronic, trap or synth: only the sounds
> shuffle snare     another sound for the snare
> shuffle           another sound for every drum
> undo              back to the beat and the sounds before
> tempo 96.5
> swing 62
> meter 6/8
> stop
> play
> status
> quit
```

It plays on Windows, macOS and Linux through the system's default output device.

## Run it in a browser

[`web/`](web/) is the same engine in a web page: a grid to tap or draw on, pads to strike, and a light on the step you hear.

```sh
rustup target add wasm32-unknown-unknown        # once
cargo run --release -p drum-machine-web         # writes web/dist/drum-machine.html
```

The result is one HTML file of 3.3 MB with everything in it, the samples included (1.9 MB if the host compresses it). Put it on any web host that serves `https`, or
double-click it. It loads nothing from anywhere and sends nothing.

- **Style** changes the beat with its tempo and swing, and the kit with it. While it plays, the new beat goes on from where the
  bar is. **Drum sounds** changes the kit alone, and the beat stays.
- Press a step once for a hit, again for an accent, a third time for off. Drag along a row and every step you pass gets the
  same; Escape takes back what you are drawing. A phone shows a bar in two lines, and one of 3/4 in three, a line for each
  beat. A finger that goes up or down scrolls the page.
- The crossed arrows beside a drum are Shuffle: another sound for it. You hear it at the drum's next step, or at once if
  nothing plays. It is never one of the last four.
- **Undo** takes back the last change of the beat or of the sounds, up to 200 of them: a step, a stroke, a slider, Clear, a
  style, a kit, a Shuffle. A style over a beat you drew says so, and Undo brings yours back with its sounds.
- Space plays and stops, `1` to `8` strike the drums, Shift and `1` to `8` shuffle them, the arrow keys and Enter work the grid, and
  Shift with an arrow draws. Every step has a name for screen readers.
- The beat and its sounds are kept when the page is closed. The page's address holds them too, so **Copy link** shares
  them. So the page never asks before you leave it. A link that is damaged, or from a later version, is refused in one line.
- **Save** gives four bars as a WAV file with 24 bits. It goes round without a seam: a cymbal that rings on over the last bar is
  heard at the beginning of the first. The name says the beat, the tempo and the meter.

| Browser | Checked |
| --- | --- |
| Chrome 159 on macOS | All of `test.html`, and playing from a double-clicked file |
| WebKit 26 on macOS (Playwright's build, not the Safari app) | All of `test.html`, and playing from a double-clicked file |
| Firefox, Safari itself, Edge, a real phone | Not yet. If a browser refuses the sound, the page says so. |

### How the page works

**The grid and the sliders are [Glyphwork](https://github.com/signalsandsorcery/glyphwork-audio-ui)'s,** our component for audio
controls in the browser. `build` in [`web/page/app.js`](web/page/app.js) gives it the drums' names, the two buttons before each
row and the beats, and hears of each step that a hand changes. How it looks is the page's own style. What a style, a kit and
Shuffle do, and when a step is heard, is the app's.

`web/page/worklet.js` runs the engine in an AudioWorklet. `aethergate-web`'s `WebRunner` drives the same `Process` that
the desktop app gives to its device, 128 frames at a time. [`web/src/lib.rs`](web/src/lib.rs) is a dozen exported
functions around it. [`crates/blueprint-web`](../../crates/blueprint-web/) has what every page needs and puts the parts
into one file. There is no bundler and no JavaScript package.

**The light follows the loudspeaker, not the engine.** The engine renders ahead of what is heard: by some 25 ms on a
laptop, by much more with wireless headphones. The worklet sends each step's number and its exact frame 50 ms before
the engine gets there, because the page's thread can be busy just when the step sounds. The page keeps it until the
browser says that frame is at the loudspeaker. A change takes back the steps it makes wrong.

**An edit allocates, the callback does not.** A page has one audio thread, and without special headers it cannot share
memory with it. So both halves of the engine live in the worklet. A new pattern arrives as a message between two
callbacks, and handing it to the sequencer allocates there. Rendering never does.

`web/src/lib.rs` exports its functions by name, and Rust calls `#[unsafe(no_mangle)]` unsafe code. This crate therefore
says `deny` where the workspace says `forbid`. It has no `unsafe` block.

**Save makes the file on the page.** The engine's module is there a second time, gets the same beat, and renders faster than
real time into a WAV file, a piece at a time, so that the page never stands still. The sound goes on meanwhile.

### The page's proof

`cargo test` runs the worklet's functions natively under the guarded allocator: no allocation in a minute of the fullest
pattern. The rest needs a browser. The build also writes `web/dist/test.html`, the same page with one more button. It
works the real controls and measures what the worklet put out; the loudspeaker stays silent.

| Check | What it proves |
| --- | --- |
| Exact frames | Steps clicked into the grid, rendered with each kit in its own tempo, swing, meter and sample rate. The output minus each sound pasted at its frame, worked out in the test from the tempo alone, leaves nothing (6e-8). One hit moved by one frame leaves 0.13 or more, so the check can see it. |
| Styles and kits | While it plays, every style and every kit is pressed. After a style the grid differs, its kit is lit, one bar taken at the last point before the loudspeaker differs from the bar before, step by step in the lows and the highs, and is the same as that style made alone. The light leaves no step out. After a kit the sound differs in the same way and the grid stays. |
| Undo | A beat drawn by hand comes back after a style, on the page and in the sound. Steps, strokes, sliders, meter, Clear, styles and kits are taken back one by one. |
| Strokes and keys | Escape in the middle of a stroke puts every step back, and leaves nothing for Undo. With a step in focus a digit still strikes its drum, and the arrows lead to the two buttons and back. |
| Old links | Links from the time when Hip hop was the name of a kit open the same beat with the same sounds. The page had 7/8 once: a link with it opens in 4/4 with all its steps. |
| Meters | The numbers and the gaps over the steps are where the beats of 4/4, 3/4 and 6/8 start. |
| Save | In 4/4 and in 6/8 the file is whole bars long, and it is what the worklet renders when the beat has gone round for four seconds, sample for sample. One frame late would be noticed. An empty beat gives no file, and the page says why. |
| Shuffle | 48 presses never bring back one of a drum's last four sounds and never touch another drum. Undo goes back through all of them. The link holds the sounds. |
| The light's frames | The frame sent with each step is that same frame. |
| Light and sound | While it plays, a second worklet notes the frame each sound starts on. In every picture drawn the light is on the step that is heard. It is never ahead, and behind by at most one picture and 10 ms (measured: 18 to 24 ms in all, at 60 pictures a second). It takes the browser's word for the loudspeaker's delay. |
| In another tab | A change made just before the page is hidden reaches the engine. |
| After a lock | If the browser stops the sound, the page shows it, and one press starts it again. |
| Speed | A minute with all eight drums on every step takes about 1 % of one core in Chrome, on an Apple laptop. |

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
5. **Another sound is a number.** `scriptorium-codec` reads every sample before the audio starts. Choosing sounds sends
   eight small numbers through a second ring. A voice holds a handle to its samples, so a hit that rings keeps its sound,
   and the callback neither loads nor frees anything.
6. **The device is `aethergate`.** The app implements one trait, `Process`. `aethergate-cpal` runs it on the
   system's audio device. `aethergate`'s offline renderer runs the very same object with no device, which is how
   `--render` and `--self-test` work.

Start reading at [`src/engine.rs`](src/engine.rs). It is the whole design in one file.

| File | What it holds | Crates |
| --- | --- | --- |
| [`src/kit.rs`](src/kit.rs) | The samples and the kits, and the kit made with plain arithmetic | `scriptorium-codec`, `cantrips` |
| [`src/style.rs`](src/style.rs) | The styles: a beat and its kit | none |
| [`src/shuffle.rs`](src/shuffle.rs) | Which sound comes next, and Undo | none |
| [`src/pattern.rs`](src/pattern.rs) | Steps, swing and meter, as a timeline | `procession`, `orrery-time` |
| [`src/engine.rs`](src/engine.rs) | The control side, the audio side and the ring between them | `procession`, `cantrips`, `runecraft-core`, `aethergate` |
| [`src/selftest.rs`](src/selftest.rs) | The headless checks | `aethergate` (offline), `blueprint-testkit` |
| [`src/main.rs`](src/main.rs) | The terminal, the real device, the WAV file | `aethergate-cpal`, `runecraft-rt`, `scriptorium-codec` |
| [`web/`](web/) | The web page | `aethergate-web`, `scriptorium-codec` |

### Three decisions worth copying

**The device owns the sample rate.** The engine is built inside `Process::prepare`, when the device has said what
it grants, and the control half comes back through a channel. Nothing guesses a rate before the device has
answered, and the synthesized sounds are made at the granted rate. The samples are at 48 kHz; on a
device with another rate the sampler resamples them as it plays.

**Only the sequencer says which frame a tick is.** The app never multiplies a tempo by a sample rate. When the
tempo changes mid-bar, the sequencer answers with the frame the change takes effect on, and everything after
follows from the tempo map.

**A change is asked for slightly ahead of the audio.** An edit is given to the sequencer with a frame three
blocks ahead. The sequencer takes back the events it had already sent for later frames and sends new ones. So an
edit is heard quickly, and the audio thread never has to be interrupted or locked.

## The self-test

`--self-test` builds the same engine, renders with no device and checks what came out. It prints one line per
check and exits 0 only if all pass. `cargo test` runs it too.

**Its role among the blueprints:** this one tests the join between a sequencer and a sampler while somebody changes the pattern, the
tempo and the sounds. What was already sent has to be taken back, and nothing may click. No other blueprint tests that.
**The deliberate break** is in the first scenario: one hit is moved by a single frame, and the null test has to notice.

| Scenario | What it proves |
| --- | --- |
| 4/4 straight | Four bars of the demo beat. Every hit is on the frame worked out from the tempo map, and the first bar's kicks are on frames worked out by hand. The audio equals a reference to 90 dB or better. |
| Sampled kits | The same four bars with each of the three kits made of samples, held to the same reference. |
| Shuffle while playing | 200 presses, one about every 40 ms, over a busy pattern. Every hit is on its frame with the sound that was chosen then, and 70 of the 99 hits were still ringing when their drum got another sound. The audio equals the reference, so none was cut, and nothing clicked. |
| Block sizes | The same four bars in blocks of 64, of 256 and of ragged sizes give the same samples and the same hits. |
| 3/4 and 6/8 with swing | 133.7 beats per minute, 62 % swing: nothing lands on a round number, and every hit is still exact. A bar of either is three quarter notes, to the frame, with a kick on each of its three beats, or two. |
| Pads and step light | A pad struck by hand sounds on the first frame of the next block. The step the engine names for a frame changes on exactly the frames the steps sound on, at a fast and a slow tempo. |
| Hi-hat choke | The closed hat fades the open hat to silence within 10 ms: a fade, not a cut. |
| Changes while playing | A tempo change mid-bar, then an edit of the steps. Hits before each change are untouched, hits after are exact, and the audio still equals the reference. |
| Limiter | Every pad at full level on one step would peak far above the ceiling. The output stays under it. |
| Allocations | Four bars of playing, with 64 changes of the kit, allocate nothing, on the audio side or the control side. |

The reference in these checks is made the simplest way there is: paste each sound into an empty buffer at its
frame, times its gain. The engine's output minus that reference is the *null test*. A hit one frame out, a wrong
gain or a click leaves a residual far above the limit.

The 4/4 scenarios also compare a fingerprint of the rendered audio with the one written down here, bit for bit. It is the
same on Windows 11 and Windows Server (x86_64), Ubuntu (x86_64) and macOS (Apple silicon), all with Rust 1.99.1.

| Kit | Fingerprint over 389568 frames |
| --- | --- |
| Synth | `af8f2daf325b861f` |
| Acoustic | `a9ed2f450c75c379` |
| Electronic | `b372f1dc8942f0ac` |
| Trap | `7024533567ce93a7` |

If this check fails on your machine, that is worth an issue, with your platform in it.

## Ideas

- A Shuffle for the pattern: other steps with the same sounds.

## Gaps

What this app needed and the published crates do not give yet. Each is a question for the crate's owner, not a
defect of this app.

| Gap | What the app does instead |
| --- | --- |
| `procession` has no swing or groove. | Swing is tick arithmetic in `pattern.rs`. |
| There is no ready-made "control thread" loop for `procession`: compile to the lookahead, push into a ring, pop into a player. Every app writes the same eighty lines. | `Control::pump` and `Audio::block` in `engine.rs`. |
| The `cantrips` sampler has choke groups but no velocity layers and no round-robin. | One sound per hit; velocity only changes the gain. Shuffle is a choice made by hand. |
| `aethergate` has no "the right host for this platform". An app names a backend crate. | `main.rs` names `aethergate-cpal`, which covers Windows, macOS and Linux. |
| `runecraft-rt` does not build for the browser, so the allocation guard cannot be installed there. | A native test calls the worklet's functions, in the worklet's order, under the guard. |
| `aethergate-web` has the Rust half of a worklet, but its `worklet.js` only plays blocks made elsewhere. Nothing published runs a `Process` inside the worklet: the exported functions, the module, the views of its memory. | `web/src/lib.rs`, and `worklet.js` in [`crates/blueprint-web/page`](../../crates/blueprint-web/page/). |
| `aethergate-web` has no clock for what is heard. Browsers answer this differently: WebKit leaves the output latency out of `getOutputTimestamp`, and Chrome says 0 at first and jumps by some milliseconds under load. | `clockReading` and `heardFrame` in [`crates/blueprint-web/page/sound.js`](../../crates/blueprint-web/page/sound.js). |
| `procession` cannot say which step or note sounds on a frame. `playhead_at` gives the first tick at or *after* a frame. At a slow tempo there are frames with no tick, so using it directly puts a light one frame early. | `Control::step_at` in `engine.rs`. |
| `procession` takes a new timeline by building it from `Vec`s, so in a worklet every edit allocates on the audio thread, between callbacks. | It is accepted, and said above. |
| There is no phone app yet: iOS and Android need their own entry points. | The web page works in a phone's browser. The library has no platform code, so an app can reuse it as it is. |
| Glyphwork is not published as a package, and it has no pads. | A compiled copy of its widgets in [`crates/blueprint-web`](../../crates/blueprint-web/page/glyphwork/). The pads are plain buttons. |
| The engine of this app always starts at the first step of the bar. [The box](../25-the-box/) would go on from the step it had reached. This one is ours to add: `procession` can seek. | The box begins the bar again. |
| `cantrips::math` uses each system's own maths library, so its results can differ in the last bit between platforms. | The kit uses its own arithmetic sine and decay. |

## License

MIT. See [LICENSE](../../LICENSE).
