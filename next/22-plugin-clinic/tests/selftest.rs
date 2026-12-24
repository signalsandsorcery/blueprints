//! The self-test under `cargo test`.
use std::path::Path;

fn main() {
    let stand_in = Path::new(env!("CARGO_BIN_EXE_plugin-clinic"));
    let report = plugin_clinic::selftest::run(stand_in, None);
    print!("{}", report.render());
    std::process::exit(report.exit_code());
}
