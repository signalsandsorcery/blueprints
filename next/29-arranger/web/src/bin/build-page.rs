//! Build the arranger's web page: `cargo run --release -p arranger-web`.
//!
//! Everything is in `blueprint-web`: it writes `dist/arranger.html` and `dist/test.html`.

fn main() {
    blueprint_web::build::page(env!("CARGO_MANIFEST_DIR"), "arranger_web", "arranger");
}
