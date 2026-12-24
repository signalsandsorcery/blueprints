//! Build the web page of tracks from disk: `cargo run --release -p tracks-from-disk-web`.
//!
//! Everything is in `blueprint-web`: it writes `dist/tracks-from-disk.html` and `dist/test.html`.

fn main() {
    blueprint_web::build::page(
        env!("CARGO_MANIFEST_DIR"),
        "tracks_from_disk_web",
        "tracks-from-disk",
    );
}
