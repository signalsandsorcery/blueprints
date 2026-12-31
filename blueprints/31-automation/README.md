# Blueprint 31: automation

A loop plays, and four curves move it while it does: its level, a filter, its place between left and right, and an echo.
You draw a curve as points with lines between them, in a web page or as options in a terminal. It is built only from
Signals & Sorcery crates. Two of them have parts that are not on crates.io yet, so the build takes those from their public
repository.

- **Exact to the frame.** On the frame where a point lies, the value is the point's, to the bit. Between two points every
  frame has its own value. The size of the audio blocks changes nothing.
- **Steps, straight lines and bent lines,** drawn in musical time. The same curves fit at another tempo, and a tempo that
  changes in the middle of a line bends the line with it.
- **Changed while it plays.** A point that is moved under the playhead is heard at once and never as a click.
- **A hand on a knob** takes the parameter over. When it lets go, the value is where the curve has gone meanwhile.

## The formula

Sequencer + musical time + a synth kit + effects + loudspeakers + **the app's own curves and its way over a jump** =
automation. Every component is a Rust crate that you can use in your own app.

| Component | It gives | What it does here | Where |
| --- | --- | --- | --- |
| [`procession`](https://crates.io/crates/procession) 0.2.0 ([source](https://github.com/signalsandsorcery/procession-timeline-engine)) | A sequencer | Turns points and lines into "this value on this frame, and this line to that frame". Its own arithmetic gives the value of every frame. | [`src/curves.rs`](src/curves.rs) |
| [`orrery-time`](https://crates.io/crates/orrery-time) 0.4.1 ([source](https://github.com/signalsandsorcery/orrery-musical-time)) | Tempo and meter | Says on which frame a tick falls, also when the tempo changes. | [`src/curves.rs`](src/curves.rs) |
| [`cantrips-synth`](https://crates.io/crates/cantrips-synth) 0.1.0 ([source](https://github.com/signalsandsorcery/cantrips-audio-dsp)) | A synth kit | The voice of the loop, a filter whose cutoff may move at every sample, and the glide that takes a jump away. | [`src/sound.rs`](src/sound.rs) |
| [`cantrips`](https://crates.io/crates/cantrips) 0.6.0 ([source](https://github.com/signalsandsorcery/cantrips-audio-dsp)) | Effects | The gain of a level in dB, the pan, the echo, and a limiter at the end. | [`src/sound.rs`](src/sound.rs) |
| [`runecraft-core`](https://crates.io/crates/runecraft-core) 0.4.1 ([source](https://github.com/signalsandsorcery/runecraft-audio-core)) | Queues that never lock | Carry the curves and the hand from the control side to the audio side. | [`src/engine.rs`](src/engine.rs) |
| [`aethergate`](https://crates.io/crates/aethergate) 0.2.0 ([source](https://github.com/signalsandsorcery/aethergate-audio-platform)) | The audio callback | Is the one interface the engine is written for, with a device or without one. | [`src/engine.rs`](src/engine.rs) |
| [`aethergate-web`](https://crates.io/crates/aethergate-web) 0.2.0 ([source](https://github.com/signalsandsorcery/aethergate-audio-platform)) | Loudspeakers in a browser | Plays the same engine in a web page. | [`web/src/lib.rs`](web/src/lib.rs) |
| [`aethergate-cpal`](https://crates.io/crates/aethergate-cpal) 0.2.0 ([source](https://github.com/signalsandsorcery/aethergate-audio-platform)) | Loudspeakers on a computer | Plays it on Windows, macOS and Linux. | [`src/main.rs`](src/main.rs) |
| [`runecraft-rt`](https://crates.io/crates/runecraft-rt) 0.4.1 ([source](https://github.com/signalsandsorcery/runecraft-audio-core)) | A guard for the audio thread | Stops the program if the audio callback ever asks for memory. | [`src/main.rs`](src/main.rs) |
| [`scriptorium-codec`](https://crates.io/crates/scriptorium-codec) 0.3.0 ([source](https://github.com/signalsandsorcery/scriptorium-audio-media)) | WAV files | Writes the loop to a file, in the terminal and in the page. | [`src/main.rs`](src/main.rs) |

### The app's own part

- **The curves as plain data,** what a point may be, and the curves that it comes with: [`src/curves.rs`](src/curves.rs).
- **The notes of the loop** and the order of the four things that the curves move: [`src/sound.rs`](src/sound.rs).
- **The way over a jump, and the hand:** `Moving` in [`src/engine.rs`](src/engine.rs).

To build it step by step, read the [tutorial](TUTORIAL.md).

## Run it

From the folder [`next/`](../) (see the [root README](../../README.md) for what to install):

```sh
cargo run --release -p automation                                  # list the curves: every point, the value on each beat
cargo run --release -p automation -- --play                        # play the loop until Enter
cargo run --release -p automation -- --render loop.wav             # write two rounds to a WAV file
cargo run --release -p automation -- --tempo 97.3 --render slow.wav
cargo run --release -p automation -- --flat --point cutoff@0=200:bent --point cutoff@16=8000 --render sweep.wav
cargo run --release -p automation -- --hand cutoff@4..8=300 --render hand.wav
cargo run --release -p automation -- --self-test                   # no audio device needed
```

A file that is there already is left alone; `--replace` writes over it.

The loop has 16 beats: beat 0 is its beginning and beat 16 its end. `--point` takes a parameter, a beat, a value, and the
line that leads on to the next point: `step`, `straight` or `bent`. `--hand` holds a parameter from one beat to another.
`--help` lists the rest. A command that cannot be done says why and ends with the exit status 1: a value outside its
parameter's range, for one.

| Parameter | Unit | From | To | Lines |
| --- | --- | --- | --- | --- |
| `level` | dB | −60 | 6 | step, straight |
| `cutoff` | Hz | 40 | 16 000 | step, straight, bent |
| `pan` | | −1 (left) | 1 (right) | step, straight |
| `echo` | | 0 | 1 | step, straight |

## Run it in a browser

[`web/`](web/) is the page: four lanes, each with its curve and its knob. Press in a lane to set a point, drag it, press it
twice to take it out. A knob goes with its curve while it plays, and your hand on it comes first until you let go.

**Save** gives the four bars as a WAV file with 24 bits. It is the loop's second round, so the end and the beginning fit: an echo
of the last bar is heard in the first.

The curves and the tempo stay in the page's address, so a reload brings them back, and a link shows them to somebody else. With
many points the address would be too long for a link: then only this browser has them. An address that was cut off or comes from
a later version is refused in one line, and the page starts as usual. **Undo** goes back up to 200 changes, and the first step after a
reload goes back to the curves that the page comes with.

```sh
cargo run --release -p automation-web      # writes 31-automation/web/dist/automation.html
```

The result is one HTML file of about 480 KB with everything in it. Put it on any web host that serves `https`, or
double-click it. It loads nothing from anywhere and sends nothing. The build also writes `web/dist/test.html`, the same
page with one more button, which works the real controls and reports.

`cargo test --release -p automation-web` calls the engine's functions in the order the page does, and counts that a
minute of playing with a hand on each knob in turn asks for no memory.

| Browser | Checked |
| --- | --- |
| Chrome on macOS | Its own test page, 43 checks, at 1280 and at 390 pixels wide. It plays, and the level at the output is measured. |
| WebKit on macOS (Playwright's build, not the Safari app) | The same 43 checks at both widths. |
| Firefox, Safari itself, Edge, a real phone | Not yet. If a browser refuses the sound, the page says so. |

## How it works

```text
 control                                       audio (the device's callback)
 ───────                                       ─────────────────────────────
 points ──► timeline ──► sequencer ── queue ──► four values for every frame ──► the sound ──► limiter ──► device
 a hand on a knob ─────────────────── queue ──►

 the sound:  notes ─► voice ─► low-pass ─► × level ─► pan ─┬─────────► + ─► out
                                                           └─► × echo ─► echo ─┘
```

**A curve** is a lane of `procession` with one region as long as the loop. The sequencer turns it into events: "the cutoff
is 220 Hz on frame 96 000 and goes to 7 000 Hz by frame 480 000, with a bent line". The audio side keeps the last event of
each parameter and asks it for the value of every frame. A line is straight in musical time. Where the tempo changes, the
sequencer ends the line and begins another one, so each piece is straight in frames too.

**The level is drawn in dB.** A straight line in dB is the fade that sounds even from top to bottom. The engine makes the
gain from the dB value on every frame. If you drew the line in gain instead, the fade would seem to do nothing for most of
its time and then fall away at the end.

**A jump** would be a click: a step in the curve, the loop's end where the curve lands on another value, a point moved
under the playhead, a hand that takes over or lets go. The audio side sees how far the value jumped and keeps that as a
remainder, which goes to nothing in 5 ms. What the sound gets is the curve plus the remainder. On a line there is no
remainder, and the value is the curve's own. A glide to the curve would not do: it is always a little behind a line that
moves.

**A hand** goes round the sequencer, through a queue of its own, with the frame it begins on. The curve runs on
underneath, and when the hand lets go, the value is the curve's again. With no curve it is where the parameter rests.

**In a browser** the same module runs twice. On the page it checks each change of the curves and works out the lines
that are drawn, so the page has no formula of its own. On the audio thread it plays them. The points are the page's
own data, and so is Undo. After each change the page sends all curves across as one row of numbers: the tempo, then
for each parameter its points as tick, value and line. The engine takes such a row whole or refuses it whole, with a
sentence that says why. Thirty times a second it tells the page where the loop is and what each parameter is.

**The sound is notes, not a recording.** A recording has its length in frames and keeps it at any tempo. Notes are played
where the tempo puts them, so the curves and the sound stay together.

## The self-test

`--self-test` runs the whole engine with no device. It prints one line per check and exits 0 only if all pass. `cargo test`
runs it too.

**Its role among the blueprints:** this one tests movement on an exact place in time. The engine writes down the four
values of every frame, and the test works them out again from the points, with `orrery-time` for the frame of a tick and
plain arithmetic for the lines.

| Scenario | What it proves |
| --- | --- |
| The points | On the frame of each point the value is the point's, to the bit, in every round of the loop. Every frame between is the line, to a hundred-thousandth of the parameter's range. Cutoff, pan and echo of two rounds are the numbers written in the test. **The deliberate break:** a curve that is read once in 64 frames, as an engine does that moves its controls between blocks, has to be noticed. |
| Another tempo | The same at 97.3 beats a minute, and with two changes of tempo, one inside a straight line and one inside a bent one. |
| The null test | A second chain is called by hand, frame by frame, with the values from plain arithmetic and the notes where `orrery-time` puts them. The engine's sound equals it to −90 dB. Values that are read once in 64 frames are noticed. |
| The loop's end | Three curves land on another value where the loop begins again, and one has a step. Each jump goes to nothing in a straight line in 5 ms, and after that every value is the curve's again. A curve that jumps at once is noticed. |
| Before the first point | A curve need not begin at the loop's beginning: the first point's value holds before it, and the last one's to the end. A curve that rests until its first point is noticed. |
| A hand | It takes the cutoff, moves and lets go, each without a step. 5 ms after it lets go, the cutoff is where the curve has gone, to the bit, and the other three never differ by a bit. An echo with no curve is where the hand holds it, and where it rests again after, with no step. A hand at a value that is no number is refused, and one beyond the range holds the range's end. |
| Changed while it plays | A point is moved under the playhead, and a step is drawn in: no step in the values, the curve of before up to the change and the new one after it. At a new tempo the next points are on their new frames, to the bit. |
| Stop and play | It does not play from a place outside the loop. The curves stop with the song, each where it is, and the sound dies away. Play from the third bar takes every value to its curve without a step. |
| Block sizes | Blocks of 1, 64, 128 and of mixed sizes give the same sound as 256, to the bit, with a hand and a moved point in it. |
| As a device calls it | Blocks of 128 frames and a control side that is awake every 21 ms give the offline render, to the bit. |
| Allocations | 21 s of curves with 128 points each and a hand on every parameter ask for no memory. |

## Gaps

What this app needed and does not have. The first part is for the crates' owners, the second is the app's own limits.

| Gap | What the app does instead |
| --- | --- |
| `procession` has one bent line, the one that keeps a ratio. It cannot touch zero or cross it. | Only the cutoff has bent lines. The level does not need one, because it is drawn in dB. Pan and echo have straight lines and steps. |
| `procession` sends nothing while the song stands still. | A curve that is changed then is heard from Play on. Each value goes there in 5 ms. |
| When one curve is changed, `procession` says the value of every other curve again on that frame, worked out afresh. It differs from the running line in the last places: 2.5 millionths of the range in the self-test. | The engine takes it as a jump like any other. |
| `procession` plays a recording at the recording's own speed. | The loop is notes. |
| No crate knows a hand on a knob: take, hold, let go. | The engine's own, with a queue beside the sequencer. |
| `cantrips`' `Gain` and `Pan` glide to a target. Neither takes a value for each frame, and the pan's law is not a function of its own. | The level is multiplied in with `db_to_gain` on every frame. The pan is a `Pan` with a glide of 0 that is called with one frame at a time. |
| The kit's `Glide` goes to a target, so behind a moving line it lags. | The remainder after a jump: a `Glide` that goes from the jump to nothing, added to the curve. |
| Nothing writes down what a hand does as points. | Not built. A hand is heard and leaves no curve. |
| `cantrips-synth` and the newest `cantrips` are not on crates.io. | The app is in `next/` and names them by a commit. |

| Limit | Why |
| --- | --- |
| The loop is four bars of four beats, a curve holds 128 points and a song 8 tempos. | Room is made once, before it plays. |
| The page has one tempo for the loop, and its points lie on 480ths of a beat. The engine's own tick is 56 times as fine, and the terminal can change the tempo inside the loop. | The page's row of numbers has one tempo, and whole numbers that a person can read. |
| A change of curves asks for memory on the browser's audio thread, between two callbacks. | The sequencer lives there. The callback itself asks for none: [`web/tests/allocations.rs`](web/tests/allocations.rs) counts. |
| The page tells a knob's place thirty times a second, without the 5 ms over which a jump is spread. | It is where the knob belongs, not the value of a sample. |
| The bottom of the level, −60 dB, is a thousandth and not silence. | A straight line in dB has no end at silence. |
| The echo takes 375 ms at every tempo. | Its time is no parameter here. |
| A curve's own steps and a hand's moves are spread over 5 ms each. A knob that is turned fast is a row of such moves. | No click, and no more than that. |
| While the cutoff moves, the filter works out a sine and a cosine for every frame. The pan is called once for every frame. | Exact first. The cost was not measured. |
| Cutoff, pan and echo are whole-number and `+ − × ÷` arithmetic and must be the same numbers on every system. The gain of the level and the sound use the system's own maths and can differ in the last places from one system to another. | Only one Mac has run it so far. |
| "As a device calls it" is the engine called the way a device does, not a device. `--play` uses the same engine and was not run for this version. | The checks ran with no loudspeaker. |
| Nobody has heard it. The curves and the notes are our own numbers, new, and not yet judged by ear. | The checks measure values and samples. |
| The terminal sets the curves when it starts and cannot draw. The page draws and has Undo. The page's file is the sound; the curves are in its address and in no file. A hand on a knob is in neither. | Files of songs are another blueprint's subject. |

## License

MIT. See [LICENSE](../../LICENSE).
