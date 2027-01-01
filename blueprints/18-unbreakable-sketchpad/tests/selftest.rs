//! `cargo test` runs the self-test too. This target has no test harness (`harness = false`), so nothing else is
//! running while the allocation count is watched, and it installs the guarded allocator as the app does.

use unbreakable_sketchpad::selftest;

#[global_allocator]
static GUARD: runecraft_rt::alloc_guard::GuardedAlloc = runecraft_rt::alloc_guard::GuardedAlloc;

fn main() {
    let report = selftest::run();
    print!("{}", report.render());
    std::process::exit(report.exit_code());
}
