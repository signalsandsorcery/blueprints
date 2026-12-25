//! Build best take's web page: `cargo run --release -p best-take-web`.
//!
//! Everything is in `blueprint-web`: it writes `dist/best-take.html` and `dist/test.html`.

fn main() {
    blueprint_web::build::page(env!("CARGO_MANIFEST_DIR"), "best_take_web", "best-take");
}
