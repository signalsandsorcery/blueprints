# Notes for agents and contributors

This repository holds small complete apps ("blueprints") built from the Signals & Sorcery crates on crates.io.

## Rules

- **Published crates only.** Never add a `path` or `git` dependency on another repository. Versions go in the
  root `Cargo.toml` under `[workspace.dependencies]`. CI fails if `Cargo.lock` names any source but crates.io.
- **`next/` is the one exception, and it is fenced.** A blueprint that needs a component not yet on crates.io goes
  into the workspace `next/`, which names that component by `git` and `rev` (a commit on the component's public main,
  never a branch). `next/README.md` has the rules. Nothing under `blueprints/` or `crates/` may depend on `next/`.
- **No `unsafe`.** The workspace forbids it. A crate built for the browser says `deny` instead, with one exception for
  its exported functions: Rust counts a fixed export name (`#[unsafe(no_mangle)]`) as unsafe code. It holds no
  `unsafe` block.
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

If you changed a web page, build it (`cargo run --release -p drum-machine-web`), open `test.html` from its `dist/` folder
in a browser and press the button. Then run `node tests/pages-fit.js`, which needs Node and Playwright.

## Adding a blueprint

1. Make `blueprints/NN-short-name/` with a library, a binary and a README, and add it to the workspace members.
2. Keep platform code (a terminal, a window, a device) in the binary. The library must run with no device.
3. Add `--self-test`, and a `tests/selftest.rs` with `harness = false` so `cargo test` runs it too.
4. Write the formula, the tutorial and the gaps as the root README says under "What every blueprint has", and add a
   `tests/docs.rs`. If you change code that a tutorial shows, that test tells you.
5. Add a row to the table in the root README.
6. A web page is a crate of its own in `web/` with a folder `page/`. `crates/blueprint-web` builds it into one HTML file
   and has the parts every page needs: starting the sound, running an engine in a worklet, and the clock of what is heard.
   A page that calls `fileBytes()`, `dropFiles()` or `saveFile()` gets the part for reading, taking or giving a file.
   Put `<!-- the formula -->` into its `index.html` where the README's formula goes.
