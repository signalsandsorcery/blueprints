# Blueprint 37: tempo track

Draw the tempo over eight bars: points, with the tempo held or ramped between them. A bass line and a drum loop follow
it while you draw, and the drum loop keeps its pitch. Drop a loop of your own on the page. It is built only from
Signals & Sorcery crates. Three of them are built from a commit of their public repository, ahead of what is on
crates.io.

- **The notes are on the frame.** Each note begins on the very frame the tempo map gives its place in the bars: at a
  steady tempo, in the middle of a ramp, at a jump, and after the line was changed while it plays.
- **The drum loop is within 6 ms.** It is a recording, played slower or faster at the pitch it has. Each hit is heard
  within 6 ms of its place in the bars, and not on the frame. [The self-test](#the-self-test) measures both, and
  [Gaps](#gaps) says why the loop is not closer.
- **Changed while it plays.** A new tempo line is heard from the next moment on, from the same place in the bars.
- **A loop of your own:** a WAV or AIFF file of 1, 2, 4, 8, 16 or 32 beats.

## The formula

Musical time + a sequencer + a time-stretch + a synth kit + audio files + loudspeakers + **the app's own tempo line
and its way of keeping a recording in its place** = a tempo track. Every component is a Rust crate that you can use
in your own app.

| Component | It gives | What it does here | Where |
| --- | --- | --- | --- |
| [`orrery-time`](https://crates.io/crates/orrery-time) 0.4.1 ([source](https://github.com/signalsandsorcery/orrery-musical-time)) | Tempo and meter | Is the tempo map: it says on which frame a place in the bars falls, with tempos that hold, jump and ramp. | [`src/song.rs`](src/song.rs) |
| [`procession`](https://crates.io/crates/procession) 0.2.0 ([source](https://github.com/signalsandsorcery/procession-timeline-engine)) | A sequencer | Gives every note the frame it is due on, by the map, and says where in the bars the song is and how fast it moves. It keeps back a note that only goes on where Play begins, and ends the note that sounds when it stops: the engine has no line for either. | [`src/engine.rs`](src/engine.rs) |
| [`cantrips`](https://crates.io/crates/cantrips) 0.6.0 ([source](https://github.com/signalsandsorcery/cantrips-audio-dsp)) | Effects | The stretch, which plays the drum loop slower or faster at the pitch it has, and a limiter at the end. | [`src/engine.rs`](src/engine.rs) |
| [`cantrips-synth`](https://crates.io/crates/cantrips-synth) 0.1.0 ([source](https://github.com/signalsandsorcery/cantrips-audio-dsp)) | A synth kit | The voice of the bass line, and the filter and the noise of the built-in drums. | [`src/engine.rs`](src/engine.rs) |
| [`scriptorium-codec`](https://crates.io/crates/scriptorium-codec) 0.3.0 ([source](https://github.com/signalsandsorcery/scriptorium-audio-media)) | WAV and AIFF files | Reads a loop that is dropped in, and writes the page's file. | [`src/loops.rs`](src/loops.rs) |
| [`runecraft-core`](https://crates.io/crates/runecraft-core) 0.4.1 ([source](https://github.com/signalsandsorcery/runecraft-audio-core)) | Queues that never lock | Carry the notes, a new loop and the two levels from the control side to the audio side. | [`src/engine.rs`](src/engine.rs) |
| [`aethergate`](https://crates.io/crates/aethergate) 0.2.0 ([source](https://github.com/signalsandsorcery/aethergate-audio-platform)) | The audio callback | Is the one interface the engine is written for, with a device or without one. It never asks for more frames at once than it promised, and splits a larger call of the device: the engine makes its room once and checks no size. | [`src/engine.rs`](src/engine.rs) |
| [`aethergate-web`](https://crates.io/crates/aethergate-web) 0.2.0 ([source](https://github.com/signalsandsorcery/aethergate-audio-platform)) | Loudspeakers in a browser | Plays the engine in a web page, with the same promise about the size of a call. | [`web/src/lib.rs`](web/src/lib.rs) |
| [`runecraft-rt`](https://crates.io/crates/runecraft-rt) 0.4.1 ([source](https://github.com/signalsandsorcery/runecraft-audio-core)) | A guard for the audio thread | Counts for the self-test that the audio callback never asks for memory, and ends the program if the callback asks for any or frees any. | [`src/main.rs`](src/main.rs) |

The lane you draw in, the picture of the loop, the bar and beat, and the two sliders are
[Glyphwork](https://github.com/signalsandsorcery/glyphwork-audio-ui)'s, our component for audio controls. It is
JavaScript and no crate, so it has no row: [`crates/blueprint-web`](../../crates/blueprint-web/) keeps unchanged copies
of its built files.

### The app's own part

- **The tempo line as plain data,** what a line may be, and the bass line: [`src/song.rs`](src/song.rs).
- **How many beats a loop has,** and the built-in drums: [`src/loops.rs`](src/loops.rs).
- **Keeping a recording in its place:** `Rig::steer` in [`src/engine.rs`](src/engine.rs).

To build it step by step, read the [tutorial](TUTORIAL.md).

## Run it

The app is the web page. The terminal program runs the checks, and writes the song to a file. It opens no sound
device. From the folder [`next/`](../) (see the [root README](../../README.md) for what to install):

```sh
cargo run --release -p tempo-track -- --self-test                # the checks
cargo run --release -p tempo-track -- render song.wav            # the eight bars with the line it comes with
cargo run --release -p tempo-track -- render ramp.wav --line "0:76> 8:139 12:88 16:88> 24:132"
cargo run --release -p tempo-track -- render mine.wav --loop my-loop.wav --rounds 2
```

A file that is there already is left alone; `--replace` writes over it.

`--line` takes the points as `beat:tempo`, from beat 0 to beat 32 and from 70 to 140 beats a minute. `>` after a
tempo is a ramp to the next point. Without it the tempo holds and jumps at the next point. A command that cannot be
done says why and ends with the exit status 1.

## Run it in a browser

[`web/`](web/) is the page. Press in the lane to put a point in, drag it, press it twice to take it out. "Hold" and
"Ramp" say how the line goes on from the chosen point to the next. Drop a WAV or AIFF loop anywhere on the page.

**Save** gives the eight bars as a WAV file with 24 bits, with the notes and the drums as loud as they are set. It is the second
round, so the last note rings on in the first bar.

The tempo line stays in the page's address, so a reload brings it back, and a link shows it to somebody else. A loop of your own
is not in it: drop it again. **Undo** goes back up to 200 changes of the line.

```sh
cargo run --release -p tempo-track-web      # writes 37-tempo-track/web/dist/tempo-track.html
```

The result is one HTML file of about 630 KB with everything in it. Put it on any web host that serves `https`, or
double-click it. It loads nothing from anywhere and sends nothing. The build also writes `web/dist/test.html`, the
same page with one more button, which works the real controls and reports.

`cargo test --release -p tempo-track-web` calls the engine's functions in the order the page does, and counts that a
minute of playing over ramps and jumps asks for no memory.

| Browser | Checked |
| --- | --- |
| Chrome on macOS | Its own test page, 58 checks, at 1280 and at 390 pixels wide. It plays, and what comes out of the engine is measured. |
| WebKit on macOS (Playwright's build, not the Safari app) | The same 58 checks at both widths. |
| Firefox, Safari itself, Edge, a real phone | Not yet. If a browser refuses the sound, the page says so. |

## How it works

```text
 control                                      audio (the device's callback)
 ───────                                      ─────────────────────────────
 tempo line ──► tempo map ─┐                  ┌─ a note ───────────► voice ────┐
 notes, the loop's place ──┴► sequencer ─ queue ─►                             + ──► limiter ──► device
 a loop, two levels ───────────────────── queue ─► the loop's place ─► stretch ┘
```

**The tempo line** is a row of points: a place in the bars, a tempo, and whether the tempo holds from there or ramps
to the next point's. `orrery-time` makes a map of it. The map answers one question: on which frame does this place in
the bars fall? In a ramp the tempo moves evenly over time. Drawn over the bars it is therefore slightly bent: the
faster half of a ramp takes fewer seconds.

**The notes** lie on places in the bars. `procession`'s sequencer asks the map for the frame of each and sends the
note ahead with that frame. The audio side takes each note in on its frame, in the middle of a block if need be. So
the size of the audio blocks has no say in where a note begins.

**The drum loop** is a recording, and a recording cannot be moved note by note. The sequencer has a second lane for
it: the loop's place, a straight line from beat 0 to beat 32 with a point on every sixteenth. For each sixteenth the
sequencer says: "on this frame the song is at beat 9.25, and on that frame it will be at 9.5". From those two the
audio side knows where in the recording it should be on any frame, and how fast the recording has to go.

**The stretch** plays the recording at that speed and at its own pitch. It is `cantrips`' `Stretch`: it lays short
pieces of the recording over each other, closer together or further apart, and looks for the place where each fits
the one before. It takes a new speed in with its next piece, so it is never exactly where it should be. Every 64
frames the audio side looks how far it is off and adds a little to the speed or takes a little away, so that the
distance is made up in a tenth of a second.

**How many beats a loop has** is worked out from its length: of 1, 2, 4, 8, 16 and 32 beats, the one that puts the
loop's own tempo between 70 and 140 beats a minute. The tempo line stays between 70 and 140 too, so the loop never has
to go slower than half its speed or faster than twice, which is as far as the stretch goes.

**In a browser** the same module runs twice. On the page it checks each change of the line, works out the curve that
is drawn, and reads a file that is dropped in. On the audio thread it plays. The points are the page's own data. After
each change the page sends the whole line across as one row of numbers, and the engine takes it whole or refuses it
whole, with a sentence that says why. Thirty times a second the engine tells the page where the song is and the tempo
there. A loop is played frame for frame, so the page runs its sound at the sample rate of the file.

## The self-test

`--self-test` runs the whole engine with no device. It prints one line per check and exits 0 only if all pass.
`cargo test` runs it too.

**Its role among the blueprints:** this one tests sound under a tempo that moves. It reads off the rendered samples
on which frame each note and each drum hit began, and compares that with `orrery-time`'s map of a tempo line that has
ramps and jumps.

| Scenario | What it proves |
| --- | --- |
| The notes | Over a line with two ramps and three jumps, each of 36 short notes (the eight bars and the first bar again) begins on the frame the map gives its tick. One note lies on each beat, every second one a third of a beat and a tick later. The voice's first sample is nought, so the first sample that is not nought is the frame after: that is what is read. **The deliberate break:** notes that begin at the next edge of a block of 64 frames have to be noticed. Also: Play from the middle of a note does not begin that note again, and the end of a note does not end the one that took over from it. |
| The loop's pitch | The loop is a sine of 440 Hz. While the tempo goes from 76 to 139 and jumps to 88, every tenth of a second of it is within half a percent of 440 Hz (439.90 to 440.08 Hz), and it is as loud as it was. **The break:** played as a tape plays it, faster and higher, it is noticed. |
| The loop's place | The loop is a click on every sixteenth, recorded at 100, at 137 and at 71 beats a minute. Every click is heard within 6 ms of the frame the map gives its sixteenth (at most 4.25 ms), and the recording never has to jump to its place. **The break:** the loop at its own tempo is noticed. |
| A new line while it plays | Up to the change the notes are where the old line put them, from the change on where the new one puts them, counted from the same place in the bars. After the tempo doubled, the loop is at its place again a second later. |
| A loop from a file | A WAV file is read with its rate, its length, its beats and both channels. Given while it plays, it is heard from the frame it was due on. An engine at another sample rate refuses it in words. |
| Stop and play | A quarter of a second after Stop it is silent, also if Stop came in the middle of a long note. Play from the fifth bar begins on its frame, with the loop at that bar. A place outside the song is refused in words. |
| The levels | A level that is not a number is refused in words. A gain above 2 is 2, and one below nought is silence, to the bit. |
| Block sizes | Blocks of 1, 128, 1024 and of mixed sizes give the same sound as 256, to the bit. The engine was promised at most 256: `aethergate` splits the larger call. |
| As a device calls it | Blocks of 128 frames and a control side that is awake every 21 ms give the same sound, to the bit. |
| Allocations | 5.6 s of the notes and the loop, over a ramp and a jump, ask for no memory. Here the callback runs under `runecraft-rt`'s guard, which ends the program if the callback asks for memory or frees any: two loops are given one after the other, and the audio side frees neither. |
| Every system | The first two seconds are the numbers written in the test. |

Each scenario also checks that the sound is whole: no sample that is not a number, none above the limiter's ceiling.

## Gaps

What this app needed and does not have. The first part is for the crates' owners, the second is the app's own limits.

| Gap | What the app does instead |
| --- | --- |
| `cantrips`' stretch takes a speed, and not a place to be at on a given frame. A new speed is heard with its next piece, up to 35 ms later. | The engine steers: every 64 frames it compares where the recording is with where it should be, and corrects the speed. That holds the hits within 6 ms, not on the frame. |
| The stretch puts a hit a little after its place when it plays faster than the recording, and a little before when slower. In the self-test the clicks of a loop recorded at 71 beats a minute, played at 1.07 to 1.96 times its speed, are 4.0 ms late on the whole. Those of one recorded at 137, played at 0.55 to 1.01 times its speed, are 2.1 ms early, and those of one at 100 are 1.6 ms late. By its own count of where it is, it is in its place. | Nothing. It is inside the 6 ms, and it is told here. The stretch's own text allows 4 ms. |
| The stretch goes from half speed to twice. | The tempo line stays between 70 and 140, and a loop's beats are counted so that its own tempo lies there as well. When the engine's correction would go beyond, the stretch stays at its end and the loop catches up later. |
| The stretch plays one frame of a recording for one frame of the output. A recording at another sample rate would sound higher or lower. | The engine refuses a loop of another rate. The page starts its sound again at the rate of the file, and the terminal program renders at it. |
| `procession` plays a recording at the recording's own speed. | The loop is not on the timeline. The timeline has a lane that says where the loop should be, and the engine plays it. |
| No component finds the tempo of a recording, or its first beat. | The beats are counted from the length. A loop must begin on its first beat and end on its last, with no silence around it. |
| Glyphwork has no Play button. | The page's own button. |
| Glyphwork's curve lets every point move sideways. | The page puts the first point back at the beginning: the line begins with it. |
| Glyphwork's waveform is a control: a press seeks, and a drag marks a part. | The page shows the loop as a picture and marks it as one that takes no hand and no key. |
| `cantrips-synth` is not on crates.io, and `cantrips` and `orrery-time` are built from commits ahead of their releases. | The app is in `next/`, whose workspace names the commits. |

| Limit | Why |
| --- | --- |
| The song is eight bars of four beats and goes round. The line has at most 16 points, from 70 to 140 beats a minute. | Room is made once, before it plays. The range is what the stretch can follow with any loop. |
| On the page a tempo is a whole number, and a point lies on a 480th of a beat. The engine takes a thousandth of a beat a minute, and its tick is 56 times as fine. | Numbers that a person can read. |
| A loop has 1, 2, 4, 8, 16 or 32 beats. One in another meter, or with a tempo below 70 or from 140 up, is taken for something it is not: a loop at 160 is played as one at 80 with twice the beats, and that still fits the bars. One of three or six beats does not fit. | The beats are a guess from the length, and the page has no control to correct it. |
| A hit of the loop is up to 6 ms from its place. Beside a note of the bass line, which is on the frame, that can be heard as a flam by a careful ear. | See the first two gaps. Cutting the loop into its hits would put each on its frame, and was left out: it is another way to play a loop. |
| Far from its own tempo a drum loop changes: at twice or half the speed hits may sound double or blurred. | The stretch repeats or leaves out pieces of 35 ms. Nobody has judged it by ear here. |
| Play always begins at the first bar. The page has no way to begin elsewhere. | The engine can: the self-test plays from the fifth bar. A playhead to drag was left out. |
| A new tempo line and a new loop ask for memory on the browser's audio thread, between two callbacks. | The sequencer lives there. The callback itself asks for none: [`web/tests/allocations.rs`](web/tests/allocations.rs) counts. |
| A loop of another sample rate stops the page's sound. The next press of Play starts it at that rate. | A running sound has one rate. A browser may not offer every rate, and then the page says so. |
| The page shows the place and the tempo thirty times a second. | It is a reading, not the value of a sample. |
| The app switches on `cantrips`' `portable-math`, so that every system works out the same samples, and the self-test compares two seconds of them with numbers written in the test. Those numbers are from one Mac. | No other system has run it so far. |
| "As a device calls it" is the engine called the way a device does, not a device. | The checks ran with no loudspeaker, and the terminal program opens none. |
| What the engine costs as a native program was not measured. The stretch runs for every frame while the loop is heard. | The page's test renders 30 seconds as wasm and takes the time: 0.8 s in Chrome and 0.9 s in WebKit on an Apple M1 that was busy with other work, about 3 % of one core. |
| Nobody has heard it. The bass line, the built-in drums and the tempo line it comes with are our own numbers, new, and not yet judged by ear. | The checks measure frames and pitches. |
| The line is in the page's address and in no file. A reloaded page has the loop it came with. | Files of songs are another blueprint's subject. |

## Sources

- The stretch is `cantrips`' own, and nothing of it was written again here. Its module text names its method,
  waveform-similarity overlap-add, and the paper it is after.
- The rest is this app's own arithmetic: where a recording should be is beats times frames a beat, and the speed is
  corrected in proportion to the distance.

## License

MIT. See [LICENSE](../../LICENSE).
