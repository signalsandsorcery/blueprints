//! Build the patch bay's web page: `cargo run --release -p patch-bay-web`.
//!
//! Everything is in `blueprint-web`: it writes `dist/patch-bay.html` and `dist/test.html`.

fn main() {
    blueprint_web::build::page(env!("CARGO_MANIFEST_DIR"), "patch_bay_web", "patch-bay");
}
