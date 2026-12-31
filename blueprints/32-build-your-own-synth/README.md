# Blueprint 32: build your own synth

A classic synthesizer in a few hundred lines: an oscillator and noise, a filter, an envelope and an LFO, seventeen
controls, sixteen notes. **You write one voice, the kit makes it an instrument.** The voice is fifty lines in
[`src/voice.rs`](src/voice.rs). Change them and you have a synth of your own.

- Sine, triangle, saw and pulse, with clean high notes, and a mix on the way from one to the next.
- A filter with cutoff and resonance: low, band or high pass.
- An envelope that shapes each note and opens the filter. An LFO for vibrato and for the cutoff.
- Chords of up to sixteen notes. A 17th takes the oldest away with no click.
- Or one voice with glide, as on a solo synth.
- Every control glides to a new value in 20 ms, so a knob never zips or clicks.
- Every note and every turn of a knob starts on its exact output frame, at any block size.
- In a terminal, and the same engine [in a web page](#in-a-browser) with knobs, a keyboard and two drawings.
- A limiter is last: no sample leaves above -3 dBFS.
- The audio callback never allocates. The app would stop if it did.

It is in [`next/`](../README.md) because the synth kit is public but not yet on crates.io.

## The formula

Synth kit + audio callback + lock-free queue + loudspeakers + the browser + a guard + audio files + **the app's own
part** = a synthesizer. Every component is a Rust crate that you can use in your own app.

| Component | It gives | What it does here | Where |
| --- | --- | --- | --- |
| [`cantrips-synth`](https://crates.io/crates/cantrips-synth) 0.1.0 ([source](https://github.com/signalsandsorcery/cantrips-audio-dsp)) | A synth kit | Gives the voice its oscillator, noise, filter, envelope and LFO. Turns that one voice into sixteen: chords, stealing, exact frames, smooth controls, a limiter. | [`src/voice.rs`](src/voice.rs) |
| [`aethergate`](https://crates.io/crates/aethergate) 0.2.0 ([source](https://github.com/signalsandsorcery/aethergate-audio-platform)) | The audio callback | Is the one interface the engine is written for. It also runs the engine with no device, for WAV files and tests. | [`src/engine.rs`](src/engine.rs) |
| [`runecraft-core`](https://crates.io/crates/runecraft-core) 0.4.1 ([source](https://github.com/signalsandsorcery/runecraft-audio-core)) | A queue with no lock | Carries keys and knobs to the audio thread, which never waits. | [`src/engine.rs`](src/engine.rs) |
| [`aethergate-cpal`](https://crates.io/crates/aethergate-cpal) 0.2.0 ([source](https://github.com/signalsandsorcery/aethergate-audio-platform)) | Loudspeakers on a computer | Plays the engine on Windows, macOS and Linux. | [`src/main.rs`](src/main.rs) |
| [`aethergate-web`](https://crates.io/crates/aethergate-web) 0.2.0 ([source](https://github.com/signalsandsorcery/aethergate-audio-platform)) | Loudspeakers in a browser | Plays the same engine in a web page. | [`web/src/lib.rs`](web/src/lib.rs) |
| [`runecraft-rt`](https://crates.io/crates/runecraft-rt) 0.4.1 ([source](https://github.com/signalsandsorcery/runecraft-audio-core)) | A guard for the audio thread | Stops the program if the audio callback ever asks for memory. | [`src/main.rs`](src/main.rs) |
| [`scriptorium-codec`](https://crates.io/crates/scriptorium-codec) 0.3.0 ([source](https://github.com/signalsandsorcery/scriptorium-audio-media)) | Audio files | Writes what the synth plays to a WAV file, in the terminal and in the page. | [`src/main.rs`](src/main.rs) |

### The app's own part

- **The voice:** which parts of the kit one note is made of and how they are joined, and the table of controls:
  [`src/voice.rs`](src/voice.rs). This is the part that makes it this synth and not another.
- **Messages with a frame:** a key or a knob, and the output frame it is meant for:
  [`src/engine.rs`](src/engine.rs). The kit does each on its frame.
- **A tune:** four bars as a list of notes, [`src/tune.rs`](src/tune.rs). A real app has a sequencer here.
- **Two drawings:** the oscillator's wave and the filter's curve as numbers, [`src/picture.rs`](src/picture.rs).
- **The page:** the engine behind plain functions for a browser, [`web/src/lib.rs`](web/src/lib.rs), and the page that
  calls them, [`web/page/`](web/page/). The page builds its knobs from the engine's own table of controls.

More on these under [Gaps](README.md#gaps). To build it step by step, read the [tutorial](TUTORIAL.md).

## Run it

From the folder `next/` (see the [root README](../../README.md) for what to install):

```sh
cd next
cargo run --release -p build-your-own-synth                           # the controls, their ranges and ids
cargo run --release -p build-your-own-synth -- --play                 # four bars in a loop
cargo run --release -p build-your-own-synth -- --play --set shape=pulse --set cutoff=300 --set resonance=6
cargo run --release -p build-your-own-synth -- --render synth.wav     # no audio device needed
cargo run --release -p build-your-own-synth -- --self-test            # no audio device needed
```

A file that is there already is left alone; `--replace` writes over it.

While it plays, type a control's id and a value and press Enter: `cutoff 300`, `shape pulse`, `voices one`,
`glide 0.3`. An empty line stops it.

It plays on Windows, macOS and Linux through the system's default output device.

## In a browser

[`web/`](web/) is the same engine in a web page: a knob for every control, a keyboard for the mouse, for fingers and
for the computer's keys, the oscillator's wave and the filter's curve as drawings, and the tune.

```sh
rustup target add wasm32-unknown-unknown    # once
cd next
cargo run --release -p my-synth-web         # writes 32-build-your-own-synth/web/dist/my-synth.html
```

The result is one HTML file with everything in it. Put it on any web host that serves `https`, or double-click it.

**Save** gives the tune with your sound as a WAV file with 24 bits, once through and until its last note has died away. What you
play on the keys is not in it.

The sound stays in the page's address: a reload brings it back, and a link shows your synth to somebody else.
**Undo** goes back up to 200 changes, and after a reload to the sound that the page comes with.

The page has no table of controls and no arithmetic of its own. It starts the engine's module a second time and asks it:
which controls there are, which value a knob position means, and the numbers of both drawings. So the page cannot
disagree with the sound.

**The widgets are [Glyphwork](https://github.com/signalsandsorcery/glyphwork-audio-ui)'s:** a knob for every
control, piano keys that also play from the computer's letters, and a line view for each of the two drawings. The build
puts the widgets that the page names into it. A knob and a slider have the same call, so a page that wants sliders changes
one word in [`web/page/app.js`](web/page/app.js).

The build also writes `web/dist/test.html`, the same page with one more button. It works the real controls and
measures what the engine put out, with the loudspeaker silent:

| Check | What it proves |
| --- | --- |
| The controls | Every control of the engine's table is on the page, and a knob shows the value the engine gives its position. |
| The drawings | The wave drawn is the oscillator's: a sine at its top after a quarter of a cycle, a pulse at +1 or -1 but on its jumps. The curve drawn is the filter's: 3 dB down at its cutoff. |
| A key | It sounds under the ceiling, the cutoff knob is heard, the same keys give the same samples twice, and no key is silence. |
| A hundred moves of a knob | Sent before the engine's first block, as when a browser holds the sound back: the result is the same sample for sample as with the last move alone. |
| Dim knobs | Pulse width, glide and the LFO's speed are drawn dim while the other settings leave them without work. Dim, they change no sample from one end to the other. Bright, they do. |
| The tune | Under the ceiling by itself, and each of its steps is told to the page on its exact frame. |
| Save | The file is the tune as the audio thread plays it, sample for sample, once through and until its last note has died away. One frame late would be noticed. |
| The address | It has every knob to the bit, and it alone is enough for another browser. An address that is damaged, or from a later version, is refused in one line, and the page starts as usual. |
| The keys | A letter of the computer's keyboard holds a key down, and the engine refuses nothing. |
| Speed | Sixteen voices with notes taken away all the time: 20 seconds in about 0.6 s in Chrome and 1.1 s in WebKit on an Apple M1 that was busy with other work. |
| After a lock | When the browser stops the sound, the page shows it, and one press starts it again. |

All of them pass in Chrome 159 and in WebKit 26 on macOS, at 1000 and at 390 pixels wide.

## The controls

| Id | What it does | Range | At the start |
| --- | --- | --- | --- |
| `shape` | The oscillator's wave. Between two it is a mix. | sine, triangle, saw, pulse | saw |
| `width` | How much of a pulse's cycle is high. | 0.05 to 0.95 | 0.5 |
| `noise` | Noise added to the oscillator. | 0 to 1 | 0 |
| `cutoff` | Where the filter begins to take away. | 20 to 20 000 Hz | 900 Hz |
| `resonance` | How much the filter lifts what is at the cutoff. | 0.5 to 20 | 2 |
| `kind` | What the filter lets through. | low, band, high | low |
| `sweep` | How far the envelope opens the filter. | 0 to 72 semitones | 30 |
| `attack` | The time a note takes to its full level. | 0.001 to 5 s | 0.004 s |
| `decay` | The time it takes to fall 60 dB towards the sustain level. | 0.005 to 5 s | 0.35 s |
| `sustain` | The level while the key is held. | 0 to 1 | 0.45 |
| `release` | The time it takes to fall 60 dB when the key is up. | 0.005 to 5 s | 0.25 s |
| `lfo` | The speed of the slow wave. | 0.1 to 20 Hz | 5.5 Hz |
| `vibrato` | How far the slow wave bends the pitch. | 0 to 1 semitone | 0 |
| `wobble` | How far the slow wave moves the cutoff. | 0 to 24 semitones | 0 |
| `voices` | Chords, or one voice with glide. | many, one | many |
| `glide` | With one voice: the time the pitch takes from key to key. | 0 to 1 s | 0.08 s |
| `volume` | The level of every note. | 0 to 1 | 0.3 |

## How it works

```text
 control thread                              audio thread (the device's callback)
 ──────────────                              ───────────────────────────────────
 a key, a knob ──► Message ─── ring ───►  Instrument<MyVoice> ──► device
                                           sixteen voices, stealing, smoothing, limiter
```

1. **One voice** is five parts of the kit and three lines that join them: oscillator and noise go through the filter,
   and the envelope sets the level. The envelope and the LFO also move the cutoff, and the LFO bends the pitch.
2. **The kit's frame** makes thirty-two of that voice when the engine is built: sixteen to sound and sixteen so that a
   note which is taken away can fade while the next one already sounds. It hands each voice the present value of every
   control at every sample.
3. **The control side** turns a key or a knob into a message with an output frame, and puts it in a queue that has no
   lock.
4. **The callback** takes the messages at the start of each block. A note or a knob goes to the frame with the number
   of frames it is ahead, and happens exactly there. Then the frame renders the block and limits it.

| File | What it holds | Crates |
| --- | --- | --- |
| [`src/voice.rs`](src/voice.rs) | One voice, and the table of controls | `cantrips-synth` |
| [`src/engine.rs`](src/engine.rs) | The control side, the audio side and the queue between them | `cantrips-synth`, `runecraft-core`, `aethergate` |
| [`src/tune.rs`](src/tune.rs) | Four bars to play | none |
| [`src/picture.rs`](src/picture.rs) | The wave and the filter's curve, for a drawing | `cantrips-synth` |
| [`src/selftest.rs`](src/selftest.rs) | The headless checks | `aethergate` (offline), `blueprint-testkit` |
| [`src/main.rs`](src/main.rs) | The terminal, the real device, the WAV file | `aethergate-cpal`, `runecraft-rt`, `scriptorium-codec` |
| [`web/src/lib.rs`](web/src/lib.rs) | The engine as functions a page can call, and the tune going round | `aethergate-web`, `scriptorium-codec` |
| [`web/page/`](web/page/) | The page: knobs, keyboard, drawings | none |

### A decision worth copying

**The voice knows nothing of other voices, of blocks, of knobs that jump or of the ceiling.** It gets one note and the
controls' values for one sample, and gives one sample back. Everything that is hard about an instrument and the same in
every instrument is in the kit's frame, so a new synth is a new `tick`.

## The self-test

`--self-test` builds the same engine, renders with no device and checks what came out. It prints one line per check and
exits 0 only if all pass. `cargo test` runs it too.

**Its role among the blueprints:** this one tests the join between the synth kit and an audio callback. Keys and knobs get
a frame, go through a queue with no lock, and have to sound on that frame, natively and inside a browser's audio thread. No
other blueprint tests the kit.
**The deliberate break** is in the second scenario: the knob is turned one frame late, and the null test has to notice.

| Scenario | What it proves |
| --- | --- |
| Three notes | Three notes at three frames give, sample for sample, the sum of three bare voices that the test starts and adds up by hand. So each note starts and ends on its frame, and the frame and the limiter add nothing to a sound under the ceiling. The same sum moved by one frame is seen as different. |
| A knob on the beat | A note is held and the cutoff is turned exactly on the second beat. The result equals one bare voice whose cutoff the test moves by hand from that frame on, to -100 dB. The same moved by one frame is seen as different. |
| Block sizes | The tune with three knobs turned on the way: blocks of 64, of 256 and of ragged sizes give the same samples. |
| The 17th note | Sixteen notes are held and one more comes. Sixteen sound afterwards, and no step is larger than the sound's own. |
| A knob that jumps | The cutoff goes from 150 Hz to 15 kHz at once. Nothing differs before that frame, and after it the sound parts from the unchanged one gradually. |
| One voice | With three keys down one note sounds, and none when all are up. |
| The ceiling | Sixteen notes at full level with the resonance at its highest stay under -3 dBFS, and reach it. Everything off at once is silence 5 ms later. |
| The tune | Nothing refused, no bad number, a peak under the ceiling without the limiter's help, and silence a second after the last key went up. |
| Allocations | 21 seconds with a new note in every block, knobs turned and the voice count changed allocate nothing. |

The kit has its own tests for what a single app cannot show: false tones by number, the filter's curve against theory,
the envelope's times, and that a second key with one voice glides and does not start the note again.

## Gaps

What this app needed and does not have. The first part is for the crates' owners, the second is the app's own limits.

| Gap | What the app does instead |
| --- | --- |
| `cantrips-synth` is not on crates.io. | The app is in `next/` and names it by a commit. |
| Glyphwork is not published as a package. | [`crates/blueprint-web`](../../crates/blueprint-web/) keeps unchanged copies of its built files, with the commit they are from, and a test of their hashes. |
| The voice count and the glide time are settings of the kit's frame, not controls of its table. | `Audio::block` reads the two controls at the start of each block and tells the frame. |
| The kit's `Instrument` does not say how far its limiter turned the sound down. | The app shows no such figure. |
| There is no ready-made way to hand a block to a device with one channel or with more than two. | Ten lines at the end of `Audio::block`, the same as in other blueprints. A candidate for `aethergate`. |
| No published crate takes notes from a MIDI keyboard. | The terminal plays a tune and takes knobs as typed lines. |

| Limit | Why |
| --- | --- |
| Nobody has judged the sound by ear yet. The controls' ranges and starting values are first guesses. | Every proof here is a measurement of numbers. |
| At most 256 notes and knob turns can wait in the instrument, and 1024 messages on the way to it. One more is refused and counted. | A tune that turns a knob two hundred times a second must be sent as it plays, a tenth of a second ahead, and not all at once. The demo's 96 messages fit. |
| A key played by hand sounds for 20 ms at the least, also when it is let go sooner. Notes with frames of their own, as the tune's, keep their exact lengths. | A press and its release can reach the engine in the same block, from a page that was busy for a moment, and a note with no length makes no sound. |
| One oscillator, and one envelope for both the level and the filter. | It is the smallest synth that has every classic part. A second oscillator is four lines in `voice.rs`. |
| The same sound left and right, and no effects. | A chorus or a delay belongs after the instrument, and `cantrips` has no chorus. |
| The LFO starts again with each note that begins from silence. | So the notes of a chord sway together without a shared LFO. |
| The page was checked in Chrome and in WebKit on a Mac only: not in Firefox, not on Windows or Linux, and not on a real phone, where only the layout at 390 pixels was looked at. | Those were the browsers at hand. |
| Nobody has heard the page: the checks ran with the loudspeaker silent. | They measure samples. |
| A sound is kept in the page's address and in the browser, and not in a file. The terminal cannot read it. | A file of sounds needs a format, and this app has none. |
| What one voice costs has not been measured on a quiet machine. | It is planned. |

## License

MIT. See [LICENSE](../../LICENSE).
