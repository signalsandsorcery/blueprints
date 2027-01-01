# Blueprints ahead of a release

The blueprints in this folder work, and each proves itself like every other. They are here, and not in
[`blueprints/`](../blueprints/), for one reason: each needs a Signals & Sorcery component that is public but not yet
released on crates.io. So this folder is a workspace of its own, and it names those components by a commit.

| Blueprint | What it is | What it waits for |
| --- | --- | --- |
| [09: plug-in host](09-plugin-host/) | Open one VST3 plug-in, or on macOS an Audio Unit, play it, see its window, and keep its sound in a file. When it crashes, the program goes on and brings it back. In a terminal. [Tutorial](09-plugin-host/TUTORIAL.md) | `summoner-scan` on crates.io, and Summoner 0.4.3 |
| [22: plug-in clinic](22-plugin-clinic/) | Name a folder, and every plug-in in it is opened, played, saved and loaded in a process of its own. One line says how each one does: good, slow, silent, forgetful, or crashed. In a terminal. [Tutorial](22-plugin-clinic/TUTORIAL.md) | The same as 09 |
| [34: song from text](34-song-from-text/) | Write a tune as a few lines of text and get a song: scenes, an order, and a transition for every way from one scene to another, with nothing cut off. A mistake is named with its line and column. In a terminal and in a web page. [Tutorial](34-song-from-text/TUTORIAL.md) | `cantrips-synth`, `runepact-writer`, `runepact-reader` and `minstrel-engine` on crates.io |
| [36: tracks from disk](36-tracks-from-disk/) | Up to 24 recordings of an hour each, played from the disk together. Go anywhere and all come in on the same frame. When the disk is late, nothing clicks and nobody slips. A web page and a terminal app. [Tutorial](36-tracks-from-disk/TUTORIAL.md) | `scriptorium-stream` on crates.io |
| [38: unbreakable recorder](38-unbreakable-recorder/) | Record, pull the plug, start it again: the take is there. It says all the time which second can no longer be lost, and at most one is at risk. A slow disk is waited out for ten seconds. In a terminal, with an input that sings, so that no microphone is needed to try it. [Tutorial](38-unbreakable-recorder/TUTORIAL.md) | `scriptorium-record` on crates.io |
| [39: headless song player](39-headless-sasplay-player/) | Plays a folder of `.sasplay` songs on a small computer with no screen, with the songs' own transitions. Pull the power out and put it back: it goes on with the same song, in the same scene. In a terminal, or started with the computer. [Tutorial](39-headless-sasplay-player/TUTORIAL.md) | `minstrel-engine` on crates.io, and for its test what 34 waits for |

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
