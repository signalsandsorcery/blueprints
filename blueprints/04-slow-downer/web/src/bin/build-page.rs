//! Build the slow-downer's web page: `cargo run --release -p slow-downer-web`.
//!
//! Everything is in `blueprint-web`: it writes `dist/slow-downer.html` and `dist/test.html`.

fn main() {
    blueprint_web::build::page(env!("CARGO_MANIFEST_DIR"), "slow_downer_web", "slow-downer");
}
