//! The README's formula and the tutorial say what the code does.

use blueprint_testkit::docs;

const FOLDER: &str = env!("CARGO_MANIFEST_DIR");

#[test]
fn the_formula_lists_the_components_in_cargo_toml() {
    println!("{}", docs::check_formula(FOLDER).unwrap());
}

#[test]
fn the_tutorial_shows_code_that_is_in_the_source() {
    println!("{}", docs::check_tutorial(FOLDER).unwrap());
}
