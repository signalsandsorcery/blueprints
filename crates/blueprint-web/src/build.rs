//! Building a blueprint's web page as one self-contained HTML file.
//!
//! There is no bundler. A web crate has a folder `page/` with `index.html`, `style.css`, `worklet.js`, `app.js` and
//! `test.js`. [`page`] compiles the crate's library to WebAssembly and puts it and the texts into `index.html` where the
//! page names them. The three scripts come after the shared ones of the same purpose in this crate's `page/`, and
//! Glyphwork comes first of all.
//! `test.html` is the same page with the tests at the end of its script, and with `page/stand-in.js` before its first
//! script: a test page opens no real microphone and no real MIDI device, whatever its scripts ask for.
//!
//! A page that plays no sound takes none of the shared scripts: [`quiet_page`] is for it. Its `page/` has `worker.js`,
//! which runs the module beside the page, and `reader.js`, which comes before `app.js`. Of Glyphwork it gets the widgets
//! that it names, and nothing if it names none.
//!
//! Of Glyphwork a page with sound gets the slider alone, `page/slider.js`. A page whose `app.js` names `Glyphwork` gets the
//! widgets that it names instead, as `Glyphwork.bindKnob` or in `const { bindKnob, bindLine } = Glyphwork;`. Each
//! widget is a file of `page/glyphwork/`. A page that uses what no widget has gets `page/glyphwork.js`, which is all of
//! Glyphwork, and so does a page that hands `Glyphwork` on or gives it another name. A name that Glyphwork does not have
//! stops the build. All of these are copies that nobody edits: `page/glyphwork.from` says where they are from, and a test
//! compares them with the hashes written there.
//!
//! Every page ends with the same line: a link to the other examples and one to its own tutorial. No page writes it
//! itself. [`page`] puts it in, and its looks are in `page/more.css`.
//!
//! Some shared scripts are only for the pages whose `app.js` calls their function, also for a page without sound:
//! `fileBytes()` is in `page/file.js` and asks a file's size before its bytes, `dropFiles()` is in `page/drop.js` and takes
//! files that are dragged onto the page, `saveFile()` is in `page/save.js` and gives a person a file,
//! `keepInAddress()` is in `page/address.js` and keeps the work of a page over a reload, `clockText()` is in
//! `page/clock.js` and writes a time as a clock shows it, and `outlinePeaks()` is in `page/outline.js` and gives Glyphwork
//! the wave out of a sound's outline. Their tests come with them.

use std::path::{Path, PathBuf};
use std::process::Command;
use std::{env, fs};

const TARGET: &str = "wasm32-unknown-unknown";

/// The shared scripts that a page gets when its `app.js` calls their function: the call, the script, and what `test.html`
/// gets with it.
const BY_CALL: [(&str, &str, Option<&str>); 7] = [
    ("fileBytes(", "file.js", Some("file-test.js")),
    ("dropFiles(", "drop.js", Some("drop-test.js")),
    ("saveFile(", "save.js", Some("save-test.js")),
    ("keepInAddress(", "address.js", Some("address-test.js")),
    ("keepSteps(", "undo.js", Some("undo-test.js")),
    ("clockText(", "clock.js", Some("clock-test.js")),
    ("outlinePeaks(", "outline.js", Some("outline-test.js")),
];

/// Where the page shows the README's section "The formula".
const FORMULA: &str = "<!-- the formula -->";
/// Where this repository's files can be read.
const SOURCE: &str = "https://github.com/signalsandsorcery/blueprints/blob/main";
/// Where all examples can be opened.
const EXAMPLES: &str = "https://signalsandsorcery.com/examples/";

/// Build the page of the web crate in folder `web`, whose library is called `library`, and write
/// `dist/<name>.html` and `dist/test.html` there. Prints what it did, and ends the program if it could not.
pub fn page(web: &str, library: &str, name: &str) {
    done(run(Path::new(web), library, name, None));
}

/// [`page`] for a page that plays no sound. It has only its own scripts: `worker.js` goes where `index.html` names
/// it, `reader.js` goes before `app.js`, and `test.js` after them in `test.html`. Each of `files` is a file of `page/`
/// that the page carries with it: it goes where `index.html` has `/* <its name> */`, as base64.
pub fn quiet_page(web: &str, library: &str, name: &str, files: &[&str]) {
    done(run(Path::new(web), library, name, Some(files)));
}

fn done(built: Result<(), String>) {
    if let Err(error) = built {
        eprintln!("build-page: {error}");
        std::process::exit(1);
    }
}

/// `quiet` is `None` for a page with sound, and for one without it the files that it carries.
fn run(web: &Path, library: &str, name: &str, quiet: Option<&[&str]>) -> Result<(), String> {
    let shared = Path::new(env!("CARGO_MANIFEST_DIR"));
    // Cargo names the folder of the crate that it runs. Without Cargo it is the folder that the program was started in.
    let started =
        env::var_os("CARGO_MANIFEST_DIR").map_or_else(env::current_dir, |dir| Ok(dir.into()));
    one_repository(shared, web, &started.map_err(|e| e.to_string())?)?;
    let text = |folder: &Path, name: &str| {
        let text = read(&folder.join("page").join(name))?;
        let text = String::from_utf8(text).map_err(|e| format!("{name}: {e}"))?;
        // The same file on every system, however git checked it out.
        Ok::<String, String>(text.replace("\r\n", "\n"))
    };

    // The shared part and then the page's own, as one script each.
    let both = |common: &str, own: &str| {
        Ok::<String, String>(format!("{}\n{}", text(shared, common)?, text(web, own)?))
    };

    let wasm = compile(web, library)?;
    let shell = with_more(&text(web, "index.html")?, web)?;
    let style = format!("{}{}", text(web, "style.css")?, text(shared, "more.css")?);
    let shell = put(&shell, "/* style.css */", &style)?;
    let shell = put(&shell, "/* engine.wasm */", &base64(&wasm))?;
    let own = text(web, "app.js")?;
    let named = match code(&own).any(|line| line.contains("Glyphwork")) {
        true => widgets(&own, &parts(shared)?, &text(shared, "glyphwork.js")?)?,
        false => String::new(),
    };
    let (shell, app, tests) = match quiet {
        None => {
            let app = both("sound.js", "app.js")?;
            let widgets = match named.is_empty() {
                true => text(shared, "slider.js")?,
                false => named,
            };
            let app = format!("{widgets}\n{app}");
            let worklet = both("worklet.js", "worklet.js")?;
            let shell = put(&shell, "/* worklet.js */", &worklet)?;
            (shell, app, both("test.js", "test.js")?)
        }
        Some(files) => {
            let mut shell = put(&shell, "/* worker.js */", &text(web, "worker.js")?)?;
            for file in files {
                let bytes = read(&web.join("page").join(file))?;
                shell = put(&shell, &format!("/* {file} */"), &base64(&bytes))?;
            }
            let app = format!("{named}\n{}\n{own}", text(web, "reader.js")?);
            (shell, app, format!("\n{}", text(web, "test.js")?))
        }
    };

    let (mut app, mut tests) = (app, tests);
    for (_, script, test) in BY_CALL.iter().filter(|(call, ..)| own.contains(call)) {
        app = format!("{}\n{app}", text(shared, script)?);
        if let Some(test) = test {
            tests = format!("\n{}{tests}", text(shared, test)?);
        }
    }

    let shell = match shell.contains(FORMULA) {
        true => put(&shell, FORMULA, &formula(web)?)?,
        false => shell,
    };

    let dist = web.join("dist");
    fs::create_dir_all(&dist).map_err(|e| format!("{}: {e}", dist.display()))?;
    println!(
        "the engine is {} KiB of WebAssembly",
        wasm.len().div_ceil(1024)
    );
    let stand_in = text(shared, "stand-in.js")?;
    for (name, html) in pages(&shell, name, &app, &tests, &stand_in)? {
        let path = dist.join(&name);
        fs::write(&path, &html).map_err(|e| format!("{}: {e}", path.display()))?;
        println!("{} KiB  {}", html.len().div_ceil(1024), path.display());
    }
    Ok(())
}

/// Glyphwork's widgets, each as a script of its own.
fn parts(shared: &Path) -> Result<Vec<String>, String> {
    let folder = shared.join("page/glyphwork");
    let failed = |e: std::io::Error| format!("{}: {e}", folder.display());
    let mut files = Vec::new();
    for file in fs::read_dir(&folder).map_err(failed)? {
        files.push(file.map_err(failed)?.path());
    }
    files.sort();
    let mut parts = Vec::new();
    for file in files {
        let text =
            String::from_utf8(read(&file)?).map_err(|e| format!("{}: {e}", file.display()))?;
        parts.push(text.replace("\r\n", "\n"));
    }
    Ok(parts)
}

/// The parts with every name that `app` takes from `Glyphwork`, as one script. It is `whole` when a name is in no part
/// but there, and when `app` does more with `Glyphwork` than take from it by name.
fn widgets(app: &str, parts: &[String], whole: &str) -> Result<String, String> {
    if !by_name_alone(app) {
        return Ok(whole.into());
    }
    let parts: Vec<(&str, Vec<&str>)> = parts.iter().map(|part| (&**part, given(part))).collect();
    let mut wanted = Vec::new();
    for name in named(app) {
        let having = parts.iter().filter(|(_, names)| names.contains(&name));
        wanted.push((having.count(), name));
    }
    // A knob brings the slider with it, so what only one part has comes first.
    wanted.sort_unstable();
    let mut chosen: Vec<&(&str, Vec<&str>)> = Vec::new();
    for (_, name) in wanted {
        if chosen.iter().any(|(_, names)| names.contains(&name)) {
            continue;
        }
        let having = parts.iter().filter(|(_, names)| names.contains(&name));
        match having.min_by_key(|(part, _)| part.len()) {
            Some(part) => chosen.push(part),
            None if !name.starts_with("bind") && whole.contains(&format!("function {name}(")) => {
                return Ok(whole.into());
            }
            None => {
                return Err(format!(
                    "app.js uses Glyphwork.{name}, and no file in crates/blueprint-web/page/glyphwork has it"
                ));
            }
        }
    }
    if chosen.is_empty() {
        return Ok(whole.into());
    }
    let texts: Vec<&str> = chosen.iter().map(|(part, _)| *part).collect();
    Ok(texts.join("\n"))
}

/// The lines of a script that are not comment. A page may name `Glyphwork` in a comment and use the slider that every page has.
fn code(app: &str) -> impl Iterator<Item = &str> {
    app.lines()
        .filter(|line| !line.trim_start().starts_with("//"))
}

/// Whether [`named`] sees everything that a script does with `Glyphwork`. A script that hands it on, or calls it something
/// else, can take a widget from it that nobody sees here. Lines of comment do not count.
fn by_name_alone(app: &str) -> bool {
    code(app).all(|line| {
        line.match_indices("Glyphwork").all(|(at, name)| {
            let (before, after) = (&line[..at], &line[at + name.len()..]);
            after.starts_with('.') || (before.ends_with("} = ") && after.starts_with(';'))
        })
    })
}

/// What a script takes from `Glyphwork` by name, each name once.
fn named(app: &str) -> Vec<&str> {
    let mut names = Vec::new();
    for after in app.split("Glyphwork.").skip(1) {
        let end = after.find(|c: char| !c.is_ascii_alphanumeric() && c != '_' && c != '$');
        names.push(&after[..end.unwrap_or(after.len())]);
    }
    let mut pieces: Vec<&str> = app.split("} = Glyphwork;").collect();
    pieces.pop();
    for before in pieces {
        if let Some((_, list)) = before.rsplit_once("const {") {
            // `name: own` takes `name`.
            names.extend(
                list.split(',')
                    .filter_map(|name| name.split(':').next())
                    .map(str::trim),
            );
        }
    }
    names.retain(|name| !name.is_empty());
    names.sort_unstable();
    names.dedup();
    names
}

/// The names that a part puts on `Glyphwork`. Glyphwork's build writes each module as `const <module> = (() => {`, with
/// its names in a line `return { a, b };`, and at the end `return { ...module, ...other };` for those it gives out.
fn given(part: &str) -> Vec<&str> {
    let mut modules: Vec<(&str, Vec<&str>)> = Vec::new();
    let mut given: Vec<&str> = Vec::new();
    for line in part.lines() {
        let between = |start: &str, end: &str| line.strip_prefix(start)?.strip_suffix(end);
        if let Some(module) = between("const ", " = (() => {") {
            modules.push((module, Vec::new()));
            continue;
        }
        for name in between("return { ", " };")
            .into_iter()
            .flat_map(|list| list.split(", "))
        {
            if let Some(module) = name.strip_prefix("...") {
                for (_, names) in modules.iter().filter(|(name, _)| *name == module) {
                    given.extend(names);
                }
            } else if let Some((_, names)) = modules.last_mut() {
                names.push(name);
            }
        }
    }
    given
}

/// Refuses to build when the files that go into the page are not those of the repository that this was started in.
///
/// This program knows the folders of its files from the moment it was compiled. Two copies of the repository that share
/// one target directory look the same to Cargo, so the one can run what was compiled in the other. The page would then
/// be made of the other one's files, and nothing would say so.
fn one_repository(shared: &Path, web: &Path, started: &Path) -> Result<(), String> {
    let root = |path: &Path| {
        let path = path.canonicalize().unwrap_or_else(|_| path.into());
        path.ancestors()
            .find(|folder| folder.join("crates/blueprint-web/page").is_dir())
            .map(Path::to_path_buf)
    };
    // Started outside of any copy, there is nothing to mix up but the two folders that this program knows.
    let here = root(started).or_else(|| root(web));
    for (what, folder) in [("shared files", shared), ("own files", web)] {
        let from = root(folder);
        if from.is_none() || from != here {
            let name =
                |root: Option<PathBuf>, or: &Path| root.unwrap_or(or.into()).display().to_string();
            return Err(format!(
                "the page's {what} would come from {}, but this was started in {}. Two copies of the repository share one \
                 target directory: give each its own with CARGO_TARGET_DIR",
                name(from, folder),
                name(here, started),
            ));
        }
    }
    Ok(())
}

/// The two files of a blueprint, by name: the page, and `test.html`, which is the page with its checks at the end of
/// its script and the stand-ins before its first one. The page itself has no stand-ins: it is the real thing.
fn pages(
    shell: &str,
    name: &str,
    app: &str,
    tests: &str,
    stand_in: &str,
) -> Result<[(String, String); 2], String> {
    Ok([
        (format!("{name}.html"), finished(shell, app, None)?),
        (
            "test.html".into(),
            finished(shell, &format!("{app}{tests}"), Some(stand_in))?,
        ),
    ])
}

/// The page with its script in it. A test page gets `stand_in` as a script of its own before its first one, so that it
/// has run before anything of the page does.
fn finished(shell: &str, script: &str, stand_in: Option<&str>) -> Result<String, String> {
    let html = put(shell, "/* app.js */", script)?;
    let Some(stand_in) = stand_in else {
        return Ok(html);
    };
    if stand_in.contains("</script") {
        return Err("the stand-ins would end their own script element".into());
    }
    let first = html.find("<script").ok_or("the page has no script")?;
    let (before, rest) = html.split_at(first);
    Ok(format!("{before}<script>\n{stand_in}</script>\n{rest}"))
}

fn read(path: &Path) -> Result<Vec<u8>, String> {
    fs::read(path).map_err(|e| format!("{}: {e}", path.display()))
}

/// Compile the library for the browser, beside this program's own build, and read the module.
fn compile(web: &Path, library: &str) -> Result<Vec<u8>, String> {
    let program = env::current_exe().map_err(|e| e.to_string())?;
    // This program is target/<profile>/build-page.
    let target = program
        .ancestors()
        .nth(2)
        .ok_or("cannot find the target directory")?;
    let cargo = env::var_os("CARGO").unwrap_or_else(|| "cargo".into());
    let built = Command::new(cargo)
        .current_dir(web)
        .env("CARGO_ENCODED_RUSTFLAGS", flags()?)
        .args(["rustc", "--release", "--locked", "--lib"])
        .args(["--target", TARGET, "--crate-type", "cdylib"])
        .args(["--config", "profile.release.lto=true"])
        .args(["--config", "profile.release.codegen-units=1"])
        .args(["--config", "profile.release.strip=true"])
        .arg("--target-dir")
        .arg(target)
        .status()
        .map_err(|e| format!("cargo: {e}"))?;
    if !built.success() {
        return Err(format!(
            "the engine did not compile. If the target is missing: rustup target add {TARGET}"
        ));
    }
    let wasm = read(
        &target
            .join(TARGET)
            .join("release")
            .join(format!("{library}.wasm")),
    )?;
    for (folder, _) in own_folders()? {
        if names(&wasm, &folder) {
            return Err(format!(
                "the engine names a folder of this computer: {folder}"
            ));
        }
    }
    let exports = exports(&wasm).ok_or("the engine's list of exports cannot be read")?;
    if let Some(name) = exports.iter().find(|name| is_from_c(name)) {
        return Err(format!(
            "the engine exports a function called {name}. Rust's own code calls the C function of that name, and would get \
             this one: give it another name"
        ));
    }
    Ok(wasm)
}

/// The names of what a module exports, or `None` if its bytes do not hold together.
fn exports(wasm: &[u8]) -> Option<Vec<&str>> {
    // Every number in a module has seven bits in each byte, the lowest first, and the eighth says that more follow.
    fn number(bytes: &mut &[u8]) -> Option<usize> {
        let mut value = 0;
        for shift in (0..32).step_by(7) {
            let (byte, rest) = bytes.split_first()?;
            *bytes = rest;
            value |= usize::from(byte & 0x7f) << shift;
            if byte & 0x80 == 0 {
                return Some(value);
            }
        }
        None
    }
    const EXPORTS: u8 = 7;
    // "\0asm" and the version, then one section after the other: what it is, how long, and its bytes.
    let mut rest = wasm.strip_prefix(b"\0asm")?.get(4..)?;
    while let Some((kind, after)) = rest.split_first() {
        rest = after;
        let length = number(&mut rest)?;
        let (mut section, next) = rest.split_at_checked(length)?;
        rest = next;
        if *kind != EXPORTS {
            continue;
        }
        let count = number(&mut section)?;
        let mut names = Vec::new();
        for _ in 0..count {
            let length = number(&mut section)?;
            let (name, after) = section.split_at_checked(length)?;
            names.push(std::str::from_utf8(name).ok()?);
            // What it is, a function or a memory, and its number.
            section = after.get(1..)?;
            number(&mut section)?;
        }
        return Some(names);
    }
    Some(Vec::new())
}

/// Whether this is the name of a C function that compiled Rust calls. Such a function that a page exports takes the other
/// one's place without a word, and the browser refuses the module or gets wrong numbers from it.
fn is_from_c(name: &str) -> bool {
    const MEMORY: [&str; 6] = ["memcpy", "memmove", "memset", "memcmp", "bcmp", "strlen"];
    const MATHS: &str = "acos acosh asin asinh atan atan2 atanh cbrt ceil copysign cos cosh erf erfc exp exp10 exp2 expm1 \
                         fabs fdim floor fma fmax fmin fmod frexp hypot ilogb ldexp lgamma lgamma_r log log10 log1p log2 \
                         logb modf nextafter pow remainder remquo rint round roundeven scalbn sin sincos sinh sqrt tan \
                         tanh tgamma trunc";
    // With an f at the end it is the one for 32 bits.
    let wide = name.strip_suffix('f').unwrap_or(name);
    MEMORY.contains(&name) || MATHS.split(' ').any(|maths| maths == name || maths == wide)
}

/// The folders of this computer that a module would name, each with the word that stands for it on the page. A module has
/// the file of every place where it could stop with an error in it, and by default that is the whole path, with the name
/// of the person who built it. Everybody who opens the page can read it.
fn own_folders() -> Result<Vec<(String, &'static str)>, String> {
    let home = env::home_dir().ok_or("cannot find the home folder")?;
    let cargo = env::var_os("CARGO_HOME").map_or_else(|| home.join(".cargo"), Into::into);
    let here = Path::new(env!("CARGO_MANIFEST_DIR"));
    let here = here
        .ancestors()
        .nth(2)
        .ok_or("cannot find the repository")?;
    // The last one that fits is the one the compiler takes, so the widest comes first.
    let folders = [
        (home.as_path(), "/home"),
        (&cargo, "/cargo"),
        (here, "/blueprints"),
    ];
    Ok(folders
        .into_iter()
        // In some containers the home folder is the root, which every path begins with.
        .filter(|(path, _)| path.parent().is_some())
        .map(|(path, word)| (path.display().to_string(), word))
        .collect())
}

/// The compiler's flags that are set already, and one more for each of [`own_folders`].
fn flags() -> Result<String, String> {
    let set = env::var("CARGO_ENCODED_RUSTFLAGS").or_else(|_| {
        env::var("RUSTFLAGS").map(|flags| flags.split_whitespace().collect::<Vec<_>>().join("\x1f"))
    });
    let own = own_folders()?;
    let own = own
        .iter()
        .map(|(folder, word)| format!("--remap-path-prefix={folder}={word}"));
    let all: Vec<String> = set
        .into_iter()
        .filter(|flags| !flags.is_empty())
        .chain(own)
        .collect();
    Ok(all.join("\x1f"))
}

fn names(wasm: &[u8], folder: &str) -> bool {
    wasm.windows(folder.len())
        .any(|bytes| bytes == folder.as_bytes())
}

/// The section "The formula" of the blueprint's README as HTML, so that it is written once. It has paragraphs, `###`
/// headings, lists and one table; in them links, code and bold text.
fn formula(web: &Path) -> Result<String, String> {
    let folder = web.canonicalize().map_err(|e| e.to_string())?;
    let folder = folder.parent().ok_or("the web crate has no parent")?;
    let readme = String::from_utf8(read(&folder.join("README.md"))?).map_err(|e| e.to_string())?;
    let readme = readme.replace("\r\n", "\n");
    let (_, rest) = readme
        .split_once("\n## The formula\n")
        .ok_or("README.md has no section \"The formula\"")?;
    let section = rest.split("\n## ").next().unwrap_or(rest);
    Ok(html(section, &address(folder)?))
}

/// `index.html` with the line that leads on from here: to all examples, and to the blueprint's tutorial, or to its README
/// if it has none. It is the last thing on the page, so it is the last stop of the Tab key and takes no room from the
/// controls. It opens another tab, because leaving the page would end the sound and lose what was made.
fn with_more(index: &str, web: &Path) -> Result<String, String> {
    let body = index.split("<script").next().unwrap_or(index);
    let end = ["</details>", "</main>"]
        .iter()
        .filter_map(|tag| Some(body.rfind(tag)? + tag.len()))
        .max()
        .ok_or("index.html must have <main> before its first script")?;
    let link = |to: &str, words: &str| {
        format!(
            "<a href=\"{to}\" target=\"_blank\" rel=\"noopener\" title=\"Opens in another tab\">{words}</a>\n"
        )
    };
    let folder = web.canonicalize().map_err(|e| e.to_string())?;
    let folder = folder.parent().ok_or("the web crate has no parent")?;
    let text = [("TUTORIAL.md", "Tutorial"), ("README.md", "Source")]
        .into_iter()
        .find(|(name, _)| folder.join(name).is_file());
    let mut links = link(EXAMPLES, "More examples");
    if let Some((name, words)) = text {
        links += &link(&format!("{}{name}", address(folder)?), words);
    }
    let (before, after) = index.split_at(end);
    Ok(format!(
        "{before}\n<nav class=\"more\" aria-label=\"Other pages\">\n{links}</nav>{after}"
    ))
}

/// Where a blueprint's files can be read, from its folder: a blueprint is in `blueprints/`, or in `next/` while it is
/// ahead of a release.
fn address(blueprint: &Path) -> Result<String, String> {
    let name = |path: &Path| Some(path.file_name()?.to_str()?.to_string());
    let (shelf, name) = blueprint
        .parent()
        .and_then(name)
        .zip(name(blueprint))
        .ok_or(format!("{}: not a blueprint's folder", blueprint.display()))?;
    Ok(format!("{SOURCE}/{shelf}/{name}/"))
}

/// The Markdown that [`formula`] names, as HTML. `base` goes before links to files.
fn html(markdown: &str, base: &str) -> String {
    let mut out = String::new();
    for block in markdown.trim().split("\n\n").map(str::trim) {
        let lines: Vec<&str> = block.lines().collect();
        if let Some(heading) = block.strip_prefix("### ") {
            out += &format!("<h3>{}</h3>\n", inline(heading, base));
        } else if block.starts_with('|') {
            out += "<table>\n";
            for (n, line) in lines.iter().enumerate().filter(|(n, _)| *n != 1) {
                let tag = if n == 0 { "th" } else { "td" };
                let cells = line.trim_matches('|').split('|').map(str::trim);
                let row: String = cells
                    .map(|cell| format!("<{tag}>{}</{tag}>", inline(cell, base)))
                    .collect();
                out += &format!("<tr>{row}</tr>\n");
            }
            out += "</table>\n";
        } else if let Some(list) = block.strip_prefix("- ") {
            let items = list.split("\n- ");
            let items: String = items
                .map(|item| format!("<li>{}</li>\n", inline(item, base)))
                .collect();
            out += &format!("<ul>\n{items}</ul>\n");
        } else {
            out += &format!("<p>{}</p>\n", inline(block, base));
        }
    }
    out
}

fn inline(text: &str, base: &str) -> String {
    let text = text.replace('&', "&amp;").replace('<', "&lt;");
    let mut out = String::new();
    let mut rest = text.as_str();
    // Links first: [words](address).
    while let Some((before, words, address, after)) = rest.split_once('[').and_then(|(b, r)| {
        let (words, r) = r.split_once("](")?;
        let (address, after) = r.split_once(')')?;
        Some((b, words, address, after))
    }) {
        let start = if address.starts_with("https:") {
            ""
        } else {
            base
        };
        out += &format!("{before}<a href=\"{start}{address}\">{words}</a>");
        rest = after;
    }
    out += rest;
    for (mark, tag) in [("**", "b"), ("`", "code")] {
        let mut parts = out.split(mark);
        let mut made = parts.next().unwrap_or_default().to_string();
        for (n, part) in parts.enumerate() {
            let end = if n % 2 == 0 { "" } else { "/" };
            made += &format!("<{end}{tag}>{part}");
        }
        out = made;
    }
    out
}

/// Put `content` in the one place `shell` has `mark`.
fn put(shell: &str, mark: &str, content: &str) -> Result<String, String> {
    // "</script" would end the element it is put into, whatever the script means by it.
    if content.contains("</script") || content.contains("</style") {
        return Err(format!("the text for {mark} has a closing tag in it"));
    }
    match shell.split_once(mark) {
        Some((before, after)) if !after.contains(mark) => Ok(format!("{before}{content}{after}")),
        _ => Err(format!("index.html must have {mark} once")),
    }
}

fn base64(bytes: &[u8]) -> String {
    const DIGITS: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut text = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for three in bytes.chunks(3) {
        let at = |i: usize| u32::from(three.get(i).copied().unwrap_or(0));
        let bits = at(0) << 16 | at(1) << 8 | at(2);
        for digit in 0..4 {
            let value = (bits >> (18 - 6 * digit)) & 63;
            text.push(if digit <= three.len() {
                char::from(DIGITS[value as usize])
            } else {
                '='
            });
        }
    }
    text
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn base64_matches_the_standard_examples() {
        for (plain, coded) in [
            ("", ""),
            ("f", "Zg=="),
            ("fo", "Zm8="),
            ("foo", "Zm9v"),
            ("foobar", "Zm9vYmFy"),
        ] {
            assert_eq!(base64(plain.as_bytes()), coded);
        }
    }

    #[test]
    fn only_a_test_page_has_the_stand_ins_and_has_them_before_its_first_script() {
        let shared = Path::new(env!("CARGO_MANIFEST_DIR")).join("page");
        let stand_in = fs::read_to_string(shared.join("stand-in.js")).unwrap();
        // What a driver looks for, and the two ways a page asks for a device.
        for word in [
            "window.__standIn = true",
            "window.__asked += 1",
            "'mediaDevices'",
            "'requestMIDIAccess'",
        ] {
            assert!(stand_in.contains(word), "{word}");
        }
        let shell = "<head><style></style></head>\n<body>\n<script type=\"text/plain\" id=\"worklet\">w</script>\n\
                     <script type=\"module\">\n/* app.js */\n</script>\n</body>";
        let [(page_name, page), (test_name, test)] =
            pages(shell, "looper", "play();", "\nchecks();", &stand_in).unwrap();
        assert_eq!(
            (page_name.as_str(), test_name.as_str()),
            ("looper.html", "test.html")
        );
        assert!(!page.contains("__standIn") && !page.contains("requestMIDIAccess"));
        assert_eq!(page.matches("<script").count(), 2);
        assert!(page.contains("play();") && !page.contains("checks();"));
        let (mark, first_of_the_page) = (
            test.find("__standIn").unwrap(),
            test.find("<script type").unwrap(),
        );
        assert!(mark < first_of_the_page);
        assert_eq!(test.matches("<script").count(), 3);
        // Without the stand-ins a test page is the page with its checks, to the letter.
        assert_eq!(
            test.replace(&format!("<script>\n{stand_in}</script>\n"), ""),
            finished(shell, "play();\nchecks();", None).unwrap()
        );
        assert!(finished("<body>/* app.js */</body>", "", Some(&stand_in)).is_err());
        assert!(finished(shell, "", Some("</script>")).is_err());
    }

    #[test]
    fn a_module_does_not_name_a_folder_of_this_computer() {
        let flags = flags().unwrap();
        for (folder, word) in own_folders().unwrap() {
            let flag = format!("--remap-path-prefix={folder}={word}");
            assert!(flags.split('\x1f').any(|one| one == flag), "{flag}");
            assert!(names(format!("\0{folder}/a.rs\0").as_bytes(), &folder));
            assert!(!names(format!("\0{word}/a.rs\0").as_bytes(), &folder));
        }
        assert!(!names(b"short", "longer than the module"));
    }

    #[test]
    fn what_a_module_exports_must_not_have_the_name_of_a_c_function() {
        // A section to be passed over, one of 130 bytes, and the exports: a memory and two functions.
        let mut wasm = b"\0asm\x01\0\0\0\x01\x01\0".to_vec();
        wasm.extend([&[0, 0x82, 0x01][..], &[9; 130]].concat());
        wasm.extend(b"\x07\x1a\x03\x06memory\x02\0\x05round\0\x81\x01\x04play\0\x02");
        assert_eq!(exports(&wasm), Some(vec!["memory", "round", "play"]));
        assert_eq!(exports(&wasm[..11]), Some(Vec::new()));
        for cut in [0, 7, 12, 60, wasm.len() - 1] {
            assert_eq!(exports(&wasm[..cut]), None, "{cut} bytes");
        }
        for name in ["round", "roundf", "erf", "fmodf", "memcpy", "log2"] {
            assert!(is_from_c(name), "{name}");
        }
        for name in ["rounds", "play", "rate", "f", "ef", "memory", "set_speed"] {
            assert!(!is_from_c(name), "{name}");
        }
    }

    #[test]
    fn every_page_leads_on_to_the_other_examples_and_to_its_tutorial() {
        let shared = Path::new(env!("CARGO_MANIFEST_DIR"));
        let root = shared.join("../..").canonicalize().unwrap();
        let mut pages = 0;
        for shelf in ["blueprints", "next"] {
            for blueprint in fs::read_dir(root.join(shelf)).unwrap() {
                let folder = blueprint.unwrap().path();
                let web = folder.join("web");
                let Ok(index) = fs::read_to_string(web.join("page/index.html")) else {
                    continue;
                };
                pages += 1;
                let name = folder.file_name().unwrap().to_str().unwrap();
                assert!(!index.contains("class=\"more\""), "{name} has its own");
                let page = with_more(&index.replace("\r\n", "\n"), &web).unwrap();
                assert_eq!(page.matches("<nav class=\"more\"").count(), 1, "{name}");
                let (before, rest) = page.split_once("<nav class=\"more\"").unwrap();
                let (line, after) = rest.split_once("</nav>").unwrap();
                for to in [
                    EXAMPLES.to_string(),
                    format!("{SOURCE}/{shelf}/{name}/TUTORIAL.md"),
                ] {
                    let link = format!("<a href=\"{to}\" target=\"_blank\" rel=\"noopener\"");
                    assert_eq!(line.matches(&link).count(), 1, "{name}: {to}");
                }
                assert!(line.contains(">Tutorial</a>"), "{name}");
                // Under all controls, and the last stop of the Tab key.
                assert!(before.contains("</main>"), "{name}");
                let body = after.split("<script").next().unwrap();
                let shown = body.split("<template").next().unwrap();
                for stop in ["<button", "<input", "<select", "<a ", "tabindex"] {
                    assert!(!shown.contains(stop), "{name}: {stop} after the line");
                }
            }
        }
        assert!(pages >= 20, "only {pages} pages were found");
        // With nothing to read about it there is only the first link, and without a tutorial the second is to the README.
        let folder = env::temp_dir().join(format!("blueprint-web-more-{}", std::process::id()));
        fs::create_dir_all(folder.join("web")).unwrap();
        let alone = with_more("<main></main>", &folder.join("web"));
        fs::write(folder.join("README.md"), "").unwrap();
        let source = with_more("<main></main>", &folder.join("web"));
        fs::remove_dir_all(&folder).unwrap();
        assert_eq!(alone.unwrap().matches("<a ").count(), 1);
        let source = source.unwrap();
        assert_eq!(source.matches("<a ").count(), 2);
        assert!(source.contains("/README.md\"") && source.contains(">Source</a>"));
        assert!(with_more("no page", shared).is_err());
    }

    #[test]
    fn a_page_is_made_of_one_copy_of_the_repository() {
        let all = env::temp_dir().join(format!("blueprint-web-{}", std::process::id()));
        let made = |copy: &str| {
            let root = all.join(copy);
            fs::create_dir_all(root.join("crates/blueprint-web/page")).unwrap();
            fs::create_dir_all(root.join("next/one/web")).unwrap();
            let root = root.canonicalize().unwrap();
            (root.join("crates/blueprint-web"), root.join("next/one/web"))
        };
        let (shared, web) = made("mine");
        let (other_shared, other_web) = made("other");
        assert_eq!(one_repository(&shared, &web, &web), Ok(()));
        assert_eq!(one_repository(&shared, &web, &shared), Ok(()));
        assert_eq!(one_repository(&shared, &web, &env::temp_dir()), Ok(()));
        for (shared, web, started) in [
            (&other_shared, &web, &web),
            (&shared, &other_web, &web),
            (&other_shared, &other_web, &web),
            (&other_shared, &web, &env::temp_dir()),
        ] {
            let refused = one_repository(shared, web, started).unwrap_err();
            for copy in ["mine", "other"] {
                let folder = all.canonicalize().unwrap().join(copy);
                assert!(refused.contains(&folder.display().to_string()), "{refused}");
            }
        }
        fs::remove_dir_all(&all).unwrap();
    }

    /// SHA-256, as `shasum -a 256` gives it.
    fn sha256(bytes: &[u8]) -> String {
        // The fractional parts of the cube roots of the first 64 primes, and of the square roots of the first 8.
        let primes = (2u32..).filter(|n| (2..*n).all(|d| n % d != 0));
        let part = |root: f64| (root.fract() * 4_294_967_296.0) as u32;
        let k: Vec<u32> = primes
            .clone()
            .take(64)
            .map(|p| part(f64::from(p).cbrt()))
            .collect();
        let mut hash: Vec<u32> = primes.take(8).map(|p| part(f64::from(p).sqrt())).collect();
        let mut message = bytes.to_vec();
        message.push(0x80);
        while message.len() % 64 != 56 {
            message.push(0);
        }
        message.extend((bytes.len() as u64 * 8).to_be_bytes());
        for chunk in message.chunks(64) {
            let mut w = [0u32; 64];
            for (word, four) in w.iter_mut().zip(chunk.chunks(4)) {
                *word = u32::from_be_bytes([four[0], four[1], four[2], four[3]]);
            }
            for i in 16..64 {
                let (a, b) = (w[i - 15], w[i - 2]);
                let s0 = a.rotate_right(7) ^ a.rotate_right(18) ^ (a >> 3);
                let s1 = b.rotate_right(17) ^ b.rotate_right(19) ^ (b >> 10);
                w[i] = w[i - 16]
                    .wrapping_add(s0)
                    .wrapping_add(w[i - 7])
                    .wrapping_add(s1);
            }
            let mut v: [u32; 8] = hash.clone().try_into().unwrap();
            for i in 0..64 {
                let s1 = v[4].rotate_right(6) ^ v[4].rotate_right(11) ^ v[4].rotate_right(25);
                let choice = (v[4] & v[5]) ^ (!v[4] & v[6]);
                let one = v[7]
                    .wrapping_add(s1)
                    .wrapping_add(choice)
                    .wrapping_add(k[i])
                    .wrapping_add(w[i]);
                let s0 = v[0].rotate_right(2) ^ v[0].rotate_right(13) ^ v[0].rotate_right(22);
                let most = (v[0] & v[1]) ^ (v[0] & v[2]) ^ (v[1] & v[2]);
                v = [
                    one.wrapping_add(s0).wrapping_add(most),
                    v[0],
                    v[1],
                    v[2],
                    v[3].wrapping_add(one),
                    v[4],
                    v[5],
                    v[6],
                ];
            }
            for (sum, add) in hash.iter_mut().zip(v) {
                *sum = sum.wrapping_add(add);
            }
        }
        hash.iter().map(|word| format!("{word:08x}")).collect()
    }

    #[test]
    fn the_hash_is_the_standard_one() {
        assert_eq!(
            sha256(b"abc"),
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
        assert_eq!(
            sha256(b""),
            "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855"
        );
        // Longer than one block of 64 bytes.
        let long = [b'a'; 150];
        assert_eq!(
            sha256(&long),
            "7595af82ae2fa59cd9bf3b4405d31c69b98de71fed5945fd777d8ab3b393a85f"
        );
    }

    #[test]
    fn a_script_that_a_page_gets_by_a_call_has_that_function() {
        let shared = Path::new(env!("CARGO_MANIFEST_DIR")).join("page");
        for (call, script, test) in BY_CALL {
            let text = fs::read_to_string(shared.join(script)).unwrap();
            assert!(text.contains(&format!("function {call}")), "{script}");
            // The first thing in it says how a page comes to have it.
            let name = call.trim_end_matches('(');
            assert!(
                text.lines()
                    .next()
                    .unwrap()
                    .contains(&format!("names {name}()")),
                "{script}"
            );
            assert!(
                test.is_none_or(|test| shared.join(test).is_file()),
                "{script}"
            );
        }
    }

    #[test]
    fn a_page_gets_the_widgets_that_it_names() {
        let shared = Path::new(env!("CARGO_MANIFEST_DIR"));
        let parts = parts(shared).unwrap();
        let whole = fs::read_to_string(shared.join("page/glyphwork.js")).unwrap();
        let page = |app: &str| widgets(app, &parts, &whole);
        let has = |script: &str, name: &str| script.matches(&format!("function {name}(")).count();

        // The knob's file has the slider in it, so the slider's own is not there as well.
        let script =
            page("Glyphwork.bindSlider(a);\nconst { bindMeter, bindKnob: dial } = Glyphwork;\n")
                .unwrap();
        for (name, times) in [
            ("bindKnob", 1),
            ("bindSlider", 1),
            ("bindMeter", 1),
            ("bindWaveform", 0),
            ("bindPianoRoll", 0),
        ] {
            assert_eq!(has(&script, name), times, "{name}");
        }
        assert!(script.len() < whole.len() / 4);
        // A scale is in every file: it asks for none of its own, wherever it is named.
        let script =
            page("const scale = Glyphwork.ratioScale(1, 2); Glyphwork.bindCurve(a, b, { scale });")
                .unwrap();
        assert_eq!(
            (has(&script, "bindCurve"), has(&script, "ratioScale")),
            (1, 1)
        );
        // Only the whole file has the helpers, and it is the answer when nothing is taken by name.
        assert_eq!(
            page("Glyphwork.bindKnob(a); Glyphwork.formatTransport(b);").unwrap(),
            whole
        );
        assert_eq!(
            page("// Glyphwork's widgets\nuse(Glyphwork);").unwrap(),
            whole
        );
        // A comment alone takes nothing.
        let said = "// The slider is Glyphwork's.\n  // Glyphwork, too\nbindSlider(a);";
        assert_eq!(code(said).collect::<Vec<_>>(), ["bindSlider(a);"]);
        // What is taken by a way that the build cannot follow could be any of them.
        for app in [
            "Glyphwork.bindKnob(a);\nconst all = Glyphwork;\nall.bindMeter(b);",
            "Glyphwork.bindKnob(a);\nmeter(Glyphwork, b);",
            "Glyphwork.bindKnob(a);\nGlyphwork['bindMeter'](b);",
        ] {
            assert_eq!(page(app).unwrap(), whole, "{app}");
        }
        // A widget without a file, and a slip of the pen.
        for name in ["bindNothing", "ratioScales"] {
            let error = page(&format!("Glyphwork.bindKnob(a); Glyphwork.{name}(b);")).unwrap_err();
            assert!(error.contains(&format!("Glyphwork.{name},")), "{error}");
        }
    }

    #[test]
    fn nobody_has_edited_the_copy_of_glyphwork() {
        let page = Path::new(env!("CARGO_MANIFEST_DIR")).join("page");
        let text = |name: &str| {
            String::from_utf8(read(&page.join(name)).unwrap())
                .unwrap()
                .replace("\r\n", "\n")
        };
        let from = text("glyphwork.from");
        let field = |name: &str| {
            let line = from.lines().find(|line| line.starts_with(name));
            line.map(|line| line[name.len()..].trim().to_string())
                .unwrap_or_else(|| panic!("no line {name}"))
        };
        let mut listed = Vec::new();
        for line in from.lines().filter_map(|line| line.strip_prefix("sha256")) {
            let (hash, name) = line.trim().split_once("  ").unwrap();
            assert_eq!(
                sha256(text(name).as_bytes()),
                hash,
                "page/{name} was changed: take it from Glyphwork again"
            );
            listed.push(name.to_string());
        }
        let mut there = vec!["glyphwork.js".to_string()];
        for file in fs::read_dir(page.join("glyphwork")).unwrap() {
            there.push(format!("glyphwork/{}", file.unwrap().file_name().display()));
        }
        listed.sort();
        there.sort();
        assert_eq!(listed, there);
        // A whole commit of our own repository, and a licence.
        let commit = field("commit");
        assert!(
            commit.len() == 40 && commit.bytes().all(|b| b.is_ascii_hexdigit()),
            "{commit}"
        );
        assert!(field("from").starts_with("https://github.com/signalsandsorcery/"));
        assert_eq!(field("license"), "MIT");
    }

    #[test]
    fn a_blueprints_files_are_read_where_its_folder_is() {
        let at = |folder: &str| address(Path::new(folder)).unwrap();
        let main = "https://github.com/signalsandsorcery/blueprints/blob/main";
        assert_eq!(
            at("/clone/blueprints/12-music-theory-explorer"),
            format!("{main}/blueprints/12-music-theory-explorer/")
        );
        assert_eq!(
            at("/clone/next/32-build-your-own-synth"),
            format!("{main}/next/32-build-your-own-synth/")
        );
        assert!(address(Path::new("/")).is_err());
    }

    #[test]
    fn the_formula_becomes_html() {
        let markdown = "One **bold** `a<b`.\n\n| A | B |\n| --- | --- |\n| [`x`](https://x.y/x) | [f](src/f.rs) |\n\n- a\n- b\n";
        assert_eq!(
            html(markdown, "https://base/"),
            "<p>One <b>bold</b> <code>a&lt;b</code>.</p>\n<table>\n<tr><th>A</th><th>B</th></tr>\n\
             <tr><td><a href=\"https://x.y/x\"><code>x</code></a></td><td><a href=\"https://base/src/f.rs\">f</a></td></tr>\n\
             </table>\n<ul>\n<li>a</li>\n<li>b</li>\n</ul>\n"
        );
    }

    #[test]
    fn a_mark_is_filled_once_and_a_closing_tag_is_refused() {
        assert_eq!(put("a/*x*/b", "/*x*/", "1").unwrap(), "a1b");
        assert!(put("ab", "/*x*/", "1").is_err());
        assert!(put("/*x*//*x*/", "/*x*/", "1").is_err());
        assert!(put("/*x*/", "/*x*/", "</script>").is_err());
    }
}
