//! Summoner's stand-in host as a program of its own, for the self-test. It speaks the real protocol and plays very
//! simple built-in "plug-ins", so the test needs neither a plug-in nor a sound card. Not for use with real plug-ins.
#![forbid(unsafe_code)]

fn main() {
    summoner_testkit::fake_host::main();
}
