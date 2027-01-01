# Build a plug-in host in twelve steps

Each step adds one component and ends with something you can hear or see. The code is the app's own, cut to the lines that
matter; `// …` stands for lines left out. The commands run the finished app, so you need not type the code. Run them from
the folder `next/`. The steps whose command names a plug-in need Summoner's host program: the [README](README.md#run-it)
says how to build it. The others need neither a plug-in nor a sound card.

The words used here: a **callback** is a function the sound card calls whenever it needs the next stretch of sound, a
**block**. A **frame** is one sample of every channel. The **host program** is Summoner's: it holds the plug-in, and this app
talks to it.

## Step 1: a plug-in that needs no plug-in

Component: [`summoner-testkit`](https://github.com/signalsandsorcery/summoner-plugin-host/tree/515fbb026768d2ddaf844e771ee6767098d6a203/crates/summoner-testkit), a stand-in for the host program.

Start with something that always works. The stand-in speaks the same language as the real host program, but its plug-ins are
one line of arithmetic. Our own program becomes the stand-in when it is started with a certain environment variable, so there
is only one program to build:

From [`src/stand_in.rs`](src/stand_in.rs):

```rust
if std::env::var_os(ASK).is_some() {
    summoner_testkit::fake_host::main();
    std::process::exit(0);
}
```

**See it.** Every line that begins with `stand-in` ran against it:

```sh
cargo run --release --locked -p plugin-host -- --self-test
```

## Step 2: what is in the file

Component: [`summoner-scan`](https://github.com/signalsandsorcery/summoner-plugin-host/tree/515fbb026768d2ddaf844e771ee6767098d6a203/crates/summoner-scan), a look into a plug-in file.

A plug-in file is a stranger's program, and one file can hold several plug-ins. So another process opens it, with a time limit.
Whatever happens there, the answer is a value here.

From [`src/find.rs`](src/find.rs):

```rust
let report = ScanSupervisor::new(ScanConfig::new(host.into(), env)).scan(&scan, &mut NoList);
```

**See it.** The first line it prints is the plug-in's name and kind. Name a text file ending in `.vst3` and it says what is
wrong:

```sh
cargo run --release --locked -p plugin-host -- --host <summoner-host> <plug-in.vst3> --render phrase.wav
```

## Step 3: name the plug-in

Component: [`summoner-proto`](https://github.com/signalsandsorcery/summoner-plugin-host/tree/515fbb026768d2ddaf844e771ee6767098d6a203/crates/summoner-proto), the words both programs speak.

A VST3 plug-in is named by its file and its class id, 32 hexadecimal digits that the scan found. The reference is checked when
it is made, so a wrong one never reaches the host program.

From [`src/find.rs`](src/find.rs):

```rust
ScanClass::Vst3(c) => (
    c.categories.iter().any(|c| c == "Instrument"),
    PluginRef::vst3(&c.path, c.class_id.clone(), name.clone()),
),
```

**See it.** A file with several plug-ins lists them; `--number` chooses:

```sh
cargo run --release --locked -p plugin-host -- --host <summoner-host> <plug-in.vst3> --number 1 --render phrase.wav --replace
```

## Step 4: settings, and a small agreement

Component: [`runecraft-contracts`](https://crates.io/crates/runecraft-contracts), small agreements between crates.

Summoner needs three things: where the host program is, the sample rate, and how you want saved sounds summed up. A program with
many songs uses a checksum to store each sound once. This one says no:

From [`src/host.rs`](src/host.rs):

```rust
let mut config = Config::new(
    self.program.clone(),
    f64::from(self.rate),
    Arc::new(NoStateHash),
);
```

**See it.** Name a host program that does not exist, and the app tells you how to get one:

```sh
cargo run --release --locked -p plugin-host -- --host nowhere <plug-in.vst3>
```

## Step 5: open it, and hear what happens to it

Component: [`summoner`](https://github.com/signalsandsorcery/summoner-plugin-host/tree/515fbb026768d2ddaf844e771ee6767098d6a203/crates/summoner), the plug-in in a process of its own.

One call starts the host program. Then you send commands and read events. A chain is a row of plug-ins; ours has one.

From [`src/host.rs`](src/host.rs):

```rust
let bridge = Bridge::start(config, sender)
// …
let spec = ChainSpec::new(geometry, Role::Live, vec![Some(setup.plugin.clone())]);
```

A crash is an event like any other. Summoner starts the plug-in again by itself; the app only says so:

From [`src/host.rs`](src/host.rs):

```rust
DownReason::Crash => News::Crashed,
DownReason::Wedge | DownReason::Stall => News::Hung,
```

**See it.** The line `a crash is said, survived, and the sound returns` ends the host program in the middle of a phrase:

```sh
cargo run --release --locked -p plugin-host -- --self-test
```

## Step 6: one callback

Component: [`aethergate`](https://crates.io/crates/aethergate), the audio callback.

The player implements one trait. `prepare` is told the sample rate and the largest block, and takes its memory there.
`process` is the callback, and takes none.

From [`src/player.rs`](src/player.rs):

```rust
fn prepare(&mut self, granted: &Granted) {
    self.rate = granted.rate;
    self.left = vec![0.0; granted.max_frames_per_call as usize];
```

**See it.** In the self-test a thread calls the same player every ten milliseconds, with no sound card:

```sh
cargo run --release --locked -p plugin-host -- --self-test
```

## Step 7: notes into the callback

Component: [`runecraft-core`](https://crates.io/crates/runecraft-core), a queue with no lock.

The control thread puts notes in at one end, the callback takes them out at the other, and neither waits. A note says how many
frames it waits, so the callback keeps the time.

From [`src/player.rs`](src/player.rs):

```rust
let at = self.frame + u64::from(cue.wait);
let place = self.waiting.partition_point(|e| e.frame <= at);
self.waiting.insert(place, MidiEvent::new(at, cue.bytes));
```

**See it.** `the notes are held exactly as long as written` compares every sample with the list of notes:

```sh
cargo run --release --locked -p plugin-host -- --self-test
```

## Step 8: a block to the plug-in and back

Component: [`summoner-rt`](https://github.com/signalsandsorcery/summoner-plugin-host/tree/515fbb026768d2ddaf844e771ee6767098d6a203/crates/summoner-rt), block by block to the plug-in.

`visit` hands this block over and gives you the one before. When it handed one over, ring the bell, and the plug-in's thread
wakes. A plug-in that does not answer in time is silence, with a short fade.

From [`src/player.rs`](src/player.rs):

```rust
ring_group(
    &chain.link.page,
    usize::from(chain.link.group),
    end,
    counters,
);
```

**See it.** `notes in, sound out, and silence after the last note` goes this way:

```sh
cargo run --release --locked -p plugin-host -- --self-test
```

## Step 9: the sound card

Component: [`aethergate-cpal`](https://crates.io/crates/aethergate-cpal), loudspeakers.

The player from step 6 goes into the default output as it is.

From [`src/main.rs`](src/main.rs):

```rust
let card = CpalHost::new()
    .open(&OpenRequest::new(Direction::Output), Box::new(player))
```

**Hear it.** The phrase plays as soon as the plug-in is ready. Then type `asdf`, `window`, `save mine.sound`:

```sh
cargo run --release --locked -p plugin-host -- --host <summoner-host> <plug-in.vst3>
```

## Step 10: a guard for the callback

Component: [`runecraft-rt`](https://crates.io/crates/runecraft-rt), a guard for the audio thread.

Asking for memory in a callback works for weeks and then clicks. With this line the program stops at once if it ever happens:

From [`src/main.rs`](src/main.rs):

```rust
#[global_allocator]
static GUARD: runecraft_rt::alloc_guard::GuardedAlloc = runecraft_rt::alloc_guard::GuardedAlloc;
```

**See it.** The self-test runs under the guard. That it reaches its last line is the proof:

```sh
cargo run --release --locked -p plugin-host -- --self-test
```

## Step 11: the phrase in a file

Component: [`scriptorium-codec`](https://crates.io/crates/scriptorium-codec), audio files.

Without a sound card the program waits for every block, so the file does not depend on how busy the computer is. One call turns
the samples into a WAV file.

From [`src/main.rs`](src/main.rs):

```rust
let bytes = scriptorium_codec::encode_wav(&[&sound.left, &sound.right], rate, format)
```

**Hear it.** Open `phrase.wav` in any player:

```sh
cargo run --release --locked -p plugin-host -- --host <summoner-host> <plug-in.vst3> --render phrase.wav --replace
```

## Step 12: how loud was it

Component: [`cantrips`](https://github.com/signalsandsorcery/cantrips-audio-dsp/tree/7b56e3a5dd43ae0b6cbf5ff5623dccac33933b03/crates/cantrips),
a meter.

A plug-in that opens and gives no sound looks like a success. So the program says how loud the file is, or `silent`.

From [`src/main.rs`](src/main.rs):

```rust
let (peak, _) = cantrips::meter::peak_and_mean_square(&sound.left);
```

**See it.** It is the last thing the command prints. Load a saved sound first and compare:

```sh
cargo run --release --locked -p plugin-host -- --host <summoner-host> <plug-in.vst3> --sound mine.sound --render mine.wav
```
