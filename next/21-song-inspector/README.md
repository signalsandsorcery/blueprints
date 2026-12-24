# Blueprint 21: the song inspector

Give it a song that Signals & Sorcery Studio has published, a file that ends in `.sasplay`. It says whether the file is
whole. If it is, you see its scenes, its transitions, how long they are and how loud. If it is not, you get the reason.
It is built only from Signals & Sorcery crates. The one that reads songs is not on crates.io yet, so the build takes it from
its public repository.

- **Whole or refused, never half.** The reader checks the archive, every hash and every transition, and decodes every sound,
  before it shows anything. One changed bit anywhere in the file is found.
- **Everything a song holds:** the scenes with length, tempo and level, the order, and every transition, also those that are
  only heard when a listener chooses a scene.
- **For a script too:** `--json` gives the same as one text, and the exit status is 0 only for a whole song.

It plays no sound.

## The formula

Song reader + **the app's own figures and words** = a song inspector. The component is a Rust crate that you can use in
your own app.

| Component | It gives | What it does here | Where |
| --- | --- | --- | --- |
| [`runepact-reader`](https://github.com/signalsandsorcery/runepact-contract/tree/ae3687869d507e986dbc505eabee80326e92b541/crates/runepact-reader) at `ae36878` | A whole song, or one reason | Reads a `.sasplay` file: checks all of it, decodes every sound, and says which scene joins which. | [`src/lib.rs`](src/lib.rs) |

`runepact-reader` decodes the sounds with our `scriptorium-flac`. It reads the song's manifest with `serde_json` and
compares hashes with `sha2`. Those two are not ours, and they are the only other libraries that this blueprint brings into
the page.

### The app's own part

- **Every transition, how loud a sound is, and a wave for drawing:** [`src/lib.rs`](src/lib.rs).
- **The answer as JSON:** [`src/json.rs`](src/json.rs), written by hand, so that the app needs no other crate.
- **The answer in lines:** [`src/report.rs`](src/report.rs).
- **The page's four calls,** and how a browser's memory is asked for before it is used: [`web/src/lib.rs`](web/src/lib.rs).

To build it step by step, read the [tutorial](TUTORIAL.md).

## Run it

From the folder [`next/`](../) (see the [root README](../../README.md) for what to install):

```sh
cargo run --release -p song-inspector -- 21-song-inspector/web/page/example.sasplay    # the example song
cargo run --release -p song-inspector -- my.sasplay --json                             # for another program
cargo run --release -p song-inspector -- --self-test
```

The example gives:

```text
SCENE   LENGTH   TEMPO      LOUDEST    AVERAGE
Loop A  0:08.0   120 bpm    -12.0 dB   -15.1 dB
Loop B  0:08.0   120 bpm    -12.0 dB   -15.1 dB

TRANSITION         LENGTH   LOUDEST
silence to Loop A  10 ms    -12.8 dB   heard
silence to Loop B  10 ms    -12.6 dB
Loop A to Loop B   10 ms    -12.1 dB   heard
```

A scene's length is the whole of its sound, with the short end that the next transition replaces when the song moves on. A
transition may be silent, as the way out of a last scene can be. It is still a transition, and it is marked as heard.

A refused song gives its code and the reader's own words, and the exit status 1:

```text
my.sasplay will not play: CHUNK_HASH_MISMATCH
```

| Exit status | It means |
| --- | --- |
| 0 | The song is whole. |
| 1 | The song is refused. |
| 2 | The file could not be read, or the command was not understood. |

## Run it in a browser

[`web/`](web/) is the same inspector in a web page: drop a song on it. The song is read in the page and sent nowhere.

```sh
cargo run --release -p song-inspector-web    # writes 21-song-inspector/web/dist/song-inspector.html
```

The result is one HTML file with everything in it, the example song too. Put it on any web host that serves `https`, or
double-click it. The build also writes `web/dist/test.html`, the same page with one more button, which works the real
controls and reports.

## How it works

```text
 file ─► reader ─┬─► a song ─► scenes, transitions, levels, waves ─► lines, JSON or a page
                 └─► refused, with one code
```

**The reader** opens the whole file or nothing. A song it gives back can be played without another check, so the
inspector does not check anything itself. It measures.

**A level** is the loudest sample of a sound and the average of all of them, over both channels. Full level is 0 dB.

**A transition** is the sound between two scenes, or between a scene and silence. It replaces the end of the one and the
beginning of the other. A song should have one for every pair that a listener can go between. The inspector asks for
each, and names the ones that are missing.

**In a browser** the inspector runs beside the page, in a worker, so a long song does not hold the page up. A browser gives
a page less memory than a computer gives a program. So the module asks for the memory before it reads: first for a song of
up to six minutes, and only if the song is longer, for an hour. If the browser does not give it, the answer is that the
song is too large for the page, and not that it is damaged.

## The self-test

`--self-test` opens the example and copies of it with damage. It prints one line per check and exits 0 only if all pass.
`cargo test` runs it too.

**Its role among the blueprints:** this one tests that damage is found. No other blueprint gives a component a file that
is wrong on purpose.

| Scenario | What it proves |
| --- | --- |
| The example | It is whole. Its two scenes, six transitions, the three that are heard, its length of 16.24 s and every figure of its JSON are the ones written in the test. |
| Damage | One bit is changed, at 240 places from the first byte of the file to the last. All 240 copies are refused, and none is shown as a song. The file cut at 24 lengths is refused each time. A copy whose hashes are all right, but with a sound made by hand that goes beyond 16 bits, is refused too. |
| Levels | A square wave at full level, one channel at half level, silence and a sound of no length give the levels that plain arithmetic gives. |
| Waves | The lows and highs of a small ramp are the ones counted by hand, also with more parts than frames. A sound of two minutes has its last frame in its last part. |
| JSON | A name with quotes, a line end, a tab and letters of other languages is written as JSON asks. A refusal is written with its code and without one. |

Three more tests need files that are not in this repository. Runepact's conformance kit has 52 songs, 8 that play and 44
that are refused, each for another reason. It is generated: the `runepact-contract` repository says how in
`conformance/README.md`. With the kit in a folder,

```sh
SASPLAY_KIT=<the kit's folder> cargo test --release -p song-inspector -p song-inspector-web -- --include-ignored
```

runs every song of it through the command line and through the page's calls: each is whole or refused with the code that
the kit names.

## Gaps

What this app needed and does not have. The first part is for the crates' owners, the second is the app's own limits.

| Gap | What the app does instead |
| --- | --- |
| `runepact-reader` is not on crates.io. | The app is in `next/` and names it by a commit. |
| A song has no list of its transitions, only an answer for two ends. | The app asks for every pair of scenes and silence: [`src/lib.rs`](src/lib.rs). |
| The reader cannot say how much memory a song needs before it decodes it, and it cannot refuse when the memory is not there: the program stops. | In the browser the module asks for the memory first, in two steps, and reads a long song twice: [`web/src/lib.rs`](web/src/lib.rs). |
| The reader gives a code and words for a log. Sentences for a person who has a broken file are nowhere in a crate. | The page has its own, one for each code: [`web/page/app.js`](web/page/app.js). The terminal prints the code. |
| `scriptorium-codec` 0.1.0 has nothing that makes a wave's outline for drawing. | Ten lines of the app's own: `outline` in [`src/lib.rs`](src/lib.rs). |

| Limit | Why |
| --- | --- |
| It plays nothing. | It is for looking. |
| The whole song is in memory, decoded: 660 MiB for an hour, which is the most it opens. A file of more than 512 MiB is refused as too large, and the page does not even read it. | These are the reader's limits for a player. |
| In a browser the module asks for 128 MiB before it reads any song, and holds about 260 MiB after it has read some. For a song of more than six minutes it asks for 720 MiB more, and reads the song twice. | So that a song too large for the browser is told apart from a damaged one. |
| The second step, for a song of more than six minutes, ran in the tests on a computer only. No song that long has been read by the module in a browser. That the module answers "too large" when a browser has no memory left has not been seen to happen: the tests give it a browser that says no. | The kit's songs are short, and no browser here ran out of memory. |
| The page was checked in Chrome and in WebKit on a Mac only: not in Firefox, not on Windows or Linux, and not on a real phone, where only the layout at 390 pixels was looked at. | Those were the browsers at hand. |
| The levels are the loudest sample and the average. There is no loudness as broadcasters measure it, and no peak between the samples. | Those need a filter and a resampler. |
| The example is a song of Runepact's conformance kit, `play-large-two-scenes.sasplay`, made from generated tones. No song that Studio has published has been opened with it. | None was at hand. |
| The terminal names the code and not what to do about it. | The sentences are the page's. |

## License

MIT. See [LICENSE](../../LICENSE).
