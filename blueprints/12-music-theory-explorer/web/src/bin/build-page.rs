//! Build the explorer's web page: `cargo run --release -p music-theory-web`.
//!
//! Everything is in `blueprint-web`: it writes `dist/music-theory-explorer.html` and `dist/test.html`.

fn main() {
    blueprint_web::build::page(
        env!("CARGO_MANIFEST_DIR"),
        "music_theory_web",
        "music-theory-explorer",
    );
}
