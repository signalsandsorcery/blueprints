//! Build the web page of blueprint 31: `cargo run --release -p automation-web`.
//!
//! Everything is in `blueprint-web`: it writes `dist/automation.html` and `dist/test.html`.

fn main() {
    blueprint_web::build::page(env!("CARGO_MANIFEST_DIR"), "automation_web", "automation");
}
