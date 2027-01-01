//! Build the web page of blueprint 37: `cargo run --release -p tempo-track-web`.
//!
//! Everything is in `blueprint-web`: it writes `dist/tempo-track.html` and `dist/test.html`.

fn main() {
    blueprint_web::build::page(env!("CARGO_MANIFEST_DIR"), "tempo_track_web", "tempo-track");
}
