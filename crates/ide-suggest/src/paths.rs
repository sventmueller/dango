//! Folder and file names for the word being typed, relative to the session's folder or the home folder: listed by the
//! delayed stage, which keeps them for the instant stage until the folder changes.

use std::path::{Path, PathBuf};

use crate::folders::{self, Folders, Listing};

static NAMES: Folders = Folders::new(|entry| Some(folders::leads_to_folder(entry)));

/// Where the names for `word` are: the folder, the start of the name typed, and what of the word goes before each. Only
/// `~/` stands for the home folder; `~name` is another user's, which is not looked up.
fn place<'w>(word: &'w str, folder: &Path, home: &Path) -> (PathBuf, String, &'w str) {
    let expanded = match word.strip_prefix("~/") {
        Some(rest) => format!("{}/{rest}", home.display()),
        None => word.to_string(),
    };
    let (dir_part, name_part) = match expanded.rfind('/') {
        Some(at) => (&expanded[..=at], &expanded[at + 1..]),
        None => ("", expanded.as_str()),
    };
    let dir = if dir_part.starts_with('/') {
        Path::new(dir_part).to_path_buf()
    } else {
        folder.join(dir_part)
    };
    let typed_prefix = &word[..word.len() - name_part.len().min(word.len())];
    (dir, name_part.to_string(), typed_prefix)
}

/// The names of `listing` that complete `name_part`, after `typed_prefix`, sorted.
fn matching(listing: &Listing, name_part: &str, typed_prefix: &str) -> Vec<String> {
    let mut names: Vec<String> = listing
        .starting(name_part)
        .iter()
        .filter(|(name, _)| !name.starts_with('.') || name_part.starts_with('.'))
        .map(|(name, folder)| format!("{typed_prefix}{name}{}", if *folder { "/" } else { "" }))
        .collect();
    names.sort();
    names
}

/// The names that complete `word` in `folder`, sorted; a folder's name ends in `/`. Hidden files only when the word
/// asks for them with a leading dot. The folder is listed unless what was kept of it is still the same, so this is
/// for the delayed stage.
pub fn complete_path(word: &str, folder: &Path, home: &Path) -> Vec<String> {
    if word == "~" {
        return vec!["~/".into()];
    }
    let (dir, name_part, typed_prefix) = place(word, folder, home);
    matching(&NAMES.list(&dir), &name_part, typed_prefix)
}

/// `complete_path` from what was kept of the folder, nothing before it was listed, without touching the disk; with
/// the folder, which the delayed stage lists again in case it changed.
pub(crate) fn complete_path_kept(word: &str, folder: &Path, home: &Path) -> (Vec<String>, PathBuf) {
    if word == "~" {
        return (vec!["~/".into()], home.to_path_buf());
    }
    let (dir, name_part, typed_prefix) = place(word, folder, home);
    let names = NAMES
        .kept(&dir)
        .map(|(_, listing)| matching(&listing, &name_part, typed_prefix))
        .unwrap_or_default();
    (names, dir)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_complete_in_the_folder_with_folders_marked() {
        let dir = ide_core::testing::scratch("suggest-paths");
        std::fs::create_dir_all(dir.join("src/bin")).unwrap();
        std::fs::write(dir.join("src/main.rs"), "").unwrap();
        std::fs::write(dir.join(".hidden"), "").unwrap();
        assert_eq!(complete_path("sr", &dir, &dir), ["src/"]);
        assert_eq!(complete_path("src/", &dir, &dir), ["src/bin/", "src/main.rs"]);
        assert_eq!(complete_path("", &dir, &dir), ["src/"]);
        assert_eq!(complete_path(".h", &dir, &dir), [".hidden"]);
        assert_eq!(complete_path("~/sr", &dir, &dir), ["~/src/"]);
    }

    #[test]
    fn the_instant_stage_has_only_what_the_delayed_one_listed() {
        let dir = ide_core::testing::scratch("suggest-paths-kept");
        std::fs::create_dir_all(dir.join("src")).unwrap();
        let (none, folder) = complete_path_kept("sr", &dir, &dir);
        assert!(none.is_empty(), "not listed yet");
        assert_eq!(folder, dir.to_path_buf());
        complete_path("sr", &dir, &dir);
        assert_eq!(complete_path_kept("sr", &dir, &dir).0, ["src/"]);
        std::fs::write(dir.join("src.txt"), "").unwrap();
        assert_eq!(complete_path_kept("sr", &dir, &dir).0, ["src/"], "until listed again");
        assert_eq!(complete_path("sr", &dir, &dir), ["src.txt", "src/"]);
        assert_eq!(complete_path_kept("sr", &dir, &dir).0, ["src.txt", "src/"]);
    }

    #[test]
    fn a_lone_tilde_never_becomes_a_relative_name() {
        let dir = ide_core::testing::scratch("suggest-paths-tilde");
        let home = dir.join("me");
        std::fs::create_dir_all(&home).unwrap();
        let names = complete_path("~", &dir, &home);
        assert_eq!(names, ["~/"]);
        assert_eq!(complete_path_kept("~", &dir, &home).0, names);
        std::fs::create_dir_all(dir.join("measure")).unwrap();
        assert!(
            complete_path("~me", &dir, &home).is_empty(),
            "another user's home folder"
        );
    }
}
