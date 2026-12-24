# Build a plug-in clinic in one step

This app is small, because [blueprint 09](../09-plugin-host/TUTORIAL.md) already opens a plug-in, plays it and keeps its
sound. Its library is used here as it is. The code is the app's own, cut to the lines that matter; `// …` stands for lines left
out. Run the commands from the folder `next/`.

The words used here: a **block** is the short stretch of sound that is asked for at once, 512 frames here. The **host
program** is Summoner's: it holds the plug-in, so that a crash ends it and not this app.

## First: plug-ins that are sick on purpose

You can't wait for a plug-in to crash. Blueprint 09's self-test has a stand-in for the host program, which is this same
program started a second time. One of its "plug-ins" crashes when it plays:

From [`src/selftest.rs`](src/selftest.rs):

```rust
let crashing = one(r#""crash-load":"1""#, true);
```

What went wrong comes back as a value, and the verdict adds where it happened:

From [`src/exam.rs`](src/exam.rs):

```rust
match trouble {
    Trouble::Crashed => Verdict::Crashed(step),
    Trouble::Hung => Verdict::Hung(step),
    Trouble::Other(why) => Verdict::Refused(step, why),
}
```

**See it.** The lines that begin with `stand-in` ran against it:

```sh
cargo run --release --locked -p plugin-clinic -- --self-test
```

## Step 1: does it sound, and in time

Component: [`cantrips`](https://crates.io/crates/cantrips), a meter.

One phrase through the plug-in tells three things: the loudest sample, whether every sample is a number, and how much of a
block's time the plug-in needs.

From [`src/exam.rs`](src/exam.rs):

```rust
[&sound.left, &sound.right].map(|side| cantrips::meter::peak_and_mean_square(side).0);
```

Then the app turns a knob, saves the sound, and looks for the knob in a new process:

From [`src/exam.rs`](src/exam.rs):

```rust
let mut second = Open::start(setup)?;
if load {
    second.ask(|host| host.set_sound(&sound, PATIENCE))?;
}
let now = second.stand(&knob)?;
```

`load` is false only once, in the self-test: it loses the sound on purpose, and the verdict then has to be "forgets".

**See it.** One line for each plug-in in your folder:

```sh
cargo run --release --locked -p plugin-clinic -- --host <summoner-host> <folder>
```
