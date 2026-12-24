# Build a song inspector in six steps

Each step adds one thing and ends with something you can see. The code is the app's own, cut to the lines that matter;
`// …` stands for lines left out. Run the commands from the folder [`next/`](../). The [root README](../../README.md) says
what to install.

The words used here: a **song** is a `.sasplay` file that Signals & Sorcery Studio has published. A **scene** is a part
of it that can repeat. A **transition** is the sound between two scenes, or between a scene and silence. A **frame** is one
sample of every channel, and a song has 48,000 of them to a second.

There is one component, and every step uses a little more of it.

## Step 1: open a song

Component: [`runepact-reader`](https://github.com/signalsandsorcery/runepact-contract/tree/61b87ff153e4f9a8647f91ee668c33839cdb4c25/crates/runepact-reader), which reads a song.

`open` takes the bytes of the whole file. It checks the archive, every hash and every transition, and decodes every sound.
Then it gives back a song, or a refusal. There is nothing in between: a song that it gives back can be played.
The program asks for the file's size first, and does not read one that is over the reader's limit.

From [`src/main.rs`](src/main.rs):

```rust
let bytes = std::fs::read(&path).map_err(problem)?;
open(&bytes)
```

**See it.** The example song, which is made from generated tones:

```sh
cargo run --release -p song-inspector -- 21-song-inspector/web/page/example.sasplay
```

## Step 2: a song that will not play

Component: [`runepact-reader`](https://github.com/signalsandsorcery/runepact-contract/tree/61b87ff153e4f9a8647f91ee668c33839cdb4c25/crates/runepact-reader).

A refusal names one code, such as `CHUNK_HASH_MISMATCH`. The codes are the same in every reader of the format, so a
program can act on them. The message beside it is for a log.

From [`src/report.rs`](src/report.rs):

```rust
match refusal.code {
    Some(code) => format!(
        "{name} will not play: {}\n{}\n",
        code.as_str(),
        refusal.message
    ),
```

A script asks no more than the exit status. From [`src/main.rs`](src/main.rs):

```rust
Ok(i32::from(opened.is_err()))
```

**Try it.** The self-test changes one bit of the example, at 240 places, and cuts the file short. Every copy is refused:

```sh
cargo run --release -p song-inspector -- --self-test
```

## Step 3: every transition

Component: [`runepact-reader`](https://github.com/signalsandsorcery/runepact-contract/tree/61b87ff153e4f9a8647f91ee668c33839cdb4c25/crates/runepact-reader).

A song answers one question about transitions: what lies between these two ends? An end is a scene, or silence. So the
inspector asks for every pair. It also marks the ones that are heard when the song plays by itself, in its order.

From [`src/lib.rs`](src/lib.rs):

```rust
let join = song.join(from, to)?;
let heard = route.contains(&(from, to));
```

**See it.** The example has six, and three of them are heard:

```sh
cargo run --release -p song-inspector -- 21-song-inspector/web/page/example.sasplay
```

## Step 4: how loud

Component: [`runepact-reader`](https://github.com/signalsandsorcery/runepact-contract/tree/61b87ff153e4f9a8647f91ee668c33839cdb4c25/crates/runepact-reader).

The reader gives every sound as plain numbers: 16 bits, left and right in turn. The loudest of them is the peak. The
root of the mean of their squares is the average level.

From [`src/lib.rs`](src/lib.rs):

```rust
let size = |sample: &i16| u64::from(sample.unsigned_abs());
let peak = samples.iter().map(size).max().unwrap_or(0);
```

A picture of the wave needs fewer numbers than the sound has: for each part, the lowest sample and the highest.

From [`src/lib.rs`](src/lib.rs):

```rust
let part = &samples[2 * start(point)..2 * start(point + 1)];
let low = part.iter().copied().min().unwrap_or(0);
let high = part.iter().copied().max().unwrap_or(0);
```

**See it.** The columns LOUDEST and AVERAGE:

```sh
cargo run --release -p song-inspector -- 21-song-inspector/web/page/example.sasplay
```

## Step 5: for another program

Component: [`runepact-reader`](https://github.com/signalsandsorcery/runepact-contract/tree/61b87ff153e4f9a8647f91ee668c33839cdb4c25/crates/runepact-reader).

`--json` prints everything as one line of JSON, or the refusal with its code. The text is written by hand. A song's names
are its maker's, so they are put between quotes with care.

From [`src/json.rs`](src/json.rs):

```rust
'"' => out.push_str("\\\""),
'\\' => out.push_str("\\\\"),
```

**Try it.**

```sh
cargo run --release -p song-inspector -- 21-song-inspector/web/page/example.sasplay --json
```

## Step 6: in a browser

Component: [`runepact-reader`](https://github.com/signalsandsorcery/runepact-contract/tree/61b87ff153e4f9a8647f91ee668c33839cdb4c25/crates/runepact-reader).

The page gets the same crate as WebAssembly, behind four calls: room for the file, open it, where the answer is, and the
wave of one sound. A browser gives less memory than a computer. Running out of it in the middle of a song would stop the
module. So the module asks for the memory first, and reads only if it got it.

From [`web/src/lib.rs`](web/src/lib.rs):

```rust
if !have(4 * frames + BESIDE) {
    let message = "this page did not get the memory for a song of this length";
    return Err(over.unwrap_or_else(|| too_large(message.into())));
}
```

**Try it.** Build the page, open it, and drop a song on it:

```sh
cargo run --release -p song-inspector-web
```
