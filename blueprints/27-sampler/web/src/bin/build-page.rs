//! Build the sampler's web page: `cargo run --release -p sampler-web`.
//!
//! Everything is in `blueprint-web`: it writes `dist/sampler.html` and `dist/test.html`.

fn main() {
    blueprint_web::build::page(env!("CARGO_MANIFEST_DIR"), "sampler_web", "sampler");
}
