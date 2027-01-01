//! Build the synth's web page: `cargo run --release -p my-synth-web`.
//!
//! Everything is in `blueprint-web`: it writes `dist/my-synth.html` and `dist/test.html`.

fn main() {
    blueprint_web::build::page(env!("CARGO_MANIFEST_DIR"), "my_synth_web", "my-synth");
}
