//! Build the clip launcher's web page: `cargo run --release -p clip-launcher-web`.
//!
//! Everything is in `blueprint-web`: it writes `dist/clip-launcher.html` and `dist/test.html`.

fn main() {
    blueprint_web::build::page(
        env!("CARGO_MANIFEST_DIR"),
        "clip_launcher_web",
        "clip-launcher",
    );
}
