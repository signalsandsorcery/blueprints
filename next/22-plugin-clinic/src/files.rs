//! Which plug-in files are in a folder.

use std::fs;
use std::path::{Path, PathBuf};

/// Folders inside folders, at most this deep. A link that leads back to its own folder ends here.
const DEEPEST: usize = 12;

/// The plug-in files at `path`: itself, or all in the folder and the folders in it, by name. A plug-in is often a folder
/// itself (a bundle); nothing inside one is a plug-in of its own. The second list is what could not be read.
pub fn plug_ins(path: &Path) -> (Vec<PathBuf>, Vec<String>) {
    let (mut found, mut unread) = (Vec::new(), Vec::new());
    look(path, DEEPEST, &mut found, &mut unread);
    found.sort();
    (found, unread)
}

fn is_plug_in(path: &Path) -> bool {
    path.extension().is_some_and(|e| {
        e.eq_ignore_ascii_case("vst3")
            || (cfg!(target_os = "macos") && e.eq_ignore_ascii_case("component"))
    })
}

fn look(path: &Path, deeper: usize, found: &mut Vec<PathBuf>, unread: &mut Vec<String>) {
    if is_plug_in(path) {
        found.push(path.into());
        return;
    }
    let entries = match fs::read_dir(path) {
        Ok(entries) => entries,
        Err(e) => {
            unread.push(format!("{}: {e}", path.display()));
            return;
        }
    };
    for entry in entries {
        match entry {
            Ok(entry) if is_plug_in(&entry.path()) => found.push(entry.path()),
            Ok(entry) if deeper > 0 && entry.path().is_dir() => {
                look(&entry.path(), deeper - 1, found, unread);
            }
            Ok(_) => {}
            Err(e) => unread.push(format!("{}: {e}", path.display())),
        }
    }
}
