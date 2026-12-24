//! The self-test under `cargo test`, with the guarded allocator: an audio callback that allocates ends the test.
use std::path::Path;

#[global_allocator]
static GUARD: runecraft_rt::alloc_guard::GuardedAlloc = runecraft_rt::alloc_guard::GuardedAlloc;

fn main() {
    let report = plugin_host::selftest::run(Path::new(env!("CARGO_BIN_EXE_stand-in-host")), None);
    print!("{}", report.render());
    std::process::exit(report.exit_code());
}
