//! Build the song inspector's web page: `cargo run --release -p song-inspector-web`.
//!
//! Everything is in `blueprint-web`: it writes `dist/song-inspector.html` and `dist/test.html`.

fn main() {
    let web = env!("CARGO_MANIFEST_DIR");
    blueprint_web::build::quiet_page(
        web,
        "song_inspector_web",
        "song-inspector",
        &["example.sasplay"],
    );
}
