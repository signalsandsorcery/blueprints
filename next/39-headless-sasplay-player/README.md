# Blueprint 39: headless song player

Put songs in a folder, and a small computer with no screen plays them, one after the other and round again. For a shop, a
museum, a toy or a shelf.

- The songs are `.sasplay` files. Inside a song, one scene goes over into the next with the transition that its artist
  made for the two.
- Pull the power out and put it back: it plays the same song, in the same scene.
- No sound card yet, or no stick with the songs? It waits, and goes on when they are there.
- A file that cannot be played is left out, and one line of the log says why.
- A keyboard, or later your own buttons: stop, next song, another scene, stay in this one.

**Tested on Linux without a sound card, not yet on a Raspberry Pi.** It was written for one, and it compiles for one
(`aarch64-unknown-linux-gnu`). If you try it on a small computer, tell us how it went.

## The formula

A song player + a queue + the audio callback + loudspeakers + a guard + **the app's own part** = a player that nobody has to
watch.

| Component | It gives | What it does here | Where |
| --- | --- | --- | --- |
| [`minstrel-engine`](https://github.com/signalsandsorcery/minstrel-audio-player/tree/d502e0e093e8730c73ac8bc7c16fd33a364181d9/crates/minstrel-engine) at `d502e0e` | A song player | Checks a song's file, plays its scenes with their own transitions, and starts at any of them. | [`src/machine.rs`](src/machine.rs) |
| [`runecraft-core`](https://crates.io/crates/runecraft-core) 0.4.1 ([source](https://github.com/signalsandsorcery/runecraft-audio-core)) | A queue that never waits | Hands the next song to the audio callback, and takes the last one back. | [`src/deck.rs`](src/deck.rs) |
| [`aethergate`](https://crates.io/crates/aethergate) 0.2.0 ([source](https://github.com/signalsandsorcery/aethergate-audio-platform)) | The audio callback | Says when the sound card is gone, and lets the test put a pretended card in the place of the real one. | [`src/machine.rs`](src/machine.rs) |
| [`aethergate-cpal`](https://crates.io/crates/aethergate-cpal) 0.2.0 ([source](https://github.com/signalsandsorcery/aethergate-audio-platform)) | Loudspeakers on a computer | Plays through ALSA on a small Linux computer, and on Windows and macOS. | [`src/main.rs`](src/main.rs) |
| [`runecraft-rt`](https://crates.io/crates/runecraft-rt) 0.4.1 ([source](https://github.com/signalsandsorcery/runecraft-audio-core)) | A guard for the audio thread | Stops the program if the audio callback ever asks for memory or gives some back. | [`src/main.rs`](src/main.rs) |

[Blueprint 34](../34-song-from-text/) writes the songs of the self-test.

### The app's own part

- **Which song comes next, and reading it beforehand:** [`src/folder.rs`](src/folder.rs).
- **Remembering through a power cut:** [`src/store.rs`](src/store.rs), two files written in turn.
- **One song after the other in the audio callback:** [`src/deck.rs`](src/deck.rs).
- **Playing without anybody watching:** [`src/machine.rs`](src/machine.rs) opens the sound card again whenever it is gone,
  and looks for the songs again.
- **The headless checks:** [`src/selftest.rs`](src/selftest.rs).

To build it step by step, read the [tutorial](TUTORIAL.md).

## Run it

From the folder [`next/`](../) (see the [root README](../../README.md) for what to install). You need songs: Signals &
Sorcery Studio exports them, and blueprint 34 makes one from a few lines of text.

```sh
mkdir songs
cargo run --release -p song-from-text -- 34-song-from-text/tunes/night-drive.txt -o songs/night-drive.sasplay
cargo run --release -p headless-sasplay-player -- songs                     # play; press keys
cargo run --release -p headless-sasplay-player -- songs --state /tmp/player # remember in this folder
cargo run --release -p headless-sasplay-player -- --self-test               # no sound card needed
```

Songs come in the order of their file names. Files can be added and taken away while it plays.

Press Enter after each key. They are all on a number pad, so a small USB one will do:

| Key | What it does |
| --- | --- |
| Enter alone, or `p` | Stop, or go on |
| `+` or `n`, `-` or `b` | The next song, the song before |
| `1` to `99` | This scene of the song, when the one that sounds is over |
| `*` or `s` | Stay: once more the passage that the artist marked for it |
| `q` | Leave. The next start goes on from here. |

A stopped player is still stopped after a power cut.

### On a small computer

Not tried on one yet, as said above.

1. Install what the [root README](../../README.md#try-it) says for Linux and build the program there, in `next/`, with
   `cargo build --release -p headless-sasplay-player`. Take a 64-bit system: nobody has looked at a 32-bit one.
2. [`headless-sasplay-player.service`](headless-sasplay-player.service) starts it with the computer. The file says where to
   copy it and what to change. `journalctl -u headless-sasplay-player` shows what the player says.
3. Count with 11 MiB of memory for each minute of a song, for two songs at a time: the one that plays and the next one. A song
   may last 15 minutes, so 330 MiB is the most.

### Buttons instead of keys

The player reads lines from its standard input, and a line is a key. So a button is anything that writes a line:

```sh
your-button-reader | headless-sasplay-player songs
```

If the reader ends, the songs go on.

## How it works

```text
 keys ───► Machine ──► a song, ready to play ──► Deck ──► sound card
 folder ─►    │    ◄── the song that is over ◄──  │            ▲
              │                                   └────────────┴── opened again whenever it is gone
              └──► saving thread ──► player.a, player.b
```

1. **What should be playing is kept apart from what plays it.** [`State`](src/store.rs) is the song's file name, the step of
   its arrangement, and whether it plays. Whenever there is a new sound card, the song is started there.
2. **The next song is read while this one plays.** Checking and decoding a song takes seconds on a small computer. It happens
   on a thread of its own.
3. **The audio callback gets songs that are ready.** They come through a queue, and go back through another when they are over,
   so that it never asks for memory and never gives any back.

### Three decisions worth copying

**Remember the scene, not the second.** A song has places where it can begin: its scenes, each with an entrance that its
artist made. So the player writes a few lines when a scene begins, and not every second. That is also kinder to a memory card.

**Two files, written in turn.** A power cut destroys at most the file that is being written, and the other one still holds
what was true before. [Blueprint 25](../../blueprints/25-the-box/) does the same.

**The log stays small.** The same trouble is written once and not every second. A player that waits a week for its sound
card, or for its songs, must not fill its memory card with that.

## The self-test

`--self-test` runs the same player against a pretended sound card. It prints one line per check and exits 0 only if all
pass. `cargo test` runs it too. What should be heard is put together from the audio in the songs' files: the transition into
each scene, the scene, the next transition. Every sample must be that one.

| Scenario | What it proves |
| --- | --- |
| The first start | With nothing remembered it plays the first song, whole, then the others, and the first again. A file that is cut short is left out, with one line in the log. |
| Keys | A scene's number leads there by the song's own transition. Staying makes the song longer by exactly the marked passage. Next and back, with no click at the end of the old song. Stop is silent, also between two songs, and the song goes on where it was. |
| Half-written files | The writing is cut after every single byte, with the rest missing or full of zeros. The player finds what was true before, or already the new. |
| Power cuts | The program is really killed 12 times while it saves, and started again. Nothing that was said to be saved is lost. Then the player plays the song it finds. |
| A power cut in every scene | Started again with what was written down, it plays from the start of that scene to the end of the song. |
| The sound card goes and comes | The card is gone for an hour of the player's time. When it is back, the player goes on in the same scene. The log has four lines. A card that falls silent without a word is opened again, and a loose cable adds nothing to the log. |
| The songs go and come | Without its folder the player finishes the song and waits. When the folder is back, the next song plays. A loose stick does not fill the log. |
| Songs that were changed | The remembered song is gone, or has fewer scenes. A song that was just added is found. With no file that can be played it stays quiet, writes four lines in the log, and saves nothing. |
| The program is held up | Nobody takes the finished songs back for a while. The audio callback keeps what it has, and no song is lost. |
| The long run | Two hours, which is about 1800 short songs. Each one is compared from its first sample to its last, and was ready when it was due. |

**Its role among the blueprints:** this one tests whole songs, one after the other, in a program that nobody watches. **The
deliberate break** is in the first scenario: the check is told to expect the song from its second scene, and that has to be
noticed.

Killing a program is not the same as pulling the plug: the system still writes what the program had given it. The
half-written files stand for the plug. Only a real plug, a real memory card and a real sound card can show the rest.

## Gaps

What this app needed and the components do not give yet. Each is a question for the component's owner, not a defect of this
app.

| Gap | What the app does instead |
| --- | --- |
| `minstrel-engine` plays one song. Nothing in it puts another one on. | `Deck` in `deck.rs`. |
| `minstrel-engine` starts a song at a scene, and not in the middle of one. | The player starts the scene again after a power cut. |
| `minstrel-engine` expects a stream at 48 000 Hz. | The player asks the sound card for that rate, and a card that cannot give it stays closed. |
| `aethergate` has nothing that keeps a stream alive: open it again when it stopped, notice when it only fell silent. | `Machine::turn` in `machine.rs`. |
| A single key press without Enter, and the pins of a small computer, need crates that are not ours. | One line is one key, and a button is any program that writes lines. |

## License

MIT. See [LICENSE](../../LICENSE).
