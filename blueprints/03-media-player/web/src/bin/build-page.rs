//! Build the media player's web page: `cargo run --release -p media-player-web`.
//!
//! Everything is in `blueprint-web`: it writes `dist/media-player.html` and `dist/test.html`.

fn main() {
    blueprint_web::build::page(
        env!("CARGO_MANIFEST_DIR"),
        "media_player_web",
        "media-player",
    );
}
