//! Build the mixer's web page: `cargo run --release -p mixer-web`.
//!
//! Everything is in `blueprint-web`: it writes `dist/mixer.html` and `dist/test.html`.

fn main() {
    blueprint_web::build::page(env!("CARGO_MANIFEST_DIR"), "mixer_web", "mixer");
}
