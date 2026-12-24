//! Building a blueprint's web page as one self-contained HTML file.
//!
//! There is no bundler. A web crate has a folder `page/` with `index.html`, `style.css`, `worklet.js`, `app.js` and
//! `test.js`. [`page`] compiles the crate's library to WebAssembly and puts it and the texts into `index.html` where the
//! page names them. The three scripts come after the shared ones of the same purpose in this crate's `page/`.
//! `test.html` is the same page with the tests at the end of its script.

use std::path::Path;
use std::process::Command;
use std::{env, fs};

const TARGET: &str = "wasm32-unknown-unknown";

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
    let app = both("sound.js", "app.js")?;
    let shell = text(web, "index.html")?;
    let shell = put(&shell, "/* style.css */", &text(web, "style.css")?)?;
    let shell = put(
        &shell,
        "/* worklet.js */",
        &both("worklet.js", "worklet.js")?,
    )?;
    let shell = put(&shell, "/* engine.wasm */", &base64(&wasm))?;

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
    fn a_mark_is_filled_once_and_a_closing_tag_is_refused() {
        assert_eq!(put("a/*x*/b", "/*x*/", "1").unwrap(), "a1b");
        assert!(put("ab", "/*x*/", "1").is_err());
        assert!(put("/*x*//*x*/", "/*x*/", "1").is_err());
        assert!(put("/*x*/", "/*x*/", "</script>").is_err());
    }
}
