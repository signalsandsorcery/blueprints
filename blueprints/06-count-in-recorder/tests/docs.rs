//! The README's formula says what the app is made of.

use blueprint_testkit::docs;

#[test]
fn the_formula_lists_the_components_in_cargo_toml() {
    let folder = env!("CARGO_MANIFEST_DIR");
    println!("{}", docs::check_formula(folder).unwrap());
}
