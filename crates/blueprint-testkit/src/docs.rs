//! Checks that a blueprint's documents say what its code does.
//!
//! Every README has a section "The formula": a table with one row for each component the app is built from. Its
//! `TUTORIAL.md` builds the app from them, one after another. Both would go out of date in silence. [`check_formula`]
//! compares the table with the `Cargo.toml` files, and [`check_tutorial`] looks every piece of code up in its source.

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::Path;

use crate::Outcome;

/// A row of the formula: a component and the file that shows its use.
struct Row {
    version: String,
    file: String,
}

fn read(path: &Path) -> Result<String, String> {
    let text = fs::read_to_string(path).map_err(|e| format!("{}: {e}", path.display()))?;
    Ok(text.replace("\r\n", "\n"))
}

/// The text of the section with this heading, up to the next heading of the same level.
fn section<'a>(text: &'a str, heading: &str) -> Option<&'a str> {
    let (_, rest) = text.split_once(&format!("\n## {heading}\n"))?;
    Some(rest.split("\n## ").next().unwrap_or(rest))
}

/// The component names in a manifest's dependency tables, without the crates of this repository.
fn dependencies(manifest: &str) -> BTreeSet<String> {
    let mut names = BTreeSet::new();
    let mut inside = false;
    for line in manifest.lines().map(str::trim) {
        if let Some(table) = line.strip_prefix('[') {
            inside = table.trim_end_matches(']').ends_with("dependencies")
                && !table.contains("dev-dependencies");
        } else if inside && let Some(name) = line.strip_suffix(".workspace = true") {
            names.insert(name.to_string());
        }
    }
    names.retain(|name| !name.starts_with("blueprint-"));
    names
}

/// The component a row or a heading names, as in ``[`cantrips`](https://crates.io/crates/cantrips)``.
fn component(text: &str) -> Option<&str> {
    let (_, rest) = text.split_once("](https://crates.io/crates/")?;
    rest.split(')').next()
}

fn formula(folder: &Path) -> Result<BTreeMap<String, Row>, String> {
    let readme = read(&folder.join("README.md"))?;
    let table =
        section(&readme, "The formula").ok_or("README.md has no section \"The formula\"")?;
    let mut rows = BTreeMap::new();
    for line in table.lines().filter(|l| l.starts_with("| [`")) {
        let cells: Vec<&str> = line.trim_matches('|').split('|').map(str::trim).collect();
        let [name, _gives, _does, file] = cells[..] else {
            return Err(format!("this row does not have four cells: {line}"));
        };
        let id = component(name).ok_or(format!("no link to crates.io in {name}"))?;
        if !name.contains("](https://github.com/signalsandsorcery/") {
            return Err(format!("no link to the repository of {id}"));
        }
        let version = name
            .split(|c: char| !c.is_ascii_digit() && c != '.')
            .find(|word| word.matches('.').count() == 2)
            .ok_or(format!("no version in {name}"))?;
        let file = file
            .split_once("](")
            .and_then(|(_, rest)| rest.split(')').next())
            .ok_or(format!("no link to a file for {id}"))?;
        let row = Row {
            version: version.into(),
            file: file.into(),
        };
        if rows.insert(id.to_string(), row).is_some() {
            return Err(format!("{id} is listed twice"));
        }
    }
    Ok(rows)
}

/// Whether the formula in a blueprint's README lists exactly the components in its `Cargo.toml` files, with the versions
/// this repository uses, and whether each file named does use its component. `folder` is the blueprint's.
pub fn check_formula(folder: &str) -> Outcome {
    let folder = Path::new(folder);
    let mut used = dependencies(&read(&folder.join("Cargo.toml"))?);
    let web = folder.join("web").join("Cargo.toml");
    if web.exists() {
        used.extend(dependencies(&read(&web)?));
    }
    let rows = formula(folder)?;
    let listed: BTreeSet<String> = rows.keys().cloned().collect();
    if listed != used {
        let missing: Vec<_> = used.difference(&listed).collect();
        let extra: Vec<_> = listed.difference(&used).collect();
        return Err(format!("not listed: {missing:?}; not used: {extra:?}"));
    }
    let workspace = read(&folder.join("../../Cargo.toml"))?;
    for (name, row) in &rows {
        if !workspace.contains(&format!("\n{name} = \"{}\"\n", row.version)) {
            return Err(format!("{name} is not at version {}", row.version));
        }
        if !read(&folder.join(&row.file))?.contains(&name.replace('-', "_")) {
            return Err(format!("{} does not use {name}", row.file));
        }
    }
    Ok(format!("{} components, all as in Cargo.toml", rows.len()))
}

/// Whether each step of a blueprint's `TUTORIAL.md` names a component of the formula, shows code that is in the file it
/// names, and says how to run it. Every component must have its step. `folder` is the blueprint's.
///
/// A piece of code comes after a line that links to its file. A line `// …` in it stands for lines left out.
pub fn check_tutorial(folder: &str) -> Outcome {
    let folder = Path::new(folder);
    let mut missing: BTreeSet<String> = formula(folder)?.into_keys().collect();
    let text = read(&folder.join("TUTORIAL.md"))?;
    let mut pieces = 0;
    for step in text.split("\n## ").filter(|s| s.starts_with("Step ")) {
        let title = step.lines().next().unwrap_or_default();
        let name = component(step).ok_or(format!("{title}: no component"))?;
        if !missing.remove(name) {
            return Err(format!("{title}: {name} is not in the formula, or twice"));
        }
        if !step.contains("```sh\ncargo run ") {
            return Err(format!("{title}: it does not say how to run it"));
        }
        let mut parts = step.split("```rust\n");
        let mut before = parts.next().unwrap_or_default();
        let mut shown = 0;
        for part in parts {
            let (code, after) = part
                .split_once("```")
                .ok_or(format!("{title}: open code"))?;
            let file = before
                .trim_end()
                .lines()
                .last()
                .and_then(|line| line.rsplit_once("]("))
                .and_then(|(_, rest)| rest.split(')').next())
                .ok_or(format!("{title}: code with no file"))?;
            find(code, &read(&folder.join(file))?).map_err(|e| format!("{title}: {file}: {e}"))?;
            before = after;
            shown += 1;
        }
        if shown == 0 {
            return Err(format!("{title}: no code"));
        }
        pieces += shown;
    }
    if missing.is_empty() {
        Ok(format!("{pieces} pieces of code, all in the source"))
    } else {
        Err(format!("no step for {missing:?}"))
    }
}

/// Whether the lines of `code` are in `source` one after another, however far they are indented.
fn find(code: &str, source: &str) -> Result<(), String> {
    let source: Vec<&str> = source.lines().map(str::trim).collect();
    let code: Vec<&str> = code.lines().map(str::trim).collect();
    let mut from = 0;
    for piece in code.split(|line| *line == "// …") {
        let piece = trim(piece);
        if piece.is_empty() {
            continue;
        }
        from += source[from..]
            .windows(piece.len())
            .position(|lines| lines == piece)
            .ok_or(format!("this is not in it: {}", piece.join(" ⏎ ")))?
            + piece.len();
    }
    Ok(())
}

/// The lines without the empty ones at both ends.
fn trim<'a, 'b>(lines: &'a [&'b str]) -> &'a [&'b str] {
    let Some(first) = lines.iter().position(|l| !l.is_empty()) else {
        return &[];
    };
    let last = lines.iter().rposition(|l| !l.is_empty()).unwrap_or(first);
    &lines[first..=last]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_components_in_dependency_tables_count() {
        let manifest = "[package]\nversion.workspace = true\n[dependencies]\ncantrips.workspace = true\n\
            blueprint-web.workspace = true\n[target.'cfg(unix)'.dependencies]\nrunecraft-rt.workspace = true\n\
            [dev-dependencies]\nprocession.workspace = true\n[lints]\nworkspace = true\n";
        let names: Vec<String> = dependencies(manifest).into_iter().collect();
        assert_eq!(names, ["cantrips", "runecraft-rt"]);
    }

    #[test]
    fn code_is_found_at_any_indent_with_lines_left_out_but_not_changed() {
        let source = "fn a() {\n    one();\n    two();\n    three();\n}\n";
        assert!(find("one();\ntwo();\n", source).is_ok());
        assert!(find("fn a() {\n// …\n    three();\n", source).is_ok());
        assert!(find("one();\nthree();\n", source).is_err());
        assert!(find("three();\n// …\none();\n", source).is_err());
    }
}
