# Blueprint 33: play it in

A beat of four bars goes round. You play keys over it, and when the four bars come round they play what you played, as
you played it. Then one knob, Tighten, moves every note towards the nearest line: at 0 % it is your hand, at 100 % it is
on the line. It is built only from Signals & Sorcery crates. Two of them, Aethergate and Orrery, have parts that are not
in a release yet, so this blueprint takes them from their public repositories.

- **A note lies where you heard it.** A key press reaches the app some milliseconds after it happened, and you pressed
  to what you heard, which left the loudspeaker later than the app made it. The note is put on the tick that was heard
  at the moment of the press, however late the press arrives and however the device cuts the time into calls.
- **What you played is kept.** Tighten never writes over it. Turn the knob back and your hand is there again, to the
  tick.
- **A key held over the end of the four bars is one note.** It is struck once and sounds through.
- **No key hangs,** also when the notes are moved while they sound.

It has two forms. The web page is the one to play: with the letters of your computer, with a finger or a mouse on
drawn keys, or with a MIDI keyboard if your browser gives you one. The terminal app takes key strokes with their times
from a text file and opens no device. Both are the same engine.

## The formula

Which frame was heard at a moment + a sequencer + musical time with lines + a synth kit + held keys + queues that never lock + MIDI
files + a browser's audio thread + **the app's own rules for whole notes** = play it in. Every component is a Rust crate that you can use in your
own app.

| Component | It gives | What it does here | Where |
| --- | --- | --- | --- |
| [`aethergate`](https://github.com/signalsandsorcery/aethergate-audio-platform/tree/bb4c5d5aa66c65e90a5470eccee3b5b691cfb02e/crates/aethergate) at `bb4c5d5` | The audio callback, and which frame was heard at a moment | Is the interface the engine is written for. Its `align::heard_at` says which frame left the loudspeaker as a key went down. | [`src/hand.rs`](src/hand.rs) |
| [`orrery-time`](https://github.com/signalsandsorcery/orrery-musical-time/tree/8f1e3c6bc7352d15419ccaefa1fafea9d39708bd/crates/orrery-time) at `8f1e3c6` | Tempo, meter and lines | Says which tick a frame is, where the nearest line to a tick is, and the place a part of the way to it. | [`src/phrase.rs`](src/phrase.rs) |
| [`procession`](https://crates.io/crates/procession) 0.1.0 ([source](https://github.com/signalsandsorcery/procession-timeline-engine)) | A sequencer | Plays the round: every note and every click on its exact frame, also while the notes are changed. | [`src/engine.rs`](src/engine.rs) |
| [`cantrips-synth`](https://github.com/signalsandsorcery/cantrips-audio-dsp/tree/7b56e3a5dd43ae0b6cbf5ff5623dccac33933b03/crates/cantrips-synth) at `7b56e3a` | A synth kit | Makes an instrument of one voice, with notes on exact frames. | [`src/sound.rs`](src/sound.rs) |
| [`cantrips`](https://github.com/signalsandsorcery/cantrips-audio-dsp/tree/7b56e3a5dd43ae0b6cbf5ff5623dccac33933b03/crates/cantrips) at `7b56e3a` | Held keys | Keeps a tap that is over before the next block sounding for 20 ms, and says which note ends when its key comes again. | [`src/engine.rs`](src/engine.rs) |
| [`runecraft-core`](https://crates.io/crates/runecraft-core) 0.4.1 ([source](https://github.com/signalsandsorcery/runecraft-audio-core)) | Queues that never lock | Carry the notes and the key presses to the audio side, and the times of its calls back. | [`src/engine.rs`](src/engine.rs) |
| [`scriptorium-midi`](https://github.com/signalsandsorcery/scriptorium-audio-media/tree/f2d5139b9c338bce6f1a287b4546b2123a31b673/crates/scriptorium-midi) at `f2d5139` | MIDI files | Writes the notes that sound as a file. | [`src/midi.rs`](src/midi.rs) |
| [`scriptorium-codec`](https://crates.io/crates/scriptorium-codec) 0.1.0 ([source](https://github.com/signalsandsorcery/scriptorium-audio-media)) | WAV files | Writes two rounds as sound. | [`src/main.rs`](src/main.rs) |
| [`runecraft-rt`](https://crates.io/crates/runecraft-rt) 0.4.1 ([source](https://github.com/signalsandsorcery/runecraft-audio-core)) | A guard for the audio thread | Stops the program if the audio callback ever asks for memory. | [`src/main.rs`](src/main.rs) |
| [`aethergate-web`](https://github.com/signalsandsorcery/aethergate-audio-platform/tree/bb4c5d5aa66c65e90a5470eccee3b5b691cfb02e/crates/aethergate-web) at `bb4c5d5` | Loudspeakers in a browser | Runs the same engine in a web page, on the browser's audio thread. | [`web/src/lib.rs`](web/src/lib.rs) |

### The app's own part

- **The rules for whole notes:** what becomes of a note's end when its beginning is moved, and what happens when two
  notes of one key land on each other. Plain arithmetic with its own tests, in [`src/rules.rs`](src/rules.rs). It
  uses no component, so that it can move to one as it is.
- **The phrase:** the played notes, Tighten as a view of them, and Undo: [`src/phrase.rs`](src/phrase.rs).
- **Tap along:** what eight taps on the beat say about how late your keys are: [`src/along.rs`](src/along.rs).
- **The instrument's voice:** a saw wave, a filter and an envelope, in [`src/sound.rs`](src/sound.rs). The beat is
  the same instrument, played high and short. The sound is new and has not been judged by ear.

To build it step by step, read the [tutorial](TUTORIAL.md).

## Run it

From the folder [`next/`](../):

```sh
cargo run --release -p play-it-in -- --self-test
cargo run --release -p play-it-in -- --keys strokes.txt
cargo run --release -p play-it-in -- --keys strokes.txt --tighten 100 --save phrase.mid --wav phrase.wav
cargo run --release -p play-it-in -- --help
```

A file that is there already is left alone; `--replace` writes over it.

`strokes.txt` holds one stroke a line: the second the key went down, the second it came up, the key (60 is middle C),
and how hard it was struck if you like. The seconds count from the moment the first click is heard. At 100 beats a
minute a beat is 0.6 s:

```text
# a little late on the one, a little early on the two, and a little before the end
0.03 0.5 60
0.58 1.1 64 80
9.55 10.0 72
```

The app says where each stroke lies and where it sounds, as bar, beat and hundredths of a beat:

```text
key  played   sounds   beats long
 60  1.1.05  1.1.00  0.78
 64  1.1.96  1.2.00  0.87
 72  4.4.91  1.1.00  0.75
```

The last one was played a little before the end of the four bars. It is meant for the one, and at 100 % it lies there.

`--lines` chooses the lines: `4`, `8`, `16` or `32`, and `8t` or `16t` for triplets. `--swing 66.7` moves the second of
every two lines later. `--ends end` lets a moved note keep its end, so that it gets longer or shorter. `--wait`
is how long the made-up device takes from a call to the loudspeaker: the notes are the same for every wait.
`--offset` is for what a real device does not say: if your notes lie 12 ms late, `--offset 12`.

The terminal app opens no device. The MIDI file opens in the [piano roll](../26-piano-roll/) and in any other program
that reads one.

## Run it in a browser

```sh
rustup target add wasm32-unknown-unknown   # once
cargo run --release -p play-it-in-web      # writes 33-play-it-in/web/dist/play-it-in.html
```

The result is one HTML file of about 530 KB with everything in it. Put it on any web host, or double-click it. It
loads nothing from anywhere and sends nothing.

Press **Play**: four bars go round with a click on every beat. Play over them: the letters `A W S E D …` are piano
keys, `Z` and `X` move them an octave, and the drawn keys take a mouse or several fingers. When you let a key go, its
note is in the four bars, and when they come round you hear it. The drawing shows each note where it sounds, and a
thin mark where you played it.

**Tighten** moves every note towards the nearest line, from 0 % to 100 %. You choose the lines: quarters to 32nds, or
triplets, with swing if you like. A moved note keeps its length, or its end. Strokes that land on each other sound
as one. **Undo** and **Redo** take every step back and forth: a note, a turn of a knob, Clear. **Save MIDI** writes the
notes that sound as a MIDI file. The tempo can be chosen while there are no notes, because notes are played to a tempo.

**If your notes lie late.** A browser says which frame is at the loudspeaker at a time, and the page goes by that. It
does not know how long your keyboard took to report a key, and some headphones wait longer than the browser knows.
Press **Tap along** and play any key on eight beats. The page takes the middle one of the eight as the answer and
takes every key that much earlier from then on. The slider beside it shows the number, and you can set it by hand.

**MIDI keyboard** is shown where the browser can give one. The page asks for it only when you press that button, and
the browser asks you. It plays the same keys. No real MIDI keyboard has been tried with it.

On a phone the keys stay at the bottom of the screen and the rest of the page moves under them. A strip above the
keys moves them along.

The build also writes `web/dist/test.html`, the same page with one more button, which works the real controls and
reports. Its keys are key events made by the script, and its MIDI keyboard is made up. Before its first script the
test page puts stand-ins in the place of the browser's microphone and MIDI, so no device is opened, also not by a
mistake.

| Browser | Checked |
| --- | --- |
| Chrome 159 on macOS | All of `test.html`, 1280 and 390 wide |
| WebKit 26 on macOS (Playwright's build, not the Safari app) | All of `test.html`, 1280 and 390 wide |

`cargo test --release -p play-it-in-web` calls the engine's functions in the order the page does, with a made-up
clock: a key lies on its tick, sounds on that frame when the four bars come round, and on the line's frame after
Tighten; tap along finds a wait of 25 ms that nobody reported; the callback asks for no memory; and the playhead
goes out when Stop and another change reach the engine between the same two calls.

## How it works

```text
 control                                              audio (the device's callback)
 ───────                                              ─────────────────────────────
 the notes, the beat ──► Timeline ──► Sequencer ─ ring ─►  Player ──► Instrument ──► device
 a key goes down, with its time ───────────────── ring ─────────────►
 which frame was heard then? ◄──── the calls ──── ring ──── each call: its first frame and its time
```

**A hand against the clock.** A key sounds at once, from the next call on. Where its note lies is another question.
The press brings the moment it happened, on the same clock as the device's calls. Each call says "the block that
begins with this frame was asked for at this moment", and the device says how many frames lie between a call and the
loudspeaker. From the two, Aethergate's `heard_at` works out the frame that was heard at the moment of the press.
The sequencer says which tick it played on that frame. That tick is where the note begins. The press may be given on
late, and several at once: its own time decides, not the time it arrives.

**The length** is the frames between the two frames heard, as ticks of the tempo: at least a 128th note, at most the
four bars.

**What a device does not say** is made good by ear: `--offset`, in milliseconds.

**In a browser** the callback has no clock to read, and it does not need one. The browser says which frame is at the
loudspeaker at a time of the page's clock (`AudioContext.getOutputTimestamp()`), and a key's event carries its time
on the same clock. The page hands such a pair to the engine ten times a second and with every key. Aethergate's
`heard_at` takes them in the place of the calls, and adds no wait of a device: the pair is the answer already. The
light of the page reads the same clock, so a note lies where the playhead was when you pressed.

**Tap along** asks the engine how far after the nearest beat each of eight taps was heard. The middle one is the
offset. If the middle half of them lies more than 60 ms apart, they say nothing and you are asked again. It measures
you and the machine together: a person who taps along to a click is typically some tens of milliseconds early, so the
number is where you mean your notes, not the machine's wait alone.

**Tighten is a view.** The played notes are kept in the order of playing. The notes that sound are worked out from
them every time anew: Orrery finds the nearest line to each beginning and the place the chosen part of the way to
it, in whole ticks. A place half a tick from two is the one nearer to the line. A note that was played a little before
the end of the four bars is nearest to the one, and goes there.

**The rules for whole notes.** A moved note keeps its length, or it keeps its end and gets longer or shorter. A key
sounds once at a time: a note ends where the next one of its key begins. Notes of one key that land on each other,
or begin less than a 128th note apart, are one note. It is as loud as the loudest of them and ends with the last. You
lose nothing by that: turn Tighten back and both are there.

**Over the end of the four bars.** The sequencer ends every note where the four bars end. So a note that goes on over
the end is two parts for it: up to the end, and its rest from the beginning. On the audio side the second part takes
over from the first on the same frame, and the tone sounds through. A rest alone is silent: when you start from the
beginning, such a note is first heard where it begins.

**Changes while it plays** are asked for a little ahead of the audio. A note that sounds and was not changed sounds
on. One that was moved ends on that frame.

## The self-test

`--self-test` plays with a made-up hand against a made-up clock, with no device. It prints one line per check and
exits 0 only if all pass. `cargo test` runs it too.

**Its role among the blueprints:** this one tests where a played note lies. The made-up player hears a click and
presses a known number of frames after it. The note must lie that far after the click's tick.

| Scenario | What it proves |
| --- | --- |
| A hand against the clock | Sixteen strokes in a round, each a known number of frames after a click was heard. Each is given to the engine up to 30 ms late, and every third together with its release. Every note lies within one frame of where it was heard, and its length is right within one frame. With calls of 1, 64, 128, 480 and 2,048 frames, at 61, 97, 120 and 240 beats a minute, and with every fifth call 0.7 ms late. |
| The round and Tighten | When the four bars come round, every note begins as many frames after its click as the hand was, once a round. With Tighten all of the way every note begins on the frame of its line. Tighten turned back while a note sounds: the note that is moved ends on that frame, and in the next round it is where it was played. After Stop every note that began has ended, and the output is silent. |
| The round's end | A key held over the end is one note. In the round it is struck once and nothing of it begins or ends at the end. Stop while it sounds before the end: it ends on that frame. Played from the beginning, its rest is silent until its beginning was played. A press ten frames before the end was heard lies at the end, one ten frames after it at the beginning. A key held for longer than the four bars is a note as long as they are. |
| By ear | A made-up device that does not say 12 ms of its wait: every note lies 12 ms late. With an offset of 12 ms every note lies where it was heard. |
| Told by the platform | A made-up device that hides 12 ms, and a platform that says which frame is at the loudspeaker ten times a second, every third time 2 ms old: every note lies where it was heard, with no offset. The beat that is played on a frame, and the tick of a key while it is down, are right for a page to draw. |
| Any call size | The same notes sound the same with calls of 1, 64, 1,000 and 2,048 frames as with 128, bit for bit. |
| Stopped and refused | While the four bars do not go, a key sounds and nothing is written. A tap whose press and release arrive together sounds for 20 ms. A key that is still down at Stop is not written, also if the four bars go again before it comes up. Twelve things that cannot be are refused, the notes in the app's own words, and the tempo is as it was. With more presses than can wait, the rest is refused and no key that sounded hangs. |
| No memory | Eight strokes over four seconds while the four bars go: nothing asks for memory, in the callback or outside it. |

The unit tests prove the rules for whole notes and the phrase by hand: what is not moved stays, the two rules for an
end, the end of the four bars as their beginning, two notes on each other, a note cut by the next of its key, Tighten
at 50 % in whole ticks, triplets and swing, Undo to the tick, and what eight taps say.

Not tested: a real device, a real hand, a real MIDI keyboard, a phone, Linux and Windows.

## Gaps

What this app needed and does not have. The first part is for the crates' owners, the second is the app's own limits.

| Gap | What the app does instead |
| --- | --- |
| No component reads a MIDI keyboard, or a computer's keys in a terminal, and gives each press its time. | On the page Glyphwork's keyboard hands on each key with its event, and the event has the time. The page reads a MIDI keyboard's messages itself. The terminal app takes strokes with their times from a text file. |
| `procession` ends every note where its loop ends. A note that goes on over the end cannot be said to it. | The app makes two regions of such a note and joins them on the audio side, on the frame where one ends and the other begins. |
| `heard_at` takes the calls as a list. Every app that asks it has to carry the calls out of its callback and keep them. | A queue and a list of the last 1,024 calls, in [`src/hand.rs`](src/hand.rs) and [`src/engine.rs`](src/engine.rs). |
| No component measures what a device does not say about its wait. | `--offset`, by ear, and Tap along on the page. |
| The released Aethergate has no `heard_at`, and the released Orrery has no lines for notes. | The app names Aethergate by a commit, with its version beside it. `next/` names Orrery by a commit for all its apps, because the sequencer has to be built with the same one. |
| `cantrips-synth` and `scriptorium-midi` are not on crates.io. | `next/` names them by a commit. |

| Limit | Why |
| --- | --- |
| The terminal app opens no device. | You play on the page. |
| How true a browser's word about its loudspeaker is has not been measured. The made-up clocks are exact but for readings that come late. | That is a question for a machine with a loudspeaker and a microphone. Tap along is there for what is left. |
| Tap along measures you and the machine together. | It cannot tell them apart: see [`src/along.rs`](src/along.rs). |
| No real MIDI keyboard has been tried, and not every browser gives one. | The page's check uses a made-up one. |
| The page was not opened on a phone, in Firefox or in the Safari app. | The checks ran in Chrome and in Playwright's WebKit on macOS. A phone's screen, upright and on its side, was looked at in both with made-up fingers. |
| In WebKit the check of the light failed in two runs of about twenty. The check takes a picture of the light with every frame of the screen, and in those runs it went on taking them after its own Stop. The page's light had gone out 30 ms after the Stop, as it should. | Not explained. It was not seen in Chrome. |
| Tap along sets "My keys are late by" between −100 and 300 ms. If your taps ask for more, the page says so. | That is as far as the slider goes. |
| On the page a change of the notes is worked out on the audio thread, between two calls. With very many notes that can take longer than a call. | The browser gives the engine one thread. `test.html` says how long 1,024 notes take. |
| A key you press sounds from the next call on, not on the frame you pressed it. | What you hear while you play depends a little on the size of the calls. Where the note lies does not. |
| A press that is given on more than a second after it happened is not written. | The frame is found from the calls within a second of the press. |
| A key that is tapped sounds for at least 20 ms while you play. Its note is as long as the key was down. | A press and its release can arrive together, and then there would be no sound at all. |
| A key that is still down at Stop is not written. | Its note has no end. |
| Four bars of four beats, one instrument, one tempo from 40 to 240 while there are notes. | The notes were played to that tempo. |
| Notes of one key that begin less than a 128th note apart are one note, also as played. | A key sounds once at a time. |
| Undo takes back one note, or one turn of a knob. | A whole pass as one step needs a rule for where a pass ends. |
| In the MIDI file a note that goes on over the end is two notes. | A file has no round. |
| No drawing or dragging of notes, no tempo found from the playing, no groove taken from another phrase. | Drawing is the piano roll's subject. |
| The synth kit is built without its `portable-math` here, so it uses each system's own maths, and samples can differ in the last places between systems. Where a note lies is whole numbers everywhere. | Nothing here compares sound across systems. |
| The cost of a call was measured on one computer, an Apple M1, with no device. A call of 128 frames takes 2.8 µs with the beat alone, 15 µs with 64 notes and a hand that plays, and 34 µs with all 16 voices sounding all the time: 0.1 %, 0.6 % and 1.3 % of the time it has. With 16 voices one call in a hundred takes 51 µs or more, and the slowest of all took 72 µs, 2.7 %. A turn of Tighten is work of the control side: 3.3 µs for the view and 12.5 µs for the sequencer with 64 notes, 48 µs and 46 µs with 1024. | `cargo run --release -p play-it-in --example cost` prints them. These are the medians of five runs of it at commit `f49ea74`, with a load of 2.3 on the computer. What a browser or a driver does around the call is not in them. On the page, `test.html` says how fast 20 s with all 16 voices are rendered. |
| Nobody has heard it. The instrument and the beat are our own numbers, new, and not yet judged by ear. | The checks measure frames and ticks. |

## License

MIT. See [LICENSE](../../LICENSE).
