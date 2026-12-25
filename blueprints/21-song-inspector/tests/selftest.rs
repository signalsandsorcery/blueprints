//! `cargo test` runs the self-test too.

use song_inspector::selftest;

fn main() {
    let report = selftest::run();
    print!("{}", report.render());
    std::process::exit(report.exit_code());
}
