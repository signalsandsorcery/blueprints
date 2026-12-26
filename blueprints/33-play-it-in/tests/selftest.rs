//! `cargo test` runs the self-test too. This target has no test harness (`harness = false`), so nothing else is
//! running while the allocation count is watched, and it installs the guarded allocator as an app would.

use play_it_in::selftest;

#[global_allocator]
static GUARD: runecraft_rt::alloc_guard::GuardedAlloc = runecraft_rt::alloc_guard::GuardedAlloc;

fn main() {
    let report = selftest::run();
    print!("{}", report.render());
    std::process::exit(report.exit_code());
}
