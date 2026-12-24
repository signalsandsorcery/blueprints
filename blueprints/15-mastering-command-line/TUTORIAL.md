# Build a mastering command line in four steps

Two of the steps add a component; the other two are the app's own. The code is the app's, cut to the lines that matter;
`// …` stands for lines left out. The commands run the finished app, so you need not type the code to hear a step. Run
them from the repository root. The [root README](../../README.md) says what to install.

The words used here: a **frame** is one sample of every channel. **Loudness** is how loud a whole song seems, in LUFS;
−14 is louder than −23. The **true peak** is the highest point of the wave, also between two samples, in dBTP.

## Step 1: read a song, write a song

Component: [`scriptorium-codec`](https://crates.io/crates/scriptorium-codec), audio files.

One call reads a WAV or AIFF file, whatever its samples look like, and gives a list of numbers for each channel:

From [`src/sound.rs`](src/sound.rs):

```rust
let file = decode(bytes, 2).map_err(|e| e.to_string())?;
```

The new song comes out of the limiter in blocks. A `WavStream` turns each into the bytes of a file:

From [`src/sound.rs`](src/sound.rs):

```rust
self.data.resize(from + bytes, 0);
self.stream
    .encode(block, &mut self.data[from..])
```

Make three songs to work with, and look into `out/songs`:

```sh
cargo run --release -p mastering-command-line -- --demo out --replace
```

## Step 2: measure it and hold its peaks

Component: [`cantrips`](https://crates.io/crates/cantrips), meters and a limiter.

The loudness meter and the true-peak meter take the song block by block:

From [`src/master.rs`](src/master.rs):

```rust
loudness.process(&ready).map_err(|e| e.to_string())?;
peaks.process(&ready).map_err(|e| e.to_string())?;
```

The limiter sits before them. It sees a peak 5 ms before it comes, so it can turn down smoothly:

From [`src/master.rs`](src/master.rs):

```rust
let config = LimiterConfig {
    ceiling_db,
    release_ms: RELEASE_MS,
    look_ahead_ms: LOOK_AHEAD_MS,
    ..LimiterConfig::SAFETY
};
```

What it gives is late by those 5 ms. The first block is cut by as much, and nobody has to know:

From [`src/master.rs`](src/master.rs):

```rust
let ready: Vec<&[f32]> = block
    .iter()
    .map(|c| &c[late.saturating_sub(from).min(frames)..frames])
    .collect();
```

Hear a lot of limiting. Open `out/mastered/report.html`, play the third song, and switch between before and after:

```sh
cargo run --release -p mastering-command-line -- --demo out --replace --loudness -8 --limit 12
```

## The app's own part: ask, listen, correct

How loud a song is after a limiter depends on the song. So the app does what a person would do: it sets the gain, listens to
the whole song, and corrects. If the wave went over the peak between two samples, the ceiling comes down:

From [`src/master.rs`](src/master.rs):

```rust
let over = after.peak - target.peak;
if over > 0.0 {
    ceiling -= over + 0.01;
    continue;
}
```

If the song is still too soft, the gain goes up by what is missing:

From [`src/master.rs`](src/master.rs):

```rust
gain += missing;
```

There is an end to it. Before each round the gain is held to what the limiter is allowed to take away again:

From [`src/master.rs`](src/master.rs):

```rust
let most = most_gain(largest, ceiling, most_limited);
let held = gain >= most;
gain = gain.min(most);
```

Ask for too much, and read in the table which song was held back:

```sh
cargo run --release -p mastering-command-line -- --demo out --replace --target dense --limit 2
```

## The app's own part: before and after, fairly

The louder of two versions nearly always seems the better one. So the page turns the louder one down by the difference
before it plays, and what is left is what mastering did to the sound. The difference is written beside each song:

From [`src/report.rs`](src/report.rs):

```rust
let louder = match (after.loudness - before.loudness).is_finite() {
    true => after.loudness - before.loudness,
    false => 0.0,
};
```

Now your own songs:

```sh
cargo run --release -p mastering-command-line -- songs out
```
