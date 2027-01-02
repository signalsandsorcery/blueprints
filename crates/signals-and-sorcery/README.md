# signals-and-sorcery

**One dependency for building audio apps in Rust: audio processors, a timeline, interactive music, sound output and checks for
tests, in versions that work together.**

Part of [Signals & Sorcery](https://signalsandsorcery.com/), a platform for creating and playing interactive music. Each crate in it
also works on its own; the [components page](https://signalsandsorcery.com/components/) describes them all.

```sh
cargo add signals-and-sorcery --features testkit
```

You need [Rust](https://rustup.rs) 1.99.1 or later. On Linux, sound output also needs `sudo apt install libasound2-dev pkg-config`.

## Features

Only what you name is built. Each feature opens a module with whole crates in it: `signals_and_sorcery::dsp::cantrips` is the
crate [`cantrips`](https://docs.rs/cantrips).

| Feature | For | Crates |
|---|---|---|
| `dsp` (on by default) | Gain, equaliser, compressor, limiter, reverb, sampler, and a kit for a synthesizer | `cantrips`, `cantrips-synth` |
| `daw` | A project, its timeline, a graph of processors, audio and MIDI files, plug-ins | `grimoire-core`, `leyline-audio-graph`, `leyline-notes`, `orrery-time`, `procession`, `scriptorium-codec`, `scriptorium-midi`, `tapestry-store`, `summoner` and its three companions |
| `player` | The song file, the way through its scenes, sound output | `aethergate`, `aethergate-cpal`, `orrery-time`, `runepact`, `runepact-reader`, `scriptorium-codec`, `wayfinder-music` |
| `wasm` | Sound output in a browser | `aethergate`, `aethergate-web` |
| `testkit` | Checks for sound that nobody has to listen to | none |

Plug-ins (`summoner`) and sound output through the system (`aethergate-cpal`) are there on macOS, Linux and Windows. In a browser the
rest of `daw` and `player` stays. Two crates have a shorter name in code: `leyline-audio-graph` is `leyline`, and
`wayfinder-music` is `wayfinder`.

The finished player, [Minstrel](https://github.com/signalsandsorcery/minstrel-audio-player), is not on crates.io yet, so `player` holds the parts
to build one.

## Prove a sound without listening

A test or a coding agent cannot hear. It can render without a device and check what came out:

```rust,ignore
use signals_and_sorcery::dsp::cantrips::limiter::{Limiter, LimiterConfig};
use signals_and_sorcery::testkit::{Report, check_ceiling};

let mut limiter = Limiter::new(48_000, 2, LimiterConfig::SAFETY)?;
limiter.process(&mut [&mut left[..], &mut right[..]])?;

let mut report = Report::new();
report.check("never above the ceiling", check_ceiling(&left, limiter.ceiling()));
print!("{}", report.render());
```

The whole program is [`examples/check_a_sound.rs`](https://github.com/signalsandsorcery/blueprints/blob/main/crates/signals-and-sorcery/examples/check_a_sound.rs).
The strongest check is `check_null`: subtract the simplest version of the sound from yours, and measure what is left.

## Apps to start from

The [blueprints](https://github.com/signalsandsorcery/blueprints) are small complete apps made from these crates, each with a tutorial. They are built and
tested with the same versions as this crate.

## From 0.1.0

0.1.0 could be built with `dsp` and `storage` only: `daw` and `player` named a crate wrongly and did not compile. In 0.2.0 the
features `storage` and `all` are gone, and `dsp` no longer brings the `runecraft` crates or `orrery-time`; add those on their own.

## License

[MIT](LICENSE)
