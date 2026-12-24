//! Build the drum machine's web page: `cargo run --release -p drum-machine-web`.
//!
//! Everything is in `blueprint-web`: it writes `dist/drum-machine.html` and `dist/test.html`.

fn main() {
    blueprint_web::build::page(
        env!("CARGO_MANIFEST_DIR"),
        "drum_machine_web",
        "drum-machine",
    );
}
