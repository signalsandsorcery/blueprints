//! Build the pedalboard's web page: `cargo run --release -p pedalboard-web`.
//!
//! Everything is in `blueprint-web`: it writes `dist/pedalboard.html` and `dist/test.html`.

fn main() {
    blueprint_web::build::page(env!("CARGO_MANIFEST_DIR"), "pedalboard_web", "pedalboard");
}
