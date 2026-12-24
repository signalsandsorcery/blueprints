//! Build the web page of song from text: `cargo run --release -p song-from-text-web`.
//!
//! Everything is in `blueprint-web`: it writes `dist/song-from-text.html` and `dist/test.html`.

fn main() {
    blueprint_web::build::page(
        env!("CARGO_MANIFEST_DIR"),
        "song_from_text_web",
        "song-from-text",
    );
}
