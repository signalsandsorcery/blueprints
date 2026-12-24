//! Build the sound check's web page: `cargo run --release -p sound-check-web`.
//!
//! Everything is in `blueprint-web`: it writes `dist/sound-check.html` and `dist/test.html`.

fn main() {
    blueprint_web::build::page(env!("CARGO_MANIFEST_DIR"), "sound_check_web", "sound-check");
}
