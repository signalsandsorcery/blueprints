//! Checks that a blueprint's documents say what its code does.
//!
//! Every README has a section "The formula": a table with one row for each component the app is built from. Its
//! `TUTORIAL.md` builds the app from them, one after another. Both would go out of date in silence. [`check_formula`]
//! compares the table with the `Cargo.toml` files, and [`check_tutorial`] looks every piece of code up in its source.
//!
//! A row or a step names its component in one of two ways:
//!
//! - released, with its version: ``[`cantrips`](https://crates.io/crates/cantrips) 0.5.0`` and a link to its repository;
//! - not released, with a commit: ``[`cantrips`](https://github.com/signalsandsorcery/<repository>/tree/<commit>) at
//!   `<its first seven letters>` ``, the whole commit in the link. After it the link may go on to the component's own
//!   folder: `/crates/cantrips`. Only a blueprint in `next/` can have one.
//!
//! The workspace's `Cargo.toml` says which release every blueprint builds a component from. One blueprint in `next/`
//! can be ahead of the others: it names the commit in its own `Cargo.toml`, with
//! `name = { git = "https://github.com/signalsandsorcery/<repository>", rev = "<the whole commit>" }`, and its row
//! names that commit. A branch, a tag or the first letters of a commit do not say what is built, and are refused.

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::Path;

use crate::Outcome;

/// Where our repositories are.
const OURS: &str = "https://github.com/signalsandsorcery/";

/// Which state of a component a blueprint is built from.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Release {
    /// A version on crates.io.
    Version(String),
    /// A commit of one of our repositories.
    Commit { repository: String, commit: String },
}

impl std::fmt::Display for Release {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Version(version) => write!(f, "version {version}"),
            Self::Commit { repository, commit } => write!(f, "commit {commit} of {repository}"),
        }
    }
}

/// A row of the formula: a component and the file that shows its use.
struct Row {
    release: Release,
    file: String,
}

fn read(path: &Path) -> Result<String, String> {
    let text = fs::read_to_string(path).map_err(|e| format!("{}: {e}", path.display()))?;
    Ok(text.replace("\r\n", "\n"))
}

/// Whether a document still has a mark like `@@SIZE@@`, which stands where a measured figure is to be filled in.
fn finished(name: &str, text: &str) -> Result<(), String> {
    match text.lines().find(|line| line.contains("@@")) {
        Some(line) => Err(format!("{name} is not finished: {}", line.trim())),
        None => Ok(()),
    }
}

/// The text of the section with this heading, up to the next heading of the same level.
fn section<'a>(text: &'a str, heading: &str) -> Option<&'a str> {
    let (_, rest) = text.split_once(&format!("\n## {heading}\n"))?;
    Some(rest.split("\n## ").next().unwrap_or(rest))
}

/// Whether a table of a manifest, as in `[dependencies]`, lists what the app is built from.
fn is_dependencies(table: &str) -> bool {
    table.trim_end_matches(']').ends_with("dependencies") && !table.contains("dev-dependencies")
}

/// The component names in a manifest's dependency tables, without the crates of this repository.
fn dependencies(manifest: &str) -> BTreeSet<String> {
    let mut names = BTreeSet::new();
    let mut inside = false;
    for line in manifest.lines().map(str::trim) {
        if let Some(table) = line.strip_prefix('[') {
            inside = is_dependencies(table);
        } else if inside && let Some(name) = line.strip_suffix(".workspace = true") {
            names.insert(name.to_string());
        }
    }
    names.retain(|name| !name.starts_with("blueprint-"));
    names
}

/// The text of `key = "…"` in a line of a manifest.
fn text<'a>(value: &'a str, key: &str) -> Option<&'a str> {
    let (_, rest) = value.split_once(&format!("{key} = \""))?;
    rest.split('"').next()
}

/// The commit of one of our repositories that a line of a manifest names, if it names a whole one.
fn commit(value: &str) -> Option<Release> {
    let repository = text(value, "git")?.strip_prefix(OURS)?;
    let commit = text(value, "rev").filter(|commit| is_commit(commit))?;
    Some(Release::Commit {
        repository: repository.trim_end_matches(".git").into(),
        commit: commit.into(),
    })
}

/// The components that a manifest takes from a repository by itself, not from its workspace, each with its commit.
fn ahead(manifest: &str) -> Result<BTreeMap<String, Release>, String> {
    let mut all = BTreeMap::new();
    let mut inside = false;
    for line in manifest.lines().map(str::trim) {
        if let Some(table) = line.strip_prefix('[') {
            inside = is_dependencies(table);
        } else if inside
            && let Some((name, value)) = line.split_once(" = ")
            && value.contains("git = ")
        {
            // A branch or a tag moves, and the first letters of a commit can come to mean another one.
            let whole = !value.contains("branch = ") && !value.contains("tag = ");
            let release = commit(value).filter(|_| whole).ok_or(format!(
                "{name}: from a repository, a component is named by one of ours and a whole commit: \
                 {{ git = \"{OURS}<repository>\", rev = \"<40 letters>\" }}"
            ))?;
            all.insert(name.to_string(), release);
        }
    }
    Ok(all)
}

/// What a blueprint is built from, by its own manifest and that of its `web/` crate: the components it takes from the
/// workspace, and those it names by a commit itself.
fn components(
    manifest: &str,
    web: Option<&str>,
) -> Result<(BTreeSet<String>, BTreeMap<String, Release>), String> {
    let mut shared = dependencies(manifest);
    let mut own = ahead(manifest)?;
    if let Some(web) = web {
        shared.extend(dependencies(web));
        own.extend(ahead(web)?);
        // Both manifests are one app. The page must not be built from another state than the app it shows.
        for (name, release) in ahead(manifest)? {
            if own[&name] != release {
                return Err(format!(
                    "{name}: Cargo.toml names {release}, web/Cargo.toml {}",
                    own[&name]
                ));
            }
        }
    }
    if let Some(name) = own.keys().find(|name| shared.contains(*name)) {
        return Err(format!(
            "{name} is taken from the workspace and by a commit of its own: it can be only one"
        ));
    }
    // Two crates of one repository are made for each other at one commit.
    let mut commits = BTreeMap::new();
    for (name, release) in &own {
        if let Release::Commit { repository, commit } = release
            && let Some((other, first)) = commits.insert(repository, (name, commit))
            && first != commit
        {
            return Err(format!(
                "{other} and {name} are of {repository} and name two commits of it: {first} and {commit}"
            ));
        }
    }
    Ok((shared, own))
}

/// The component a row or a step names first, by its link to crates.io or to a commit.
fn component(text: &str) -> Option<&str> {
    let released = text
        .split_once("](https://crates.io/crates/")
        .and_then(|(before, rest)| Some((before.len(), rest.split(')').next()?)));
    let ahead = by_commit(text).map(|(at, name, _)| (at, name));
    released
        .into_iter()
        .chain(ahead)
        .min_by_key(|(at, _)| *at)
        .map(|(_, name)| name)
}

/// The first component that is named by a commit, and where its name ends in `text`.
fn by_commit(text: &str) -> Option<(usize, &str, Release)> {
    let link = format!("`]({OURS}");
    text.match_indices(&link).find_map(|(at, _)| {
        let name = &text[text[..at].rfind("[`")? + 2..at];
        let target = text[at + link.len()..].split(')').next()?;
        let (repository, rest) = target.split_once("/tree/")?;
        // The link may go on to the component's own folder.
        let (commit, folder) = rest.split_once('/').unwrap_or((rest, ""));
        let own = folder.is_empty() || folder.strip_prefix("crates/") == Some(name);
        (is_commit(commit) && own).then(|| {
            let release = Release::Commit {
                repository: repository.into(),
                commit: commit.into(),
            };
            (at, name, release)
        })
    })
}

/// Whether this is a whole commit id, not a branch, a tag or the first letters of one.
fn is_commit(text: &str) -> bool {
    text.len() == 40 && text.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
}

/// Whether a blueprint's folder is in `next/`, where a component may be named by a commit.
fn is_ahead(folder: &Path) -> bool {
    folder.parent().is_some_and(|above| above.ends_with("next"))
}

/// What a workspace's manifest builds each component from. A released component with a line under `[patch.crates-io]` is
/// built from that line's commit, whatever version stands above.
fn releases(manifest: &str) -> Result<BTreeMap<String, Release>, String> {
    let mut all = BTreeMap::new();
    for table in ["[workspace.dependencies]", "[patch.crates-io]"] {
        let lines = manifest.lines().map(str::trim);
        for line in lines
            .skip_while(|line| *line != table)
            .skip(1)
            .take_while(|line| !line.starts_with('['))
        {
            let Some((name, value)) = line.split_once(" = ") else {
                continue;
            };
            if name.starts_with('#') || name.starts_with("blueprint-") {
                continue;
            }
            let release = match value.strip_prefix('"').and_then(|v| v.strip_suffix('"')) {
                Some(version) => Release::Version(version.into()),
                None => match (commit(value), text(value, "version")) {
                    (Some(release), _) => release,
                    // A component by version with features, as in `{ version = "0.1.0", features = [..] }`.
                    (None, Some(version))
                        if !value.contains("git = ") && !value.contains("rev = ") =>
                    {
                        Release::Version(version.into())
                    }
                    _ => return Err(format!("{name}: neither a version nor a whole commit")),
                },
            };
            all.insert(name.to_string(), release);
        }
    }
    Ok(all)
}

/// The manifest of the workspace a blueprint belongs to: `next/` for a blueprint in it, else the repository's.
fn workspace(folder: &Path) -> Result<String, String> {
    for up in ["../Cargo.toml", "../../Cargo.toml"] {
        let file = folder.join(up);
        if file.exists() {
            let text = read(&file)?;
            if text.lines().any(|line| line.trim() == "[workspace]") {
                return Ok(text);
            }
        }
    }
    Err(format!("{}: in no workspace", folder.display()))
}

/// The name by which Rust code uses a component. Two of them have a longer name on crates.io, where the short one was
/// taken.
fn library(component: &str) -> String {
    match component {
        "leyline-audio-graph" => "leyline::".into(),
        "wayfinder-music" => "wayfinder::".into(),
        _ => component.replace('-', "_"),
    }
}

fn formula(folder: &Path) -> Result<BTreeMap<String, Row>, String> {
    let readme = read(&folder.join("README.md"))?;
    finished("README.md", &readme)?;
    let table =
        section(&readme, "The formula").ok_or("README.md has no section \"The formula\"")?;
    let mut rows = BTreeMap::new();
    for line in table.lines().filter(|l| l.starts_with("| [`")) {
        let cells: Vec<&str> = line.trim_matches('|').split('|').map(str::trim).collect();
        let [name, _gives, _does, file] = cells[..] else {
            return Err(format!("this row does not have four cells: {line}"));
        };
        let id = component(name).ok_or(format!("no link to crates.io or to a commit in {name}"))?;
        if !name.contains(&format!("]({OURS}")) {
            return Err(format!("no link to the repository of {id}"));
        }
        let release = match by_commit(name) {
            Some((_, _, release)) => {
                let Release::Commit { commit, .. } = &release else {
                    return Err(format!("no commit in {name}"));
                };
                if !name.contains(&format!(" at `{}`", &commit[..7])) {
                    return Err(format!(
                        "{id}: the text does not say: at `{}`",
                        &commit[..7]
                    ));
                }
                release
            }
            None => Release::Version(
                name.split(|c: char| !c.is_ascii_digit() && c != '.')
                    .find(|word| word.matches('.').count() == 2)
                    .ok_or(format!("no version in {name}"))?
                    .into(),
            ),
        };
        let file = file
            .split_once("](")
            .and_then(|(_, rest)| rest.split(')').next())
            .ok_or(format!("no link to a file for {id}"))?;
        let row = Row {
            release,
            file: file.into(),
        };
        if rows.insert(id.to_string(), row).is_some() {
            return Err(format!("{id} is listed twice"));
        }
    }
    Ok(rows)
}

/// Whether the formula in a blueprint's README lists exactly the components in its `Cargo.toml` files, with the versions
/// or commits its workspace uses, and whether each file named does use its component. `folder` is the blueprint's.
pub fn check_formula(folder: &str) -> Outcome {
    let folder = Path::new(folder);
    // `std::env::args` crashes on a file name that is not text.
    if read(&folder.join("src/main.rs")).is_ok_and(|main| main.contains("env::args()")) {
        return Err("src/main.rs reads its arguments itself: use blueprint_testkit::args()".into());
    }
    let web = folder.join("web").join("Cargo.toml");
    let web = if web.exists() {
        Some(read(&web)?)
    } else {
        None
    };
    let (mut used, own) = components(&read(&folder.join("Cargo.toml"))?, web.as_deref())?;
    if !own.is_empty() && !is_ahead(folder) {
        return Err("only a blueprint in next/ names a component by a commit".into());
    }
    used.extend(own.keys().cloned());
    let rows = formula(folder)?;
    let listed: BTreeSet<String> = rows.keys().cloned().collect();
    if listed != used {
        let missing: Vec<_> = used.difference(&listed).collect();
        let extra: Vec<_> = listed.difference(&used).collect();
        return Err(format!("not listed: {missing:?}; not used: {extra:?}"));
    }
    let built_from = releases(&workspace(folder)?)?;
    for (name, row) in &rows {
        match own.get(name).or_else(|| built_from.get(name)) {
            Some(release) if *release == row.release => {}
            Some(release) => {
                return Err(format!(
                    "{name}: the formula says {}, the build uses {release}",
                    row.release
                ));
            }
            None => return Err(format!("{name} is not in the workspace's Cargo.toml")),
        }
        if !read(&folder.join(&row.file))?.contains(&library(name)) {
            return Err(format!("{} does not use {name}", row.file));
        }
    }
    Ok(format!("{} components, all as in Cargo.toml", rows.len()))
}

/// Whether each step of a blueprint's `TUTORIAL.md` names a component of the formula, shows code that is in the file it
/// names, and says how to run it. Every component must have a step, and may have several. `folder` is the blueprint's.
///
/// A piece of code comes after a line that links to its file. A line `// …` in it stands for lines left out.
pub fn check_tutorial(folder: &str) -> Outcome {
    let folder = Path::new(folder);
    let components: BTreeSet<String> = formula(folder)?.into_keys().collect();
    let text = read(&folder.join("TUTORIAL.md"))?;
    finished("TUTORIAL.md", &text)?;
    steps(&text, &components, |file| read(&folder.join(file)))
}

/// [`check_tutorial`] for a tutorial's text, the formula's components and a way to read a file of the blueprint.
fn steps(
    text: &str,
    components: &BTreeSet<String>,
    source: impl Fn(&str) -> Result<String, String>,
) -> Outcome {
    let mut missing = components.clone();
    let mut pieces = 0;
    for step in text.split("\n## ").filter(|s| s.starts_with("Step ")) {
        let title = step.lines().next().unwrap_or_default();
        let name = component(step).ok_or(format!("{title}: no component"))?;
        if !components.contains(name) {
            return Err(format!("{title}: {name} is not in the formula"));
        }
        missing.remove(name);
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
            find(code, &source(file)?).map_err(|e| format!("{title}: {file}: {e}"))?;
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

    const COMMIT: &str = "0123456789abcdef0123456789abcdef01234567";

    #[test]
    fn a_patched_component_is_built_from_its_commit_and_the_others_from_their_version() {
        let manifest = format!(
            "[workspace]\nmembers = [\n]\n[workspace.dependencies]\naethergate = \"0.1.0\"\ncantrips = \"0.5.0\"\n\
             orrery-time = {{ version = \"0.4.0\", features = [\"x\"] }}\n\
             midi = {{ git = \"{OURS}media\", rev = \"{COMMIT}\" }}\nblueprint-web = {{ path = \"../web\" }}\n\n\
             # name = {{ git = \"{OURS}<repository>\", rev = \"<commit>\" }}\n\n\
             [patch.crates-io]\ncantrips = {{ git = \"{OURS}effects.git\", rev = \"{COMMIT}\" }}\n\n\
             [workspace.lints.rust]\nunsafe_code = \"forbid\"\n"
        );
        let commit = |repository: &str| Release::Commit {
            repository: repository.into(),
            commit: COMMIT.into(),
        };
        let expected = BTreeMap::from([
            ("aethergate".to_string(), Release::Version("0.1.0".into())),
            ("cantrips".to_string(), commit("effects")),
            ("midi".to_string(), commit("media")),
            ("orrery-time".to_string(), Release::Version("0.4.0".into())),
        ]);
        assert_eq!(releases(&manifest), Ok(expected));
    }

    #[test]
    fn a_branch_a_short_commit_and_a_folder_are_no_release() {
        for value in [
            format!("{{ git = \"{OURS}effects\", branch = \"main\" }}"),
            format!("{{ git = \"{OURS}effects\", rev = \"0123456\" }}"),
            format!("{{ git = \"https://example.com/effects\", rev = \"{COMMIT}\" }}"),
            "{ path = \"../effects\" }".to_string(),
        ] {
            let manifest = format!("[patch.crates-io]\ncantrips = {value}\n");
            assert!(releases(&manifest).is_err(), "{value}");
        }
    }

    const OTHER: &str = "89abcdef0123456789abcdef0123456789abcdef";

    fn by_commit_of(name: &str, repository: &str, commit: &str) -> String {
        format!("{name} = {{ git = \"{OURS}{repository}\", rev = \"{commit}\" }}\n")
    }

    #[test]
    fn a_blueprint_may_name_a_commit_of_its_own_and_its_page_the_same_one() {
        let gate = |commit: &str| by_commit_of("gate", "platform", commit);
        let app = format!(
            "[dependencies]\ncantrips.workspace = true\n{}[dev-dependencies]\n{}",
            gate(COMMIT),
            by_commit_of("only-for-tests", "tests", "main")
        );
        let page = |commit: &str| {
            format!(
                "[dependencies]\napp = {{ path = \"..\" }}\nprocession.workspace = true\n{}{}",
                gate(commit),
                by_commit_of("gate-web", "platform", commit)
            )
        };
        let at = |repository: &str| Release::Commit {
            repository: repository.into(),
            commit: COMMIT.into(),
        };
        let (shared, own) = components(&app, Some(&page(COMMIT))).unwrap();
        assert_eq!(Vec::from_iter(shared), ["cantrips", "procession"]);
        let expected = [
            ("gate".to_string(), at("platform")),
            ("gate-web".to_string(), at("platform")),
        ];
        assert_eq!(own, BTreeMap::from(expected));
        let (shared, own) = components(&app, None).unwrap();
        assert_eq!((shared.len(), own.len()), (1, 1));
        // The page from another commit than the app.
        let two = components(&app, Some(&page(OTHER))).unwrap_err();
        assert!(
            two.starts_with("gate: Cargo.toml names commit 0123"),
            "{two}"
        );
        // Two crates of one repository from two commits of it.
        let mixed = format!(
            "{app}[dependencies]\n{}",
            by_commit_of("gate-web", "platform", OTHER)
        );
        let mixed = components(&mixed, None).unwrap_err();
        assert!(
            mixed.starts_with("gate and gate-web are of platform and name two commits"),
            "{mixed}"
        );
    }

    #[test]
    fn only_a_blueprint_in_next_is_ahead() {
        assert!(is_ahead(Path::new("/a/repository/next/20-demo-tape")));
        assert!(!is_ahead(Path::new(
            "/a/repository/blueprints/06-count-in-recorder"
        )));
        assert!(!is_ahead(Path::new("/a/repository/next/20-demo-tape/web")));
        assert!(!is_ahead(Path::new("/a/repository/whatnext/20-demo-tape")));
    }

    #[test]
    fn a_component_is_taken_one_way_only() {
        let app = format!(
            "[dependencies]\ngate.workspace = true\n{}",
            by_commit_of("gate", "platform", COMMIT)
        );
        let both =
            "gate is taken from the workspace and by a commit of its own: it can be only one";
        assert_eq!(components(&app, None).unwrap_err(), both);
        // Also when the app takes it one way and its page the other.
        let app = "[dependencies]\ngate.workspace = true\n";
        let page = format!(
            "[dependencies]\n{}",
            by_commit_of("gate", "platform", COMMIT)
        );
        assert_eq!(components(app, Some(&page)).unwrap_err(), both);
    }

    #[test]
    fn a_branch_a_tag_a_short_commit_and_no_commit_are_refused_in_a_blueprint_too() {
        for value in [
            format!("{{ git = \"{OURS}platform\", branch = \"main\" }}"),
            format!("{{ git = \"{OURS}platform\", tag = \"v0.2.0\" }}"),
            format!("{{ git = \"{OURS}platform\", tag = \"v0.2.0\", rev = \"{COMMIT}\" }}"),
            format!("{{ git = \"{OURS}platform\", rev = \"0123456\" }}"),
            format!("{{ git = \"{OURS}platform\", rev = \"main\" }}"),
            format!("{{ git = \"{OURS}platform\" }}"),
            format!("{{ git = \"https://example.com/platform\", rev = \"{COMMIT}\" }}"),
        ] {
            let manifest = format!("[dependencies]\ngate = {value}\n");
            let refused = components(&manifest, None).unwrap_err();
            assert!(
                refused.starts_with("gate: from a repository, a component is named by"),
                "{value}: {refused}"
            );
            assert!(
                components("[dependencies]\n", Some(&manifest)).is_err(),
                "{value}"
            );
        }
        // A version or a folder in a blueprint's own manifest is not this check's subject, as before.
        let other = "[dependencies]\napp = { path = \"..\" }\n";
        assert_eq!(
            components(other, None),
            Ok((BTreeSet::new(), BTreeMap::new()))
        );
    }

    #[test]
    fn a_component_is_named_by_crates_io_or_by_a_commit_whichever_comes_first() {
        let released = "[`a`](https://crates.io/crates/a) 0.1.0 ([source](https://github.com/signalsandsorcery/x))";
        let ahead = format!("[`b`]({OURS}x/tree/{COMMIT}) at `0123456`");
        assert_eq!(component(released), Some("a"));
        assert_eq!(component(&ahead), Some("b"));
        assert_eq!(component(&format!("{released} and {ahead}")), Some("a"));
        assert_eq!(component(&format!("{ahead} and {released}")), Some("b"));
        assert_eq!(component(&format!("[`b`]({OURS}x/tree/main)")), None);
        // On to its own folder, and to no other one.
        let deep =
            |folder: &str| format!("[`b`]({OURS}x/tree/{COMMIT}/crates/{folder}) at `0123456`");
        assert_eq!(component(&deep("b")), Some("b"));
        assert_eq!(component(&deep("c")), None);
    }

    #[test]
    fn a_component_may_have_several_steps_and_each_needs_one() {
        let step = |number: u32, name: &str| {
            format!(
                "\n## Step {number}: with [`{name}`](https://crates.io/crates/{name})\n\nIn [`src/a.rs`](src/a.rs):\n\n\
                 ```rust\none();\n```\n\n```sh\ncargo run -p x\n```\n"
            )
        };
        let formula: BTreeSet<String> = ["a", "b"].map(String::from).into();
        let source = |file: &str| match file {
            "src/a.rs" => Ok("fn a() {\n    one();\n}\n".to_string()),
            _ => Err(format!("{file}: no such file")),
        };
        let tutorial = |steps: &[(u32, &str)]| {
            let steps: String = steps.iter().map(|(n, name)| step(*n, name)).collect();
            format!("# A tutorial\n{steps}")
        };
        let check = |these: &[(u32, &str)]| steps(&tutorial(these), &formula, source);
        assert_eq!(
            check(&[(1, "a"), (2, "a"), (3, "b"), (4, "a")]),
            Ok("4 pieces of code, all in the source".into())
        );
        assert_eq!(check(&[(1, "a"), (2, "b")]).map(|_| ()), Ok(()));
        // A component without a step, and a step for something that is no component.
        assert_eq!(
            check(&[(1, "a"), (2, "a")]),
            Err("no step for {\"b\"}".into())
        );
        let unknown = check(&[(1, "a"), (2, "b"), (3, "c")]);
        assert_eq!(
            unknown,
            Err("Step 3: with [`c`](https://crates.io/crates/c): c is not in the formula".into())
        );
    }

    #[test]
    fn a_mark_that_is_left_is_found() {
        assert!(finished("README.md", "The page is 1 MB.\n").is_ok());
        let left = finished("README.md", "# A\nThe page is @@SIZE@@.\n");
        assert_eq!(
            left.unwrap_err(),
            "README.md is not finished: The page is @@SIZE@@."
        );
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
