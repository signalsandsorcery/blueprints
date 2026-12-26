//! Build the web page of blueprint 33: `cargo run --release -p play-it-in-web`.
//!
//! Everything is in `blueprint-web`: it writes `dist/play-it-in.html` and `dist/test.html`.

fn main() {
    blueprint_web::build::page(env!("CARGO_MANIFEST_DIR"), "play_it_in_web", "play-it-in");
}
