# Build an unbreakable sketchpad in eleven steps

At the end you have a tune that plays while you change it, and that nothing can take away from you. Each step adds one
component or one idea, and ends with something to see or hear.

The code is the app's own, cut to the lines that matter; `// …` stands for lines left out. The commands run the finished
app, so you need not type the code to try a step. The [root README](../../README.md) says what to install.

The words used here: a **frame** is one sample of every channel, 48 000 of them a second on most devices. The
**callback** is the function the audio device calls whenever it needs the next few hundred frames. A **log** is a file
that is only ever added to. A **commit** makes several changes on the disk last together, or none of them.

## Before the first component: everything is an edit

Do not begin with the tune. Begin with what the user does to it: put a note, clear, change the tempo. The tune is what the
edits make. If you keep them all, you have kept the tune, and the whole way to it.

Undo is an edit too. That is the idea this app stands on.

From [`src/tune.rs`](src/tune.rs):

```rust
Edit::Undo if self.now > 0 => {
    self.now -= 1;
    return true;
}
```

**See it.**

```sh
cargo run --release -p unbreakable-sketchpad -- --tune step --line "a-d-g" --line "clear" --line "undo"
```

## Step 1: a folder that is always whole

Component: [`tapestry-store`](https://crates.io/crates/tapestry-store), a project folder that survives a crash.

A save has two parts. The edit goes into the log at once. Then a commit makes the log and the tune's file last, both in
one. If the power goes before the commit is done, the folder opens as it was before. If it goes after, as it is now.

From [`src/keep.rs`](src/keep.rs):

```rust
commit
    .write_file(tune_file()?, page.into_bytes())
    .commit_log(log, last);
store.commit(commit).map_err(|e| e.to_string())?;
self.safe = self.written;
```

The last line is the rule of the whole app: **nothing is called safe before the commit has come back.**

**See it.** Afterwards the folder `step` holds `tune.txt`, which you can read, and `logs/edits.log` with a line for each
edit:

```sh
cargo run --release -p unbreakable-sketchpad -- --tune step --line "2 h-g-f-d"
```

## Step 2: opening is doing it all again

Component: [`tapestry-store`](https://crates.io/crates/tapestry-store), its log.

On opening, the edits are read from the log and done once more. Those that were committed come first. After them there can
be some that were written when the program was cut off, before their commit. They are whole lines, so they count as well.

From [`src/keep.rs`](src/keep.rs):

```rust
for record in store.uncommitted(&log).map_err(|e| e.to_string())? {
    edits.push(read(&record.payload)?);
}
```

**See it.** Undo works in the next run of the program, although the note is from the one before:

```sh
cargo run --release -p unbreakable-sketchpad -- --tune step --line "undo"
```

## Step 3: pull the plug

Component: [`tapestry-store`](https://crates.io/crates/tapestry-store), its door to the disk.

How do you try whether it is true? Not by closing the window: a program that is closed has time to tidy up. It has to
end in the middle of a save.

Everything that the store changes on a disk goes through one trait, `Io`. So put your own disk before the real one, count
the steps, and end the program at one of them.

From [`src/plug.rs`](src/plug.rs):

```rust
fn rename(&self, from: &RawPath, to: &RawPath) -> io::Result<()> {
    self.plug.step();
    self.io.rename(from, to)
}
```

**See it.** `!` picks the step by chance. Do it as often as you like, and look at the tune after each time:

```sh
cargo run --release -p unbreakable-sketchpad -- --tune step --line "3 k" --line "!"
cargo run --release -p unbreakable-sketchpad -- --tune step --line "list"
```

## Step 4: every step, and a worse disk

Component: [`tapestry-store`](https://crates.io/crates/tapestry-store), its simulated disk.

A killed program is not a power cut. When the power goes, the disk also forgets what it had only promised to write. The
store has a simulated disk that does exactly that: it stops at every step, and loses what was not yet flushed in one way
after the other.

What is left has to be opened, and compared with what the user was told by then.

From [`src/selftest.rs`](src/selftest.rs):

```rust
let (mut book, found) = Book::open(simulated(disk))?;
whole(&found, &edits, safe)?;
```

**See it.** The first line of the self-test says how many different disks were opened. The second one calls an edit safe a
moment too early, on purpose, and the test finds it:

```sh
cargo run --release -p unbreakable-sketchpad -- --self-test
```

## Step 5: a thread that keeps

Component: [`tapestry-store`](https://crates.io/crates/tapestry-store), its commit, away from the hand and the sound.

A commit waits for the disk, for some milliseconds or for a second. Neither the hand nor the sound may wait with it. So it
has a thread of its own. Whatever comes while one save runs goes into the next one, all in one.

From [`src/keep.rs`](src/keep.rs):

```rust
Ok(edit) => all.push(edit),
// …
all.extend(arrive.try_iter());
```

If a save fails, the thread keeps the edits, says why, and tries again. It then looks first at what the disk really has.

**See it.** Four edits, and the last line says that all are safe. The check "a full disk" is about this step too:

```sh
cargo run --release -p unbreakable-sketchpad -- --tune step --line "a" --line "undo" --line "redo" --line "tempo 90"
```

## Step 6: the beat

Component: [`aethergate`](https://crates.io/crates/aethergate), the audio callback.

The callback has its own copy of the tune, and no idea of files. It counts in whole numbers: a frame is `tempo` long, and
a step is `rate * 15`. So a loop that has gone round a hundred times still begins on its frame.

From [`src/play.rs`](src/play.rs):

```rust
let now = (self.at / step) as usize;
if self.begun != Some(now) {
    self.begun = Some(now);
    self.strike(self.tune.steps[now]);
}
self.at = (self.at + tempo) % round;
```

**See it.** The check "every note on its beat" is about this step:

```sh
cargo run --release -p unbreakable-sketchpad -- --self-test
```

## Step 7: another tune while it plays

Component: [`runecraft-core`](https://crates.io/crates/runecraft-core), parts for the audio thread.

The tune changes on your thread and is played on another. A lock could make the callback wait. The queue has none, and a
tune is a small value that is copied, so nothing has to be freed over there.

From [`src/play.rs`](src/play.rs):

```rust
while let Some(said) = self.hear.pop() {
    self.tune = said.tune;
```

**See it.** The check "played while it saves" changes the tune 200 times this way:

```sh
cargo run --release -p unbreakable-sketchpad -- --self-test
```

## Step 8: a full hand

Component: [`cantrips`](https://crates.io/crates/cantrips), its limiter.

Eight keys at once are eight times as loud as one. The limiter turns that down before it can distort, and leaves a single
note as it is.

From [`src/play.rs`](src/play.rs):

```rust
.limiter
.process(&mut [&mut self.mono[..frames]])
```

**See it.** The line that is printed says how loud the loudest moment is. It stays below 1:

```sh
cargo run --release -p unbreakable-sketchpad -- --tune full --line "1 asdfghjk" --line "1 kjhgfdsa" --render step.wav
```

## Step 9: tap into it

Component: [`aethergate-cpal`](https://crates.io/crates/aethergate-cpal), loudspeakers on a computer.

From [`src/main.rs`](src/main.rs):

```rust
let stream = CpalHost::new()
    .open(&OpenRequest::new(Direction::Output), process)
```

You tap to what you hear, and that was computed a little earlier: the device says how much. The note belongs to the step
nearest to what is at your ear. If that step has begun already, the note sounds at once. If not, it sounds with it.

From [`src/play.rs`](src/play.rs):

```rust
let heard = self.at + round - (self.late * tempo) % round;
```

**Hear it.** Tap `a`, `d`, `g` with Enter, wait for the word `safe`, type `!`, and start it again:

```sh
cargo run --release -p unbreakable-sketchpad -- --tune step
```

## Step 10: a guard for the audio thread

Component: [`runecraft-rt`](https://crates.io/crates/runecraft-rt), a guard for the audio thread.

A callback that asks the system for memory can be made to wait, and then the sound crackles. With the guard installed, the
program stops at once if the callback ever does it.

From [`src/main.rs`](src/main.rs):

```rust
#[global_allocator]
static GUARD: runecraft_rt::alloc_guard::GuardedAlloc = runecraft_rt::alloc_guard::GuardedAlloc;
```

**See it.** The self-test marks each block it renders as a callback:

```sh
cargo run --release -p unbreakable-sketchpad -- --self-test
```

## Step 11: an audio file

Component: [`scriptorium-codec`](https://crates.io/crates/scriptorium-codec), audio files.

From [`src/main.rs`](src/main.rs):

```rust
scriptorium_codec::encode_wav(&[&sound], RATE, scriptorium_codec::SampleFormat::I24)
```

**Hear it.**

```sh
cargo run --release -p unbreakable-sketchpad -- --tune step --line "3 a-d-g-k-g-d-a" --render step.wav --replace
```

## Where to go from here

- **Your own document.** Change [`src/tune.rs`](src/tune.rs) and leave the rest: any program whose changes fit into a line
  of text can be kept like this.
- **Recordings.** The store also keeps big files, each under the name of its own contents, and commits them with the rest.
