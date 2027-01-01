//! Summoner's stand-in for the program that holds the plug-in. It speaks the real protocol and plays very simple built-in
//! "plug-ins", so the self-test needs neither a plug-in nor a sound card.
//!
//! It is this same program, started a second time with [`ASK`] set. So there is one program to build, and
//! `cargo run -- --self-test` always finds it.

/// The environment variable that asks for the stand-in.
pub const ASK: &str = "PLUGIN_HOST_STAND_IN";

/// Turns this process into the stand-in if it was started as one, and then never returns. The first line of `main`.
pub fn be_it_if_asked() {
    if std::env::var_os(ASK).is_some() {
        summoner_testkit::fake_host::main();
        std::process::exit(0);
    }
}
