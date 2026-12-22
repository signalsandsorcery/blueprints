# Notes for agents and contributors

This repository holds small complete apps ("blueprints") built from the Signals & Sorcery crates on crates.io.

## Rules

- **Published crates only.** Never add a `path` or `git` dependency on another repository. Versions go in the
  root `Cargo.toml` under `[workspace.dependencies]`. CI fails if `Cargo.lock` names any source but crates.io.
- **No `unsafe`.** The workspace forbids it.
- **The audio callback never allocates, locks, waits or prints.** Each app installs `runecraft-rt`'s guarded
  allocator, so a callback that allocates stops the program. Build what the callback needs in
  `Process::prepare`, and move data between threads with `runecraft_core::handoff::ring`.
- **One owner for each fact.** The device owns the sample rate. The audio side owns the frame count. The
  sequencer owns which frame a tick sounds on. Do not compute any of these in a second place.
- **A blueprint proves itself.** New behaviour gets a check in the blueprint's `--self-test`, built from
  `crates/blueprint-testkit`. Prefer a null test against a reference made by the simplest means possible.
- **Write a gap down.** If the crates do not give what a blueprint needs, add it to the "Gaps" section of the
  blueprint's README. Do not copy code out of a crate to get around it.

## Before you push

```sh
cargo fmt --all -- --check
cargo clippy --workspace --all-targets --locked -- -D warnings
RUSTDOCFLAGS="-D warnings" cargo doc --workspace --no-deps --locked
cargo test --workspace --locked
cargo run --release --locked -p all-platform-drum-machine -- --self-test
```

## Adding a blueprint

1. Make `blueprints/NN-short-name/` with a library, a binary and a README, and add it to the workspace members.
2. Keep platform code (a terminal, a window, a device) in the binary. The library must run with no device.
3. Add `--self-test`, and a `tests/selftest.rs` with `harness = false` so `cargo test` runs it too.
4. Add a row to the table in the root README.
