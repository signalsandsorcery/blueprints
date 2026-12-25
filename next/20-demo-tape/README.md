# Blueprint 20: demo tape

A beat of four bars goes round. You record over it: one bar counts in, and the next four bars are your take. There is
room for three takes. You choose the one that is heard, set its level and its place between left and right, and save the
four bars as a WAV file. It is built only from Signals & Sorcery crates. One of them, Aethergate, has parts that are not
in a release yet, so this blueprint takes it from its public repository.

- **A take lies where it was heard.** The take's first frame is the frame the downbeat left the loudspeaker on, however
  the device cuts the time into calls. Where two devices each count their own frames, they are lined up by the times
  of their calls.
- **Input that never arrives is silence of the same length,** and it is counted. Everything after it stays in its place.
- **What is saved is what is heard,** to the bit: the file is made by the same player that plays.
- **No microphone is opened unless you ask:** by itself `--record` takes an input that sings. `--microphone` takes yours. The app also makes a melody of its own that fits the beat, and takes any WAV file as
  a take.

## The formula

A recording lined up with what was heard + clips and levels + a synth kit + musical time + queues that never lock +
loudspeakers and an input + **the app's own tape** = a demo tape. Every component is a Rust crate that you can use in your
own app.

| Component | It gives | What it does here | Where |
| --- | --- | --- | --- |
| [`aethergate`](https://github.com/signalsandsorcery/aethergate-audio-platform/tree/bb4c5d5aa66c65e90a5470eccee3b5b691cfb02e/crates/aethergate) at `bb4c5d5` | The audio callback, and a recording lined up with what was heard | Is the one interface the player and the capture are written for. Finds the input frame that belongs to an output frame, and lays the input down by its frames. | [`src/tape.rs`](src/tape.rs) |
| [`cantrips`](https://github.com/signalsandsorcery/cantrips-audio-dsp/tree/7b56e3a5dd43ae0b6cbf5ff5623dccac33933b03/crates/cantrips) at `7b56e3a` | Clips and effects | Plays the beat and a take as clips, fades a take's ends, and sets the levels and the pan without a click. | [`src/player.rs`](src/player.rs) |
| [`cantrips-synth`](https://github.com/signalsandsorcery/cantrips-audio-dsp/tree/7b56e3a5dd43ae0b6cbf5ff5623dccac33933b03/crates/cantrips-synth) at `7b56e3a` | A synth kit | Makes the drums, the bass, the count-in and the test melody. | [`src/beat.rs`](src/beat.rs) |
| [`orrery-time`](https://github.com/signalsandsorcery/orrery-musical-time/tree/8f1e3c6bc7352d15419ccaefa1fafea9d39708bd/crates/orrery-time) at `8f1e3c6` | Tempo and meter | Says on which frame each step of the four bars begins. | [`src/beat.rs`](src/beat.rs) |
| [`runecraft-core`](https://crates.io/crates/runecraft-core) 0.4.1 ([source](https://github.com/signalsandsorcery/runecraft-audio-core)) | Queues that never lock | Carry the input from the audio side to the control side, and the orders the other way. | [`src/player.rs`](src/player.rs) |
| [`aethergate-cpal`](https://github.com/signalsandsorcery/aethergate-audio-platform/tree/bb4c5d5aa66c65e90a5470eccee3b5b691cfb02e/crates/aethergate-cpal) at `bb4c5d5` | Loudspeakers and an input on a computer | Opens the default devices on Windows, macOS and Linux. | [`src/main.rs`](src/main.rs) |
| [`aethergate-web`](https://github.com/signalsandsorcery/aethergate-audio-platform/tree/bb4c5d5aa66c65e90a5470eccee3b5b691cfb02e/crates/aethergate-web) at `bb4c5d5` | Loudspeakers and an input in a browser | Runs the same engine in a web page, with what comes in and what goes out in one call. | [`web/src/lib.rs`](web/src/lib.rs) |
| [`runecraft-rt`](https://crates.io/crates/runecraft-rt) 0.4.1 ([source](https://github.com/signalsandsorcery/runecraft-audio-core)) | A guard for the audio thread | Stops the program if an audio callback ever asks for memory. | [`src/main.rs`](src/main.rs) |
| [`scriptorium-codec`](https://crates.io/crates/scriptorium-codec) 0.1.0 ([source](https://github.com/signalsandsorcery/scriptorium-audio-media)) | WAV files | Reads a take from a file and writes the four bars to one. | [`src/main.rs`](src/main.rs) |

### The app's own part

- **The beat, the count-in and the test melody:** the notes and the numbers of their sounds, in
  [`src/beat.rs`](src/beat.rs). They are new and have not been judged by ear.
- **The player:** which take is heard, and the fade when that changes: [`src/player.rs`](src/player.rs).
- **The tape:** three takes, what may be done with them and when, and where a recording begins:
  [`src/tape.rs`](src/tape.rs).

To build it step by step, read the [tutorial](TUTORIAL.md).

## Run it

From the folder [`next/`](../) (see the [root README](../../README.md) for what to install):

```sh
cargo run --release -p demo-tape                                       # say what is on the tape
cargo run --release -p demo-tape -- --melody --save tape.wav           # the test melody as take A, saved with the beat
cargo run --release -p demo-tape -- --take a.wav --take b.wav --choose A --level -3 --pan 0.5 --save tape.wav --replace
cargo run --release -p demo-tape -- --melody --beat -48 --save melody.wav    # the take alone: at -48 the beat is silent
cargo run --release -p demo-tape -- --melody --play                    # round and round until Enter
cargo run --release -p demo-tape -- --record take.wav --save tape.wav --replace  # count in, record four bars of an input that sings, write both files
cargo run --release -p demo-tape -- --record take.wav --replace --microphone  # the same with your default input
cargo run --release -p demo-tape -- --self-test                        # no audio device needed
```

A file that is there already is left alone; `--replace` writes over it.

A take is one channel and as long as the four bars: 10 seconds at 96 beats a minute. Of a file its first channel is
taken, from its first frame on; that frame is the downbeat. A shorter file leaves the rest silent, and of a longer one
the app takes the first four bars and says so. A file must have the tape's sample rate: the app does not change one.

`--record` counts one bar in through the default output and records four. **Changed:** it used to record the default input at
once. Starting a program should not record anybody, so it now records a made-up input and says so, and yours with
`--microphone`. It writes the take as it
was recorded, in 32-bit floating point. `--offset` is for what the devices do not report: if your take lies 12 ms late,
record again with `--offset 12`, or keep the take and put it earlier with `--take take.wav --shift -12`. With loudspeakers and a microphone, the take holds the beat as the room gave it back.
Use headphones for a take without it.

`--help` lists the rest. A command that cannot be done says why and ends with the exit status 1: a tempo outside 60 to
160, a file at another sample rate, a fourth take. `--record` ends with 3 if there is no take and with 4 if input was lost.

## Run it in a browser

[`web/`](web/) is the same player and the same tape in a web page, as WebAssembly on the browser's audio thread. In a
browser the microphone and the loudspeaker are one stream with one count of frames, so nothing has to be lined up there.
How late the loudspeaker's sound comes back in is one number, and the page gives it when it starts a recording: what the
browser says about its two ways, out and in.

**Record** counts one bar in, with large numbers, and the wave grows as it is recorded. Record again, or Stop, keeps
what is there from the downbeat on. You record from our melody, from a file, or from the microphone. Three takes; a
press chooses one. Its level, its pan, its timing in milliseconds and the beat's level are sliders. Undo and Redo take
every step back and forth, deleting a take as well. **Save** writes the four bars as a WAV file of 24 bits.

The microphone is asked for only when you press Record, and it is given back when the take ends, whichever way it
ends. It is recorded as it is: the page asks the browser to leave echo cancelling, noise suppression and automatic
gain off, because what makes a call clearer takes music away. Nothing leaves the page. If the microphone is pulled
out or its permission is taken back in the middle of a take, the take ends there, what came before is kept, and the
page says so.

```sh
rustup target add wasm32-unknown-unknown   # once
cargo run --release -p demo-tape-web       # writes 20-demo-tape/web/dist/demo-tape.html
```

The result is one HTML file of about 280 KB with everything in it. Put it on any web host that serves `https`, or
double-click it; a browser gives a microphone only to a page from `https` or from this computer. It loads nothing
from anywhere and sends nothing. The build also writes `web/dist/test.html`, the same page with one more button, which
works the real controls and reports. Its microphone is a tone made in the page: no real one is opened.

| Browser | Checked |
| --- | --- |
| Chrome 159 on macOS | All of `test.html`, 1280 and 390 wide |
| WebKit 26 on macOS (Playwright's build, not the Safari app) | All of `test.html`, 1280 and 390 wide |

`cargo test --release -p demo-tape-web` calls the engine's functions in the order the page does: it records a file
through them at 44.1 and 48 kHz, takes the samples out as they come, moves a take, saves, and counts that a session of
three takes asks for no memory.

## How it works

```text
 beat ───────────────────────────► × beat level ──┐
                                                   + ──► out
 chosen take ──► fades at its ends ──► × take level ──► pan ──┘

 in ──► first channel, in blocks with their frame ──► queue ──► the tape lays them down
```

**The beat is made once.** When the sample rate and the tempo are known, the four bars are made as sound and kept.
Playing is reading. So a take can be compared with the beat sample by sample, and the callback does little.

**Where a take begins.** A take is the input from one frame on, for as many frames as the four bars have.

- With one stream for both directions, the input and the output count the same frames. The take begins on the frame of
  the downbeat, plus the number of frames by which the sound comes back late. That frame is known when the count-in
  begins.
- With two streams, each counts its own frames. Both write down when each of their calls began, on one clock.
  `aethergate`'s `align` reads from those times which input frame was captured as an output frame left the loudspeaker,
  and adds the latencies that the devices report. A device knows how long sound waits in it only after it has run for
  a while. So the take is lined up at its end: all the input is kept from Record on, and when the take's last frame
  has been played the app asks the devices again, tells the tape, and the take is cut out of what was kept. The
  terminal says what the devices said: whether the output's wait was measured, and whether a device was granted anew
  during the take.

**Then the input is laid down by its frames.** Every block of input says which frame it begins on. A block that begins
later than the last one ended leaves a gap, and the gap is silence of the same length. So lost input shortens nothing and
moves nothing, and the app can say how many frames were lost.

**The take is kept as it came.** When it plays, and in the file, it rises over its first 3 ms and falls over its last
10 ms, so that a note that rings at either end is no click where the four bars come round. The beat is silent there.
A take that was stopped early falls where it ends. Between those two fades the take in the file is the take, sample
for sample.

**What we got wrong.** The first version put a take's fall at the end of the four bars, not at the end of the take. A
take that was stopped early, or a short file, ended with a click if a note rang there, in every round and in the saved
file. Our own check did not find it: it had the click written into what it expected. A new check about something else
did, a take at a steady level moved earlier. A check that only repeats what the code does proves nothing; this one now
says what a listener is owed, "the take fades where it ends".

**A take can be moved, later or earlier.** You hear that a take is late against the beat: `--shift -20` puts it 20 ms
earlier. A copy is moved by whole frames, and the take as it came in stays as it is. A take that is moved later loses
what is pushed past the end of the four bars, and one moved earlier loses its beginning. Nothing comes round at the
other end: what you played last was played after the rest, not before it. Where the moved take's sound begins it
rises over 3 ms, like every take.

**Choosing and mixing never click.** Another take, a level or the pan: each change is spread over 10 ms. At the lowest
level, −48 dB, a take or the beat is silent, not just quiet.

**Whose memory.** Room for the takes is made once: one more than there are takes, so that there is room to record into
while a take that was cleared is still fading. A take is shared between the tape and the player and never copied. The
tape keeps its hold on every room, so the audio side never gives memory back.

**Saved is heard.** `--save` runs a second player, with the same takes and the same mix, for one round and writes what
it makes. The self-test compares that with a round as it plays: the same, to the bit.

## The self-test

`--self-test` runs whole sessions with no device. It prints one line per check and exits 0 only if all pass. `cargo test`
runs it too.

**Its role among the blueprints:** this one tests where a recording lies. A known sound goes in, late by a known number
of frames, and the take must be that sound from its first frame on.

| Scenario | What it proves |
| --- | --- |
| One clock | A file of 24-bit steps goes in on the downbeat, late by 0, 1, 127, 128 and 5000 frames, at 44.1 and 48 kHz. The take is the file, sample for sample. Saved with the beat off, the four bars are the file from 3 ms on and up to the last 10 ms, and the fades at the ends are the ones described. A take that lies one call late is noticed. |
| Lost input | Three calls bring no input: the take has 384 frames of silence there, and everything after them is in its place. They are counted as they go by. A take whose end never arrives is over on time. A sample that is no number is silence, and counted; in a take from a file it is silence too. |
| Stop while it records | Before the downbeat it leaves nothing. After it, the take is what came in from the downbeat on. It falls over its own last 10 ms, and the rest is silence. |
| Two clocks | Two made-up devices with different call sizes and their own count of frames, the input fed with what the loudspeaker plays. The take is the beat, to the bit. The same with calls that come late, with a call that the device loses, and with a control side that stalls: then the frames that did not fit are silence and what came after is in place. A latency that the device does not report moves the take by as much, and given as the offset it does not. A device that says its true latency only from the middle of the take on: the take is lined up at its end by what is read then, and by the figure of the opening it would be 1,170 frames off. With calls of 32 and 48 frames, more than are kept, the calls around the count-in are still there at the end. A second take on the same tape is cut out of its own input. Stopped in the take, what is there is kept in its place; stopped in the count-in, nothing is. An input that gives nothing around the count-in: no take, and it says why. |
| The mix | The beat alone is the beat, to the bit. With a take it is the beat plus the take. A level is its factor, the lowest level is silence, and the pan takes the take away from the other side. A change of a level while it plays is a fade of 10 ms that never rises. Another take comes in while the one before goes, with no step, and Stop is a fade too. |
| Saved is heard | A round as it plays is the saved four bars, to the bit, and has the fingerprint in the source. The input is not played back while it records. The bar before the take is the count-in. Where the four bars come round, a take that rings on makes no step. A take moved 20 ms later or earlier lies 960 frames from where it was, to the bit, and begins and ends without a step; moved by hand with silence in the gap it would step by its whole height. |
| Block sizes | Calls of 1, 64, 480, 1024 and 2048 frames and of mixed sizes give the same samples as calls of 128, in a session with a recording in it. |
| Refusals | A take in a full slot, a fourth take, a take that is too long, a level or a pan outside its range, a second recording at once, a tempo outside its range: each is refused in words and changes nothing. A player on a device of another sample rate is silent and says so. |
| Allocations | A session of 26 s with three takes asks for no memory, in the callbacks and on the control side. |

## Gaps

What this app needed and does not have. The first part is for the crates' owners, the second is the app's own limits.

| Gap | What the app does instead |
| --- | --- |
| No component measures how late a loudspeaker's sound comes back in. A device reports its own part of it, if it reports any. | `--offset`, by hand, and one number from the page. |
| `align` lines two devices up once, for the frame the count-in begins on. Two devices whose clocks run at slightly different speeds drift apart after that, and nothing follows them. | A take is 6 to 16 seconds long. At a difference of one part in 10 000 that is up to 1.6 ms at the take's end. Not corrected. |
| No component changes the sample rate of a file or of a stream here. | A file or a device at another rate is refused, in words. |
| To line two streams up, each callback reads the system's clock. On some systems that is a system call. | Only with two devices. In a browser no clock is read. |
| The released Aethergate has no `align` and no input in its web runner. | The app is in `next/` and names a commit, for itself alone. |
| `cantrips-synth` and the newest `cantrips` are not on crates.io. | `next/` names them by a commit. |

| Limit | Why |
| --- | --- |
| Four bars of four beats, three takes, one channel a take. | Room is made once, before it plays. A demo tape, not a multitrack recorder. |
| With two devices all the input is kept from Record until the take is cut out: the count-in, the take and 2 s more. At 60 beats a minute and 48 kHz that is 22 s, 4.2 MB. Input that comes after that is not kept. | The take is lined up at its end, when the devices know their latency. Room is made once. |
| With two devices the tape waits for the app to tell it what the devices say when the take is over. An app that never does has no take. | Only the app holds the streams. |
| One take is heard at a time. Takes are not mixed with each other and not recorded over each other. | Choosing is the subject, not layering. |
| A take fits one tempo. The app does not stretch it. | Stretching is another subject. In a page the tempo is refused while there is a take. |
| What comes in is not played back while it records. | With loudspeakers it would feed back, and with headphones it would come late. |
| The count-in is heard and is not in the file. | The file is the four bars. |
| The beat and a take together can be louder than a file holds. The file is cut off there, and the terminal says so. | No limiter: the levels are yours. |
| `--play` and `--record` were not run for this version. No loudspeaker, microphone or sound card was opened. "Two clocks" in the self-test is the engine called the way two devices call it, not two devices. | The checks ran with no device. A person must try it. |
| No real microphone has been through the page. What the two ways of a browser, out and in, are worth as one number is not known: clap over the beat, look where the take lies, and use the timing slider. | The page's test puts a tone in the microphone's place. |
| The page was not opened on a phone, in Firefox or in the Safari app. | The checks ran in Chrome and in Playwright's WebKit on macOS. |
| A microphone that the system mutes for a while, without taking it away, is recorded as silence, and the page does not say so. | Browsers also mute a track for a moment by themselves, and when they do is not known to us. |
| The cost of a call was measured on one computer, an Apple M1, with no device. In a browser a call of 128 frames takes 1.6 µs while the beat and a take play, and 2.1 µs with another take every 20 ms: under a thousandth of the time it has. While it records, one call in a hundred takes 3.0 µs or more, and the slowest call of all took 27 µs, 1 %. With a sound card a call for 480 frames of output takes 4.6 µs and one for the input 0.5 µs. | `cargo run --release -p demo-tape --example cost` prints them. These are the medians of five runs of it at commit `f49ea74`, with a load of 2.3 on the computer. What a browser or a driver does around the call is not in them. |
| Nobody has heard it. The beat, the count-in and the melody are our own numbers, new, and not yet judged by ear. | The checks measure samples. |
| Nothing but the WAV files is saved. The next start begins with an empty tape. | Files of takes are the way to keep them. |

## License

MIT. See [LICENSE](../../LICENSE).
