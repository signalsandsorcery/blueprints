//! Build the looper's web page: `cargo run --release -p looper-web`.
//!
//! Everything is in `blueprint-web`: it writes `dist/looper.html` and `dist/test.html`.

fn main() {
    blueprint_web::build::page(env!("CARGO_MANIFEST_DIR"), "looper_web", "looper");
}
