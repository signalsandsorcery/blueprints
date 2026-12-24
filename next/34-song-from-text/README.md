# Blueprint 34: a song from text

Write a tune as a few lines of text. You get a song, a `.sasplay` file that Signals & Sorcery players play: its scenes, its
order, and a transition for every way from one scene to another. In a terminal or in a web page. It is built only from Signals & Sorcery crates. Some of
them are not on crates.io yet, so the build takes them from their public repositories.

- **Nothing is cut off.** What still rings when a scene ends goes on into the next one, whichever that is.
- **A mistake is named** with its line, its column and what was expected there. There is never half a song on the disk.
- **Too loud is said, not hidden.** The app names the loudest place. It never turns a song down in silence.

```text
tempo 104

track bass  saw -3
track drums kit -2

scene Verse 4 bars
bass   c2 . . c2 . . eb2 . | ab1 . . ab1 . . g1 .
drums  k h . h s h . h

scene Chorus 4 bars
bass   f1 . f1 f1 . f1 . f1 | g1 . g1 g1 . g1 . b1
drums  k h o . s+c h k h

order Verse Chorus Verse Chorus
```

## The formula

Musical time + sequencer + synth kit + audio graph + song writer + player + **the app's own text and transitions** = a song
from text. The components are Rust crates that you can use in your own app.

| Component | It gives | What it does here | Where |
| --- | --- | --- | --- |
| [`orrery-time`](https://github.com/signalsandsorcery/orrery-musical-time/tree/8f1e3c6bc7352d15419ccaefa1fafea9d39708bd/crates/orrery-time) at `8f1e3c6` | Musical time | Says on which frame a beat falls, with no error that grows. | [`src/band.rs`](src/band.rs) |
| [`procession`](https://crates.io/crates/procession) 0.1.0 ([source](https://github.com/signalsandsorcery/procession-timeline-engine)) | A sequencer | Repeats each line until its scene is full, and gives every key that goes down or up its frame. | [`src/band.rs`](src/band.rs) |
| [`cantrips-synth`](https://github.com/signalsandsorcery/cantrips-audio-dsp/tree/b5a6abf9b870975451c5b6f2e52d2167bf1e9650/crates/cantrips-synth) at `b5a6abf` | A synth kit | The parts of the five sounds, and an instrument for each track. | [`src/voice.rs`](src/voice.rs) |
| [`leyline-audio-graph`](https://crates.io/crates/leyline-audio-graph) 0.2.0 ([source](https://github.com/signalsandsorcery/leyline-audio-graph)) | An audio graph | Plays all tracks together, each key on its own frame. | [`src/band.rs`](src/band.rs) |
| [`runepact-writer`](https://github.com/signalsandsorcery/runepact-contract/tree/28198f2483c5ac39b9c1cf2af73cc41d5f59641f/crates/runepact-writer) at `28198f2` | A song writer | Writes the scenes, the transitions and the order as one file, and reads it again before the app gets it. | [`src/song.rs`](src/song.rs) |
| [`runepact-reader`](https://github.com/signalsandsorcery/runepact-contract/tree/28198f2483c5ac39b9c1cf2af73cc41d5f59641f/crates/runepact-reader) at `28198f2` | A whole song, or one reason | Gives the self-test every transition of the file. | [`src/selftest.rs`](src/selftest.rs) |
| [`minstrel-engine`](https://github.com/signalsandsorcery/minstrel-audio-player/tree/1b517dc656171a64648a786ec097a81efca71285/crates/minstrel-engine) at `1b517dc` | A song player | Plays the file, for you and for the self-test. | [`src/main.rs`](src/main.rs) |
| [`aethergate`](https://crates.io/crates/aethergate) 0.1.0 ([source](https://github.com/signalsandsorcery/aethergate-audio-platform)) | The audio callback | Asks the sound device for the song's own rate. In the self-test it runs the player with no device. | [`src/main.rs`](src/main.rs) |
| [`aethergate-cpal`](https://crates.io/crates/aethergate-cpal) 0.1.0 ([source](https://github.com/signalsandsorcery/aethergate-audio-platform)) | Loudspeakers on a computer | Plays the song on Windows, macOS and Linux. | [`src/main.rs`](src/main.rs) |
| [`aethergate-web`](https://crates.io/crates/aethergate-web) 0.1.0 ([source](https://github.com/signalsandsorcery/aethergate-audio-platform)) | Loudspeakers in a browser | Runs the player in a web page. | [`web/src/deck.rs`](web/src/deck.rs) |
| [`runecraft-rt`](https://crates.io/crates/runecraft-rt) 0.4.1 ([source](https://github.com/signalsandsorcery/runecraft-audio-core)) | A guard for the audio thread | Stops the program if the audio callback ever asks for memory. | [`src/main.rs`](src/main.rs) |

### The app's own part

- **The text: what it means, and what is wrong with it:** [`src/text.rs`](src/text.rs).
- **Five sounds:** [`src/voice.rs`](src/voice.rs).
- **The clock, the sequencer and the tracks:** [`src/band.rs`](src/band.rs).
- **The transitions, the loudest place, the passage to stay in:** [`src/song.rs`](src/song.rs).
- **Where each step stands in the text, for a page:** [`src/json.rs`](src/json.rs).
- **Play, stop and go to a scene in a page:** [`web/src/deck.rs`](web/src/deck.rs).
- **The headless checks:** [`src/selftest.rs`](src/selftest.rs).
- **The command line, the file, the real device:** [`src/main.rs`](src/main.rs).

To build it step by step, read the [tutorial](TUTORIAL.md).

## Run it

From the folder [`next/`](../) (see the [root README](../../README.md) for what to install):

```sh
cargo run --release -p song-from-text -- 34-song-from-text/tunes/night-drive.txt --play     # hear the example
cargo run --release -p song-from-text -- my.txt -o my.sasplay                               # write a song
cargo run --release -p song-from-text -- my.txt --check                                     # what is wrong with it?
cargo run --release -p song-from-text -- --self-test
```

The [song inspector](../21-song-inspector/) shows what is in the file.

| Exit status | It means |
| --- | --- |
| 0 | The song is written, or nothing is wrong. |
| 1 | The text or the song it makes has something wrong, which is named. |
| 2 | A file or the sound device did not work, or the command was not understood. |

## Run it in a browser

[`web/`](web/) is the same app in a web page: write, press Play, and press a scene to go there when the one that plays is
over.

```sh
cargo run --release -p song-from-text-web        # writes 34-song-from-text/web/dist/song-from-text.html
```

The result is one HTML file with everything in it. Put it on any web host that serves `https`, or double-click it. The
module in it runs twice: a worker reads the text and makes the song, and the browser's audio thread plays it.

`cargo test --release -p song-from-text-web` calls the module's functions in the order a page does. It compares what is
heard with the scenes in the file, sample for sample, and checks that the frame on which each scene is said to begin is the
right one and that playing asks for no memory.

## The text

| Line | It means |
| --- | --- |
| `tempo 110` | Beats a minute, a whole number from 40 to 240. A bar has four beats. |
| `track bass saw -6` | A track: its name, its sound, and how much louder or quieter in decibels, if you like. |
| `scene Verse 4 bars` | A scene. The lines below it are its notes, one line for a track. |
| `bass c2 . - \| eb2` | The notes of a track. The steps between two `\|` share their bar evenly, whatever their number. The line begins again until the scene is full. |
| `order Verse Chorus Verse` | The scenes as they are played, up to 32. A scene cannot follow itself. |
| `# a remark` | Nothing. |

- **The sounds:** `saw`, `square`, `soft` and `bell`, and `kit` for drums.
- **A step** is a note such as `c2`, `eb3` or `f#4`, a chord such as `c3+eb3+g3`, `.` for a rest, or `-` to hold what sounds.
  `c4` is middle C.
- **A drum** is a letter: `k` kick, `s` snare, `c` clap, `h` closed hat, `o` open hat. `k+h` strikes two.
- **The most:** 8 tracks, 15 scenes, 64 bars in a scene, 64 steps in a bar, and 10 minutes for all scenes together.

## How it works

```text
 text ─► tune ─► each scene by itself, with what rings after it ─┬─► the scenes
                                                                 └─► a transition for every pair ─► file ─► player
```

**A scene is played alone,** from its first note until the last one has died away. Its end is where its last bar ends. What
comes after that is its ringing.

**A transition is the start of the next scene with the ringing of the last one over it.** It is as long as the ringing. A
listener can go from any scene to any other, so there is one for each pair, also for those that the order does not have. If
a scene rings longer than another one lasts, the two cannot be joined. The app says which, before it writes anything.

**No limiter.** A limiter would turn the loud places down and nobody would know. So the voices are kept far below the one in
the synth kit, and the app looks for the loudest sample itself. If that does not fit into the file, it says where it is and
by how much.

**The passage to stay in.** A song has one passage that a listener can hear once more. The app takes 32, 16, 8, 4, 2 bars or
1 of the first scene that has room for them, or else a beat or two. Its two ends have to be silent, so it is moved to where
the sound is quietest anyway. Those two places have a dip of 2 ms on each side.

### A decision worth copying

Every note begins from the same state: the wave at the start of its cycle, an empty filter, and noise with the key's own
seed. A note then sounds the same alone and in the middle of the tune. That is why a song can be cut into scenes and put
together again without a difference, and why the self-test can demand it.

## The self-test

`--self-test` prints one line per check and exits 0 only if all pass. `cargo test` runs it too.

**Its role among the blueprints:** this one tests a whole chain, from the first letter to the last sample. It plays the tune
once more in one go, with no scenes, no transitions and no file, and compares that with what the player makes of the file.

| Scenario | What it proves |
| --- | --- |
| Played from the file | All 42 seconds of the example equal the tune in one go, each sample to one step of 16 bits. So no ringing is cut, no note is missing, and no transition is a frame too long or too short. |
| Noticed | The same check is given a tune where nothing rings on, one where a note is a 960th of a beat late, one where a scene is a frame late, and one with two scenes exchanged. It must find each. |
| Every pair | Every scene of a tune after every other one, 12 ways, equals the two in one go. There is no click to be found where they meet. |
| 1 scene and 15 scenes | The fewest and the most that a song can have. |
| On its frame | A drum on the third beat of the second bar at 97 beats a minute begins on the frame that plain arithmetic gives. |
| Too loud | A chord of eight notes, 20 dB louder, is ten times itself and nothing else: no limiter has worked. |
| The same file | The same text gives the same bytes twice. |
| Wrong texts | 23 of them. Each must be refused with its line, its column and its own words. |

[`tests/command.rs`](tests/command.rs) runs the program as a script does: when a text is wrong or the file cannot be put in
its place, the song that was there is still there, and nothing is left beside it.

## Gaps

What this app needed and does not have. The first part is for the crates' owners, the second is the app's own limits.

| Gap | What the app does instead |
| --- | --- |
| `cantrips-synth`, `runepact-writer`, `runepact-reader` and `minstrel-engine` are not on crates.io. | The app is in `next/` and names them by a commit. |
| `minstrel-engine` names `aethergate` by a commit, so its player does not fit the released `aethergate-cpal`: to Rust, they are two crates. | Two lines under `[patch]` in [`next/Cargo.toml`](../Cargo.toml) give it the released one. |
| The limiter of `cantrips-synth`'s `Instrument` cannot be switched off. | The voices are made 32 times quieter and their sum 32 times louder: [`src/band.rs`](src/band.rs). |
| With `cantrips-synth`'s feature `portable-math` every platform would make the same bits. But a feature that one app switches on is switched on for every app that is built together with it. | The app takes the system's maths. The same text gives the same file on one computer. On another system some samples can be a step apart. |

| Limit | Why |
| --- | --- |
| Every scene is in memory, and every transition too. | A listener can go anywhere, so all of them are made before the first byte is written. |
| Four beats in a bar, one tempo, every step equally loud, five sounds. | The text stays small enough to learn in a minute. |
| A track plays 16 notes at once, with those that still ring. After that the quietest one goes, and the app does not say so. | That is the most of an `Instrument`. |
| A pair of scenes that cannot be joined refuses the whole song, also when the order never has that pair. | A listener could still choose it. |
| `--play` needs a sound device that takes 48,000 frames a second. If it does not, the app says so and plays nothing. The song can still be written. | A song has that rate and no other. |
| `--play` was run on Windows only, with a tune that is almost silent. Nobody has judged the sounds by ear. | That was the computer at hand. |
| No MIDI files, no recorded sounds. | Left out on purpose. |

## License

MIT. See [LICENSE](../../LICENSE).
