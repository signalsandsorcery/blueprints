//! Building a blueprint's web page as one self-contained HTML file.
//!
//! There is no bundler. A web crate has a folder `page/` with `index.html`, `style.css`, `worklet.js`, `app.js` and
//! `test.js`. [`page`] compiles the crate's library to WebAssembly and puts it and the texts into `index.html` where the
//! page names them. The three scripts come after the shared ones of the same purpose in this crate's `page/`, and
//! Glyphwork's slider comes first of all.
//! `test.html` is the same page with the tests at the end of its script.

use std::path::Path;
use std::process::Command;
use std::{env, fs};

const TARGET: &str = "wasm32-unknown-unknown";

/// Where the page shows the README's section "The formula".
const FORMULA: &str = "<!-- the formula -->";
/// Where this repository's files can be read.
const SOURCE: &str = "https://github.com/signalsandsorcery/blueprints/blob/main/blueprints";

/// Build the page of the web crate in folder `web`, whose library is called `library`, and write
/// `dist/<name>.html` and `dist/test.html` there. Prints what it did, and ends the program if it could not.
pub fn page(web: &str, library: &str, name: &str) {
    if let Err(error) = run(Path::new(web), library, name) {
        eprintln!("build-page: {error}");
        std::process::exit(1);
    }
}

fn run(web: &Path, library: &str, name: &str) -> Result<(), String> {
    let shared = Path::new(env!("CARGO_MANIFEST_DIR"));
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
    let app = format!(
        "{}\n{}",
        text(shared, "slider.js")?,
        both("sound.js", "app.js")?
    );
    let shell = text(web, "index.html")?;
    let shell = put(&shell, "/* style.css */", &text(web, "style.css")?)?;
    let shell = put(
        &shell,
        "/* worklet.js */",
        &both("worklet.js", "worklet.js")?,
    )?;
    let shell = put(&shell, "/* engine.wasm */", &base64(&wasm))?;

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
    for (name, script) in [
        (format!("{name}.html"), app.clone()),
        ("test.html".into(), app + &both("test.js", "test.js")?),
    ] {
        let html = put(&shell, "/* app.js */", &script)?;
        let path = dist.join(&name);
        fs::write(&path, &html).map_err(|e| format!("{}: {e}", path.display()))?;
        println!("{} KiB  {}", html.len().div_ceil(1024), path.display());
    }
    Ok(())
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
    read(
        &target
            .join(TARGET)
            .join("release")
            .join(format!("{library}.wasm")),
    )
}

/// The section "The formula" of the blueprint's README as HTML, so that it is written once. It has paragraphs, `###`
/// headings, lists and one table; in them links, code and bold text.
fn formula(web: &Path) -> Result<String, String> {
    let folder = web.canonicalize().map_err(|e| e.to_string())?;
    let folder = folder.parent().ok_or("the web crate has no parent")?;
    let name = folder.file_name().unwrap_or_default().to_string_lossy();
    let readme = String::from_utf8(read(&folder.join("README.md"))?).map_err(|e| e.to_string())?;
    let readme = readme.replace("\r\n", "\n");
    let (_, rest) = readme
        .split_once("\n## The formula\n")
        .ok_or("README.md has no section \"The formula\"")?;
    let section = rest.split("\n## ").next().unwrap_or(rest);
    Ok(html(section, &format!("{SOURCE}/{name}/")))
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
