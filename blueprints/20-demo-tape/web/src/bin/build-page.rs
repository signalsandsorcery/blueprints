//! Build the web page of blueprint 20: `cargo run --release -p demo-tape-web`.
//!
//! Everything is in `blueprint-web`: it writes `dist/demo-tape.html` and `dist/test.html`.

fn main() {
    blueprint_web::build::page(env!("CARGO_MANIFEST_DIR"), "demo_tape_web", "demo-tape");
}
