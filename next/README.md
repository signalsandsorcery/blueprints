# Blueprints ahead of a release

The blueprints in this folder work, and each proves itself like every other. They are here, and not in
[`blueprints/`](../blueprints/), for one reason: each needs a Signals & Sorcery component that is public but not yet
released on crates.io. So this folder is a workspace of its own, and it names those components by a commit.

| Blueprint | What it is | What it waits for |
| --- | --- | --- |
| [04: slow-downer](04-slow-downer/) | Slow a song down and keep its pitch, or change its pitch and keep its speed. Drag across the hard part and it repeats, a little faster each time. In a web page and in a terminal. [Tutorial](04-slow-downer/TUTORIAL.md) | `cantrips` with its time-stretch, on crates.io |
| [07: looper](07-looper/) | Play a few notes and they come round again. Play over them, layer on layer, and take the last one off while it sounds. A layer stays on its sample for a thousand rounds. In a browser and in a terminal. [Tutorial](07-looper/TUTORIAL.md) | `cantrips-synth` on crates.io |
| [08: pedalboard](08-pedalboard/) | Four guitar pedals that change places while they sound: squeeze, drive, tone and echo. Hear what their order does to a riff or to your own recording. In a terminal and in a web page. [Tutorial](08-pedalboard/TUTORIAL.md) | `cantrips` with its drive and its equalizer, on crates.io |
| [09: plug-in host](09-plugin-host/) | Open one VST3 plug-in, or on macOS an Audio Unit, play it, see its window, and keep its sound in a file. When it crashes, the program goes on and brings it back. In a terminal. [Tutorial](09-plugin-host/TUTORIAL.md) | `summoner-scan` on crates.io, and Summoner 0.4.3 |
| [19: patch bay](19-patch-bay/) | Oscillators, filters and echoes that you join with cables while they sound. No click, no stop, and a circle is refused in words. In a terminal and in a web page. [Tutorial](19-patch-bay/TUTORIAL.md) | `cantrips-synth`, the synth kit, and `leyline` with its `would_cut`, on crates.io |
| [20: demo tape](20-demo-tape/) | Record over a beat of four bars: one bar counts in, three takes, choose one, mix it, save a WAV file. A take lies where it was heard, to the frame, and input that is lost is silence of the same length. In a terminal and in a web page. [Tutorial](20-demo-tape/TUTORIAL.md) | Aethergate with `align`, which lines a recording up with what was heard, on crates.io |
| [21: song inspector](21-song-inspector/) | Open a song that Studio has published: its scenes, transitions, lengths and levels, or the reason why it will not play. One changed bit is found. In a terminal and in a web page. [Tutorial](21-song-inspector/TUTORIAL.md) | `runepact-reader`, which reads `.sasplay` songs, on crates.io |
| [22: plug-in clinic](22-plugin-clinic/) | Name a folder, and every plug-in in it is opened, played, saved and loaded in a process of its own. One line says how each one does: good, slow, silent, forgetful, or crashed. In a terminal. [Tutorial](22-plugin-clinic/TUTORIAL.md) | The same as 09 |
| [26: piano roll](26-piano-roll/) | Draw notes, hear them, and change them while they sound. A drag is one step for Undo, and no key ever hangs. In a terminal and in a web page. [Tutorial](26-piano-roll/TUTORIAL.md) | `scriptorium-midi`, which reads and writes MIDI files, on crates.io |
| [28: mixer](28-mixer/) | Eight tracks in a loop, each with a fader, pan, mute, solo and an effect that can be exchanged while it plays, an echo, a room, and meters. In a terminal and in a web page. [Tutorial](28-mixer/TUTORIAL.md) | the reverb in `cantrips` |
| [29: arranger](29-arranger/) | Place sounds on a timeline, move, cut and repeat them, and pull one over the other so that they fade into each other, all while it plays. In a terminal and in a web page. [Tutorial](29-arranger/TUTORIAL.md) | `cantrips` with its clips, on crates.io |
| [30: clip launcher](30-clip-launcher/) | A grid of loops. Press one while the others play, and it begins on the next bar, to the frame. A whole row starts with one press. In a browser and in a terminal. [Tutorial](30-clip-launcher/TUTORIAL.md) | `cantrips` with its clips, on crates.io |
| [31: automation](31-automation/) | A loop, and curves that move its level, filter, pan and echo: steps, straight lines and bent ones, exact to the frame at any tempo. A hand on a knob takes over, and nothing clicks. In a terminal and in a web page. [Tutorial](31-automation/TUTORIAL.md) | `cantrips-synth`, the synth kit, on crates.io |
| [32: build your own synth](32-build-your-own-synth/) | A classic synthesizer: oscillator, noise, filter, envelope and LFO, seventeen controls, sixteen notes. Its one voice is fifty lines that you can change. In a terminal and in a web page. [Tutorial](32-build-your-own-synth/TUTORIAL.md) | `cantrips-synth`, the synth kit, on crates.io |
| [33: play it in](33-play-it-in/) | Play notes over a beat of four bars, hear them come round, and tighten their timing afterwards by as much as you like. A note lies where you heard it, and what you played is kept. A web page to play with your computer's keys, and a terminal app that takes key strokes from a file. [Tutorial](33-play-it-in/TUTORIAL.md) | Aethergate with `heard_at`, which says which frame was heard at a moment, and Orrery with its lines for notes, on crates.io |
| [34: song from text](34-song-from-text/) | Write a tune as a few lines of text and get a song: scenes, an order, and a transition for every way from one scene to another, with nothing cut off. A mistake is named with its line and column. In a terminal and in a web page. [Tutorial](34-song-from-text/TUTORIAL.md) | `cantrips-synth`, `runepact-writer`, `runepact-reader` and `minstrel-engine` on crates.io |
| [35: best take](35-best-take/) | Three takes of the same few bars under each other: swipe across the good part of each, and they become one while you listen. No cut makes a click, wherever it is. In a web page and in a terminal. [Tutorial](35-best-take/TUTORIAL.md) | `cantrips` with its join, on crates.io |
| [36: tracks from disk](36-tracks-from-disk/) | Up to 24 recordings of an hour each, played from the disk together. Go anywhere and all come in on the same frame. When the disk is late, nothing clicks and nobody slips. A web page and a terminal app. [Tutorial](36-tracks-from-disk/TUTORIAL.md) | `scriptorium-stream` on crates.io |
| [37: tempo track](37-tempo-track/) | Draw the tempo over eight bars, with holds, jumps and ramps. A bass line follows it on the frame, and a drum loop follows within 6 ms and keeps its pitch. Drop in a loop of your own. A web page, and a terminal program that writes the song to a file. [Tutorial](37-tempo-track/TUTORIAL.md) | `cantrips-synth`, the synth kit, on crates.io |
| [38: unbreakable recorder](38-unbreakable-recorder/) | Record, pull the plug, start it again: the take is there. It says all the time which second can no longer be lost, and at most one is at risk. A slow disk is waited out for ten seconds. In a terminal, with an input that sings, so that no microphone is needed to try it. [Tutorial](38-unbreakable-recorder/TUTORIAL.md) | `scriptorium-record` on crates.io |

## How it differs from `blueprints/`

- **A component that is not released is named by a commit** on the public main branch of its repository, in
  [`Cargo.toml`](Cargo.toml): a new crate under `[workspace.dependencies]`, a released crate with new parts under
  `[patch.crates-io]`, so that every crate in the build sees the same one. Never a branch name, never a path outside
  this repository.
- **One blueprint can be ahead of the others.** If only one needs the new part of a released component, it names the
  commit in its own `Cargo.toml` and in that of its `web/` crate, and the other blueprints stay on the release. Its
  formula gives that commit. `20-demo-tape` and `33-play-it-in` do so with Aethergate. They name the version beside the
  commit, because [`Cargo.toml`](Cargo.toml) gives the released Aethergate to whatever asks that repository for any
  version.
- **Everything else is the same**: versions from crates.io, no `unsafe`, the guarded audio callback, a `--self-test`,
  the formula, the tutorial, the gaps and `tests/docs.rs`. A formula in this folder gives the commit where a version
  would stand: ``[`name`](https://github.com/signalsandsorcery/<repository>/tree/<commit>) at `<its first seven letters>` ``,
  with the whole commit in the link. The tutorial's steps name it the same way.
- **It has its own lock file**, `next/Cargo.lock`. The root workspace does not see this folder, so the root's rule and
  its checks are unchanged.

## Run one

```sh
cd next
cargo run --release --locked -p <name> -- --self-test
```

## Before you push

```sh
cd next
cargo fmt --all -- --check
cargo clippy --workspace --all-targets --locked -- -D warnings
cargo test --workspace --locked
```

and each blueprint's `--self-test`.

## When the component is released

Move the folder to `blueprints/`, name the component by its version in the root `Cargo.toml`, take its lines out of
this folder's `Cargo.toml`, put its row into the root README's table and take it out of the table above.
