//! Build the wave editor's web page: `cargo run --release -p wave-editor-web`.
//!
//! Everything is in `blueprint-web`: it writes `dist/wave-editor.html` and `dist/test.html`.

fn main() {
    blueprint_web::build::page(env!("CARGO_MANIFEST_DIR"), "wave_editor_web", "wave-editor");
}
