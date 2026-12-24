//! Build the soundtrack's web page: `cargo run --release -p adaptive-soundtrack-web`.
//!
//! Everything is in `blueprint-web`: it writes `dist/adaptive-soundtrack.html` and `dist/test.html`.

fn main() {
    blueprint_web::build::page(
        env!("CARGO_MANIFEST_DIR"),
        "adaptive_soundtrack_web",
        "adaptive-soundtrack",
    );
}
