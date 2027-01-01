# Blueprint 12: the music theory explorer

Press a chord, hear it, and see which chords it leads to and why. Then put some in a row and play them in a loop. It is
built only from Signals & Sorcery crates on crates.io.

- Twelve keys, five scales: major, minor, harmonic minor, Dorian, Mixolydian. Every note and chord has its right name, so
  A♭ minor and G♯ minor are not mixed up.
- The seven chords of the key, with three notes or four, and what each does: home, away or tension.
- From the chord you hear to each other one: how strongly it leads there, and the reason in words.
- Up to eight bars in a loop, each with a chord and a meter of its own: 4/4, 3/4, 5/4, 6/8 or 7/8.
- Everything can change while it plays. The chord that sounds goes on.
- Every note starts and ends on its exact output frame, at any block size.
- The audio callback never allocates. The app would stop if it did.

## The formula

Sequencer + musical time + sampler + audio callback + loudspeakers + lock-free queue + audio files + **the app's own
part** = music theory explorer. Every component is a Rust crate that you can use in your own app.

| Component | It gives | What it does here | Where |
| --- | --- | --- | --- |
| [`procession`](https://crates.io/crates/procession) 0.2.0 ([source](https://github.com/signalsandsorcery/procession-timeline-engine)) | Sequencer | Plays the bars in a loop. When you change one bar, the chord that sounds in another goes on. | [`src/engine.rs`](src/engine.rs) |
| [`orrery-time`](https://crates.io/crates/orrery-time) 0.4.1 ([source](https://github.com/signalsandsorcery/orrery-musical-time)) | Musical time | Says on which sample each beat falls when every bar has a meter of its own, 7/8 after 5/4. | [`src/song.rs`](src/song.rs) |
| [`cantrips`](https://crates.io/crates/cantrips) 0.6.0 ([source](https://github.com/signalsandsorcery/cantrips-audio-dsp)) | Sampler, limiter | Plays each tone, lets it fall away when its key is let go, and keeps the mix under −3 dBFS. | [`src/engine.rs`](src/engine.rs) |
| [`aethergate`](https://crates.io/crates/aethergate) 0.2.0 ([source](https://github.com/signalsandsorcery/aethergate-audio-platform)) | The audio callback | Is the one interface the engine is written for. It also runs the engine with no device, for WAV files and tests. | [`src/engine.rs`](src/engine.rs) |
| [`aethergate-cpal`](https://crates.io/crates/aethergate-cpal) 0.2.0 ([source](https://github.com/signalsandsorcery/aethergate-audio-platform)) | Loudspeakers on a computer | Plays the engine on Windows, macOS and Linux. | [`src/main.rs`](src/main.rs) |
| [`aethergate-web`](https://crates.io/crates/aethergate-web) 0.2.0 ([source](https://github.com/signalsandsorcery/aethergate-audio-platform)) | Loudspeakers in a browser | Plays the same engine in a web page. | [`web/src/lib.rs`](web/src/lib.rs) |
| [`runecraft-core`](https://crates.io/crates/runecraft-core) 0.4.1 ([source](https://github.com/signalsandsorcery/runecraft-audio-core)) | A queue with no lock | Carries the notes, and the chords you press, to the audio thread, which never waits. | [`src/engine.rs`](src/engine.rs) |
| [`runecraft-rt`](https://crates.io/crates/runecraft-rt) 0.4.1 ([source](https://github.com/signalsandsorcery/runecraft-audio-core)) | A guard for the audio thread | Stops the program if the audio callback ever asks for memory. | [`src/main.rs`](src/main.rs) |
| [`scriptorium-codec`](https://crates.io/crates/scriptorium-codec) 0.3.0 ([source](https://github.com/signalsandsorcery/scriptorium-audio-media)) | Audio files | Writes the progression to a WAV file, in the terminal and in the page. | [`src/main.rs`](src/main.rs) |

### The app's own part

- **The theory:** scales, chords, their names and what leads from one to the next. It is plain Rust with no audio in it:
  [`src/theory.rs`](src/theory.rs). A candidate for a crate of its own.
- **The bars:** which beats a chord is struck on in each meter: [`src/song.rs`](src/song.rs).
- **The tones:** an electric piano and a click from plain arithmetic, so there are no sound files:
  [`src/sound.rs`](src/sound.rs).
- **Which beat sounds on this frame**, for the light: `beat_at` in [`src/engine.rs`](src/engine.rs). A candidate for
  `procession`.
- **The loop that feeds the audio thread** from the sequencer: `pump` in [`src/engine.rs`](src/engine.rs). A candidate for
  `procession`.
- **Running an engine inside a browser's audio thread, and the clock of what is heard**:
  [`web/src/lib.rs`](web/src/lib.rs) and the shared page scripts. A candidate for `aethergate-web`.

More on these under [Gaps](README.md#gaps). To build it step by step, read the [tutorial](TUTORIAL.md).

## Run it

From the repository root (see the [root README](../../README.md) for what to install):

```sh
cargo run --release -p music-theory-explorer                         # the chords of C major and where each leads
cargo run --release -p music-theory-explorer -- --key Eb --scale minor --sevenths
cargo run --release -p music-theory-explorer -- --play               # and four of them in a loop
cargo run --release -p music-theory-explorer -- --play --scale dorian --bars 1:7/8,4:7/8,1:7/8,7:5/4 --tempo 150
cargo run --release -p music-theory-explorer -- --render chords.wav  # no audio device needed
cargo run --release -p music-theory-explorer -- --self-test          # no audio device needed
```

A file that is there already is left alone; `--replace` writes over it.

It prints, for each chord, the two it leads to most strongly:

```text
C major: C D E F G A B

...
5 V      G        Tension  G B D
    to C       Tension goes home. The root falls a fifth, the strongest step. B slides up to C. G stays.
```

It plays on Windows, macOS and Linux through the system's default output device.

## Run it in a browser

[`web/`](web/) is the same engine in a web page, and the best way to use it.

```sh
rustup target add wasm32-unknown-unknown        # once
cargo run --release -p music-theory-web         # writes web/dist/music-theory-explorer.html
```

The result is one HTML file of about 720 KB with everything in it. Put it on any web host that serves `https`, or double-click it.
It loads nothing from anywhere and sends nothing.

- Press a chord. The outlined ones are the best next chords, and the bar at the foot of each card says how strongly the
  chord leads there. Point at a card to read the reason before you press it.
- **Add** puts the chord you heard last at the end of the loop. Press a bar and then a chord to change that bar. Each bar
  has a menu for its meter.
- `1` to `7` play the chords, Space plays and stops. The piano's keys sound as well. On a phone they
  are as wide as a finger, and a strip above them moves along.
- **Undo** takes back the last change, up to 200 of them: a key, a scale, a bar, a meter, the tempo, an example. An example over
  bars of your own says so, and Undo brings yours back.
- The key and the bars are kept when the page is closed. The page's address holds them too, so **Copy link** shares them.
- **Save** gives the bars as a WAV file with 24 bits, with the chords and the click if they are on. It is the second round, so the
  last chord rings on into the first and the file goes round. The volume is not in it.

| Browser | Checked |
| --- | --- |
| Chrome 159 on macOS | All of `test.html`, and playing from a double-clicked file |
| WebKit 26 on macOS (Playwright's build, not the Safari app) | All of `test.html`, and playing from a double-clicked file |
| Firefox, Safari itself, Edge, a real phone | Not yet. If a browser refuses the sound, the page says so. |

### How the page works

The engine runs in an AudioWorklet, as in [blueprint 05](../05-all-platform-drum-machine/README.md#how-the-page-works),
with the same shared parts from [`crates/blueprint-web`](../../crates/blueprint-web/).

**The page knows no theory.** It starts the same WebAssembly module a second time, on its own thread, and asks it
about a key: `describe` gives a key's scale, its chords, and the move from each chord to each other as JSON. So there is one
theory, it is in Rust, and `cargo test` covers it.

**The sliders and the piano are [Glyphwork](https://github.com/signalsandsorcery/glyphwork-audio-ui)'s,** our component for
audio controls. A double press sets a slider back, and a screen reader speaks its value with the unit. Only the keys of the
scale carry a name, so that they are told apart without colours too, and a screen reader says "D flat 4, in the scale".

**The light follows the loudspeaker.** The beat, the chord card and the piano change when the sound is heard, not when it
is computed.

### The page's proof

`cargo test` runs the worklet's functions natively under the guarded allocator: no allocation in a minute of eight bars
in five meters. The build also writes `web/dist/test.html`, the same page with one more button. It works the real page and
measures what the worklet put out; the loudspeaker stays silent.

| Check | What it proves |
| --- | --- |
| Theory | The page shows the chords a book has for C major and C♯ harmonic minor, and after G it points to C and says why. |
| Exact beats | Bars in 4/4, 7/8, 5/4, 6/8 and 3/4 at 48 and 44.1 kHz. The output minus each click pasted at its frame, worked out in the test from tempo and meters alone, leaves nothing. One beat moved by one frame leaves 0.012, so the check can see it. |
| A file | The saved bars are the same samples as the second round that the worklet plays, they are as long as the bars, and the end goes on into the beginning. |
| Light and sound | In every picture drawn the light is on the beat that is heard. |
| Undo | Bars of one's own come back after an example, on the page and sample for sample in the sound. Scale, key, tempo, bars, meters, notes and examples are taken back one by one. |
| Links | A link gives the same song back, and a broken one is refused. |
| In another tab | A change made just before the page is hidden reaches the engine. |
| After a lock | If the browser stops the sound, the page shows it, and one press starts it again. |
| Speed | A minute of the fullest song takes about 0.5 % of one core in Chrome, on an Apple laptop. |

## How it works

```text
 control thread                                 audio thread (the device's callback)
 ──────────────                                 ───────────────────────────────────
 Song ──► Timeline ──► Sequencer ──── ring ──►  Player ──► sampler Pool ──► Limiter ──► device
 a chord pressed by hand ──────────── ring ──────────────►
```

1. **A note is a place on the line of fifths**, not a number from 0 to 11. Seven neighbours on that line are a scale, and
   the letters come out right by themselves. [`src/theory.rs`](src/theory.rs) builds chords by taking every other note.
2. **What leads where is a rule of thumb** with five parts: tension that goes home, a root that falls a fifth, tension
   that builds, notes that slide by a half step, notes that stay. The page shows the parts, not only the sum.
   **Home, away and tension go by the place in the scale alone:** 1, 3 and 6 are home, 2 and 4 are away, 5 and 7 are
   tension. In major that is the common teaching. In the other scales, and most of all in Dorian and Mixolydian, it is an
   opinion: many musicians would not call the major chord on 7 in Dorian tension. To disagree, change `function` in
   `theory.rs`; it is four lines.
3. **Bars become notes.** [`src/song.rs`](src/song.rs) makes a region for each bar. The root holds; the other notes are
   struck at the start of each group of beats, 2+2+3 in 7/8.
4. **The sequencer turns ticks into frames.** `procession` asks the tempo map (`orrery-time`), which knows every bar's
   meter, and sends each note's start and end stamped with its frame.
5. **The callback plays them.** A start begins a voice of the `cantrips` sampler, an end lets it fall away.

| File | What it holds | Crates |
| --- | --- | --- |
| [`src/theory.rs`](src/theory.rs) | Scales, chords, and why one leads to another | none |
| [`src/song.rs`](src/song.rs) | Bars and meters, as a timeline | `procession`, `orrery-time` |
| [`src/sound.rs`](src/sound.rs) | The tones and the clicks | none |
| [`src/engine.rs`](src/engine.rs) | The control side, the audio side and the rings between them | `procession`, `cantrips`, `runecraft-core`, `aethergate` |
| [`src/selftest.rs`](src/selftest.rs) | The headless checks | `aethergate` (offline), `blueprint-testkit` |
| [`src/main.rs`](src/main.rs) | The terminal, the real device, the WAV file | `aethergate-cpal`, `runecraft-rt`, `scriptorium-codec` |
| [`web/`](web/) | The web page | `aethergate-web` |

### A decision worth copying

**Each bar is a region with an id of its own, and its version is a number made from its notes.** The sequencer leaves a
region alone when nothing about it changed. So a change of the third bar cannot cut the chord that sounds in the first,
and the app has no code for that.

## The self-test

`--self-test` builds the same engine, renders with no device and checks what came out. It prints one line per check and
exits 0 only if all pass. `cargo test` runs it too.

**Its role among the blueprints:** this one tests the join between musical time and a loop whose bars have different meters, up to a
continuous piece from 7/8 into 5/4 and back to the start. No other blueprint tests that. **The deliberate break** is in
the first scenario: one note is moved by a single frame, and the null test has to notice.

| Scenario | What it proves |
| --- | --- |
| Four chords | C, G, Am, F. Every note starts and ends on the frame worked out from whole numbers, and the audio equals a reference to 90 dB or better. |
| Odd meters | 7/8, 5/4, 6/8, 3/4 and 4/4 in a row, in E♭ harmonic minor with four-note chords at 133 beats a minute: the same proof. |
| Block sizes | Blocks of 64, of 256 and of ragged sizes give the same samples. |
| Changes while playing | A bar changed two bars ahead leaves every sample before it as it was. A loop cut shorter than where it is starts again at once. After a stop it is silent within half a second. |
| Chords by hand | A press sounds on the first frame of the next block and lets go of the chord before it. |
| Beat light | The beat the engine names for a frame changes on exactly the frames the clicks sound on, at a fast and a slow tempo. |
| Allocations | 21 seconds of the fullest song, with chords pressed by hand, allocate nothing. |

The reference is a second sampler that knows nothing of sequencers: it is told each note's frames directly.

The first scenario also compares a fingerprint of the rendered audio with the one written down in
[`src/selftest.rs`](src/selftest.rs), bit for bit. It is the same on Windows (x86_64), Ubuntu (x86_64) and macOS (Apple
silicon). If this check fails on your machine, that is worth an issue, with your platform in it.

## Gaps

What this app needed and does not have. The first part is for the crates' owners, the second is the app's own limits.

| Gap | What the app does instead |
| --- | --- |
| No published crate knows notes by name, scales or chords. | `theory.rs`. |
| `procession` cannot say which beat or note sounds on a frame. `playhead_at` gives the first tick at or *after* a frame. | `Control::beat_at` in `engine.rs`. |
| There is no ready-made "control thread" loop for `procession`. Every app writes the same eighty lines. | `Control::pump` and `Audio::block` in `engine.rs`. |
| A meter in `orrery-time` has no groups of beats, so 7/8 cannot say that it is 2+2+3. | `METERS` in `song.rs`. |
| Shifting to a new length of the loop while it plays past the new end is left to the app. | `Control::apply` stops and starts it on one frame. |
| `aethergate-web` has no worklet that runs a `Process`, and no clock for what is heard. | [`crates/blueprint-web`](../../crates/blueprint-web/). |
| Glyphwork is not published as a package. | A compiled copy of its widgets in [`crates/blueprint-web`](../../crates/blueprint-web/page/glyphwork/). |

| Limit | Why |
| --- | --- |
| The tones are plain: a few overtones that die away, not a sampled piano. | They are exact, take no space and need no loading. The sampler would play recorded tones just as well. |
| Only the chords of the key: no borrowed chords, no change of key. | The seven come first. |
| One chord for each bar, one grouping for each meter. | The page stays small. |

## License

MIT. See [LICENSE](../../LICENSE).
