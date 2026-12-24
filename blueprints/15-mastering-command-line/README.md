# Blueprint 15: the mastering command line

You give it a folder of songs. You get the same songs at one loudness, with no peak above the level you choose, and a page
on which you can switch between before and after while a song plays.

- Every WAV and AIFF file in a folder, or one file. Your songs are only read.
- Loudness in LUFS and true peak in dBTP, measured before and after, with the loudness range.
- Four targets to begin with, in a text file that you can change, or your own two numbers.
- The limiter has a limit too: if a song would need more than 6 dB of it, the song stays softer and the report says so.
- `--album` keeps the songs as far apart as they were.
- `report.html` plays both versions equally loud, so that you hear what the limiter did and not just that it is louder.

## The formula

Audio files + meters + limiter + **the app's own part** = mastering command line. Every component is a Rust crate that you
can use in your own app.

| Component | It gives | What it does here | Where |
| --- | --- | --- | --- |
| [`scriptorium-codec`](https://crates.io/crates/scriptorium-codec) 0.1.0 ([source](https://github.com/signalsandsorcery/scriptorium-audio-media)) | Audio files | Reads your songs and writes the new ones block by block. | [`src/sound.rs`](src/sound.rs) |
| [`cantrips`](https://crates.io/crates/cantrips) 0.5.0 ([source](https://github.com/signalsandsorcery/cantrips-audio-dsp)) | Meters and a limiter | Measures loudness and true peak, and holds the peaks under the ceiling. | [`src/master.rs`](src/master.rs) |

### The app's own part

- **Finding the two settings**, the gain and the ceiling, that make both numbers right, in
  [`src/master.rs`](src/master.rs).
- **The targets**, as a list that a person can change, in [`src/target.rs`](src/target.rs).
- **The report**, in [`src/report.rs`](src/report.rs), and its page, in [`src/report.html`](src/report.html).
- **The outline of a song for drawing it**, in [`src/report.rs`](src/report.rs). A candidate for `scriptorium-codec`: see
  [Gaps](#gaps).

To build it step by step, read the [tutorial](TUTORIAL.md).

## Run it

From the repository root (see the [root README](../../README.md) for what to install):

```sh
cargo run --release -p mastering-command-line -- --demo out             # three songs of its own
cargo run --release -p mastering-command-line -- songs out              # your folder
cargo run --release -p mastering-command-line -- songs out --target soft --album
cargo run --release -p mastering-command-line -- songs out --loudness -12 --peak -1.5 --limit 4
cargo run --release -p mastering-command-line -- --self-test
```

Then open `report.html` in the new folder (with `--demo`, in `out/mastered`). It is one file that works from the disk,
beside your songs. Click into a wave to play from there. The dashed lines are the highest peak you allowed.

```text
song                       loudness (LUFS)     range (LU)      true peak (dBTP)    gain   limited
1 A soft guitar.wav        -32.2 -> -14.0        5.0 -> 5.0    -21.2 -> -3.1         18.2     0.0
2 Guitar and a knock.wav   -22.9 -> -17.5        5.9 -> 5.0     -1.0 -> -1.0          6.0     6.0   held back by the limiter
3 The loud band.wav         -5.4 -> -14.0        1.1 -> 1.1      2.4 -> -6.3         -8.6     0.0
```

A song that cannot be read is named with the reason, the others are mastered all the same, and the program ends with 1.
A song that is already in the new folder is not written over unless you say `--replace`. The report of an earlier run is not
either: the next one is `report-2.html`, and the last line of the output names it.

### Your own targets

`--print-targets` prints the built-in list. Save it, change it, and give it with `--targets my.txt --target <name>`:

```text
# name      loudness (LUFS)   highest true peak (dBTP)
strong      -14               -1
```

The names say how it sounds, not where it goes. A service that takes your songs says on its own page which loudness it
wants and what it does with other songs. Look there, and put its numbers into your list.

## How it works

```text
song ──► gain ──► limiter ──► meters ──► both numbers right? ──► yes: once more, into the file
          ▲          ▲                         │
          └──────────┴──── corrected ◄──────── no
```

1. **Measure.** The whole song goes through a loudness meter and a true-peak meter.
2. **A first guess.** The gain is what is missing to the target. The ceiling is the highest peak you allowed.
3. **Run and correct.** The limiter makes a song softer than the gain alone would, so the gain goes up by what is still
   missing. It holds the samples under the ceiling, but the wave between two samples can go a little higher. Then the
   ceiling comes down by as much. The three demo songs need one to three rounds.
4. **Write.** The song goes through once more with the settings that were found, and this time it is kept.

| File | What it holds | Crates |
| --- | --- | --- |
| [`src/sound.rs`](src/sound.rs) | A song in memory, and the file that grows block by block | `scriptorium-codec` |
| [`src/target.rs`](src/target.rs) | The targets and how their list is read | |
| [`src/master.rs`](src/master.rs) | The chain, the measuring, and the search for the settings | `cantrips` |
| [`src/report.rs`](src/report.rs), [`src/report.html`](src/report.html) | The table and the page | |
| [`src/demo.rs`](src/demo.rs) | Three songs to begin with | `scriptorium-codec` (as files) |
| [`src/selftest.rs`](src/selftest.rs) | The headless checks | `blueprint-testkit` |
| [`src/main.rs`](src/main.rs) | The command line and the files | |

### Three decisions worth copying

**The result is measured, not worked out.** What the report says about a new song is what the meters said about the very
samples that go into the file.

**A limiter gets a limit.** Any song can be made as loud as any number if the limiter may do anything. So the app says how
far it may go, and tells you when that was not enough. The choice is then yours.

**A frame stays where it is.** The limiter looks 5 ms ahead, so it gives everything 5 ms late. The app takes that out
again: a mastered song fits under the video or the stems it was made with.

## The self-test

`--self-test` masters the three songs and several test sounds, and checks what came out. It prints one line per check and
exits 0 only if all pass. `cargo test` runs it too.

**Its role among the blueprints:** this one tests the join between a file reader, the meters, a limiter and a file writer, on whole
files and on damaged ones. What was written is read again and measured again. No other blueprint tests that.

| Scenario | What it proves |
| --- | --- |
| Meters | A tone of known loudness reads right to 0.1 LU, and a peak between two samples is seen. |
| Gain alone | A song that needs no limiting is the song times the gain, bit for bit, frame for frame. |
| Songs | Each demo song to each target: written as a file, read again, right to 0.05 LU and under the peak. |
| The knock | One loud knock is turned down. Up to it, the music is exactly as without a limiter, and two seconds later within 60 dB. |
| Held back | With 1 dB allowed the limiter does no more than 1 dB, and the song is said to be softer. |
| Album | The songs stay as far apart as they were, to 0.1 LU. |
| Left alone | Silence and a third of a second of sound come out as they went in. A limiter with nothing to do changes nothing. |
| Other files | Mono, and 22.05, 44.1 and 96 kHz. |
| Refused | Six channels, an empty file, and a file that is no song, each with its reason. |
| Damaged | 482 files, cut short or with one wrong byte in the header: each is read as far as it goes, or refused. |
| Too loud | **The deliberate break:** the limiter is set half a decibel too high, and the check of the peak has to notice. |

## Gaps

What this app needed and does not have. The first part is for the crates' owners, the second is the app's own limits.

| Gap | What the app does instead |
| --- | --- |
| The limiter in `cantrips` holds the samples under its ceiling, not the wave between them. | It measures the true peak and lowers the ceiling until that is right. |
| The true-peak meter can read up to 0.4 dB low, as its documentation says. | Nothing. Leave that much room if somebody measures after you. |
| `scriptorium-codec` 0.1.0 reads WAV and AIFF, not FLAC, MP3 or AAC. | Other files in the folder are passed over. |
| `scriptorium-codec` writes 16 and 24 bits without dither. | Nothing. Each sample is the nearest step. |
| No published crate gives the outline of a file for drawing. | `Outline` in `report.rs`. |

- Loudness and limiting only: no equalizer, no compressor, no stereo width. It brings a finished mix to a level.
- Mono and stereo. More channels are refused.
- A song is held in memory whole, at four bytes a sample: about 23 MB a minute in stereo at 48 kHz.
- Tags and pictures in a file are not carried over.
- Some browsers cannot play an AIFF file, so the page cannot play "before" there. It says so.
