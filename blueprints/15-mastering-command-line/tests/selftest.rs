//! `cargo test` runs the self-test too.

fn main() {
    let report = mastering_command_line::selftest::run();
    print!("{}", report.render());
    std::process::exit(report.exit_code());
}
