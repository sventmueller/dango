//! The files git tracks in the project, read from git's index file without running git, so quick open also finds the
//! tracked files an ignore rule covers, as git itself does not ignore them.
//!
//! The format is git's `Documentation/gitformat-index.txt`, versions 2 to 4. A split index names a second file this
//! does not read; it and anything unreadable give no tracked files, and quick open then shows what the rules let
//! through.

use std::fs;
use std::path::{Path, PathBuf};

use ide_git_files as git_files;

use crate::rules::GIT_DIR;

/// Bytes of the fixed fields before an entry's object id: times, device, inode, mode, ids and size.
const STAT: usize = 40;
const GITLINK: u32 = 0o160000;
const DIRECTORY: u32 = 0o040000;

/// The files git tracks below `root`, relative to it with `/` between folders; empty outside a repository or for an
/// index this cannot read.
pub(crate) fn files(root: &Path) -> Vec<String> {
    let Some((top, git_dir)) = repository(root) else {
        return Vec::new();
    };
    let Ok(prefix) = root.strip_prefix(&top) else {
        return Vec::new();
    };
    let Some(prefix) = prefix.to_str() else {
        return Vec::new();
    };
    let Ok(bytes) = fs::read(git_dir.join("index")) else {
        return Vec::new();
    };
    let Some(paths) = parse(&bytes, hash_len(&git_dir)) else {
        return Vec::new();
    };
    if prefix.is_empty() {
        return paths;
    }
    let prefix = format!("{prefix}/");
    paths
        .into_iter()
        .filter_map(|path| path.strip_prefix(&prefix).map(str::to_string))
        .collect()
}

/// The work tree `root` lies in and its git folder, following a `.git` file as worktrees and submodules have.
fn repository(root: &Path) -> Option<(PathBuf, PathBuf)> {
    let top = root.ancestors().find(|dir| dir.join(GIT_DIR).exists())?;
    let dot_git = top.join(GIT_DIR);
    if dot_git.is_dir() {
        return Some((top.to_path_buf(), dot_git));
    }
    let text = fs::read_to_string(&dot_git).ok()?;
    let linked = git_files::gitdir_of(&text)?;
    Some((top.to_path_buf(), git_files::relative_to(top, linked)))
}

/// The length of an object id in the repository of `git_dir`: 32 bytes for SHA-256, else 20.
fn hash_len(git_dir: &Path) -> usize {
    let common = fs::read_to_string(git_dir.join("commondir")).map_or_else(
        |_| git_dir.to_path_buf(),
        |dir| git_files::relative_to(git_dir, git_files::git_path(&dir)),
    );
    let config = fs::read_to_string(common.join("config")).unwrap_or_default();
    let sha256 = config.lines().any(|line| {
        let line = line.trim().to_ascii_lowercase();
        line.starts_with("objectformat") && line.ends_with("sha256")
    });
    if sha256 { 32 } else { 20 }
}

/// The paths of the files in an index whose object ids are `hash` bytes long, each once; `None` for one this cannot
/// read.
pub(crate) fn parse(bytes: &[u8], hash: usize) -> Option<Vec<String>> {
    if bytes.get(..4)? != b"DIRC" {
        return None;
    }
    let version = be32(bytes, 4)?;
    if !(2..=4).contains(&version) {
        return None;
    }
    let count = be32(bytes, 8)?;
    let mut at = 12;
    let mut paths = Vec::new();
    let mut previous: Vec<u8> = Vec::new();
    for _ in 0..count {
        let start = at;
        let mode = be32(bytes, start + 24)?;
        let flags = u16::from_be_bytes(
            bytes
                .get(start + STAT + hash..start + STAT + hash + 2)?
                .try_into()
                .ok()?,
        );
        at = start + STAT + hash + 2;
        if version >= 3 && flags & 0x4000 != 0 {
            at += 2;
        }
        let name = if version == 4 {
            let (strip, used) = offset_varint(bytes.get(at..)?)?;
            at += used;
            let end = at + bytes.get(at..)?.iter().position(|&b| b == 0)?;
            let keep = previous.len().checked_sub(strip)?;
            previous.truncate(keep);
            previous.extend_from_slice(&bytes[at..end]);
            at = end + 1;
            previous.clone()
        } else {
            let end = at + bytes.get(at..)?.iter().position(|&b| b == 0)?;
            let name = bytes[at..end].to_vec();
            at = start + ((end - start + 8) & !7);
            name
        };
        let stage = (flags >> 12) & 3;
        if mode != GITLINK && mode & 0o170000 != DIRECTORY && stage <= 1 {
            paths.extend(String::from_utf8(name).ok());
        }
    }
    if names_a_split_index(bytes, at, hash) {
        return None;
    }
    paths.dedup();
    Some(paths)
}

/// Whether the extensions from `at` on include `link`, whose entries lie in a second index file.
fn names_a_split_index(bytes: &[u8], mut at: usize, hash: usize) -> bool {
    while at + 8 + hash <= bytes.len() {
        if &bytes[at..at + 4] == b"link" {
            return true;
        }
        let Some(size) = be32(bytes, at + 4).and_then(|size| usize::try_from(size).ok()) else {
            return false;
        };
        at += 8 + size;
    }
    false
}

fn be32(bytes: &[u8], at: usize) -> Option<u32> {
    Some(u32::from_be_bytes(bytes.get(at..at + 4)?.try_into().ok()?))
}

/// Git's offset varint of index version 4, which adds one for every byte that follows; the value and the bytes it
/// took.
fn offset_varint(bytes: &[u8]) -> Option<(usize, usize)> {
    let mut used = 0;
    let mut byte = *bytes.first()?;
    let mut value = usize::from(byte & 0x7f);
    while byte & 0x80 != 0 {
        used += 1;
        byte = *bytes.get(used)?;
        value = value.checked_add(1)?.checked_mul(128)? + usize::from(byte & 0x7f);
    }
    Some((value, used + 1))
}

#[cfg(test)]
mod tests {
    use std::process::Command;

    use super::*;
    use crate::testing::{scratch, write};

    fn git(root: &Path, args: &[&str]) {
        let status = Command::new("git")
            .args(["-c", "user.name=t", "-c", "user.email=t@example.org"])
            .args(args)
            .current_dir(root)
            .output()
            .expect("git runs");
        assert!(
            status.status.success(),
            "git {args:?}: {}",
            String::from_utf8_lossy(&status.stderr)
        );
    }

    fn repo(version: &str) -> ide_core::testing::Scratch {
        let root = scratch("tracked");
        git(root.path(), &["init", "-q"]);
        git(root.path(), &["config", "index.version", version]);
        write(root.path(), ".gitignore", "/docs/\n*.log\n");
        write(root.path(), "src/main.rs", "");
        write(root.path(), "docs/plan.md", "");
        write(root.path(), "docs/local.md", "");
        write(root.path(), "kept.log", "");
        git(root.path(), &["add", ".gitignore", "src/main.rs"]);
        git(root.path(), &["add", "-f", "docs/plan.md", "kept.log"]);
        root
    }

    #[test]
    fn every_index_version_lists_the_tracked_files_even_those_the_rules_cover() {
        for version in ["2", "3", "4"] {
            let root = repo(version);
            let found = files(&root.path().canonicalize().unwrap());
            assert_eq!(
                found,
                [".gitignore", "docs/plan.md", "kept.log", "src/main.rs"],
                "version {version}"
            );
        }
    }

    #[test]
    fn a_folder_inside_the_repository_sees_its_own_files_relative_to_it() {
        let root = repo("2");
        let docs = root.path().canonicalize().unwrap().join("docs");
        assert_eq!(files(&docs), ["plan.md"]);
    }

    #[test]
    fn no_repository_or_a_damaged_index_gives_nothing() {
        let root = scratch("tracked-none");
        write(root.path(), "a.txt", "");
        if repository(root.path()).is_none() {
            assert!(files(root.path()).is_empty());
        }
        assert_eq!(parse(b"DIRC", 20), None);
        assert_eq!(parse(b"NOPE\0\0\0\x02\0\0\0\0", 20), None);
        let mut cut = fs::read(repo("2").path().join(".git/index")).unwrap();
        cut.truncate(40);
        assert_eq!(parse(&cut, 20), None);
    }

    #[test]
    fn quick_open_finds_a_tracked_file_a_rule_covers_and_follows_it_on_disk_and_in_git() {
        use crate::index::FileIndex;
        use crate::watch::{Changes, WatchEvent};
        let root = repo("2");
        let cancel = crate::Cancel::new();
        let mut index = FileIndex::build(root.path(), &cancel).unwrap();
        let top = index.root().to_path_buf();
        assert!(index.contains("docs/plan.md") && index.contains("kept.log"));
        assert!(
            !index.contains("docs/local.md"),
            "an untracked file the rules cover stays hidden"
        );
        let changed = |dirs: &[&str], git: bool| {
            WatchEvent::Changed(Changes {
                dirs: dirs.iter().map(|d| top.join(d)).collect(),
                git_changed: git,
                ..Changes::default()
            })
        };
        write(root.path(), "src/lib.rs", "");
        index.apply(&changed(&[""], false), &cancel).unwrap();
        assert!(
            index.contains("kept.log"),
            "a change beside a covered tracked file keeps it"
        );
        assert!(
            index.contains("docs/plan.md") && !index.contains("docs/local.md"),
            "and one beside a covered folder keeps the tracked file in it"
        );
        fs::rename(root.path().join("docs"), root.path().join("src/away")).unwrap();
        index.apply(&changed(&[""], false), &cancel).unwrap();
        assert!(!index.contains("docs/plan.md"), "it goes with its folder");
        fs::rename(root.path().join("src/away"), root.path().join("docs")).unwrap();
        index.apply(&changed(&[""], false), &cancel).unwrap();
        assert!(
            index.contains("docs/plan.md") && !index.contains("docs/local.md"),
            "and comes back with it"
        );
        fs::remove_file(root.path().join("docs/plan.md")).unwrap();
        index.apply(&changed(&["docs"], false), &cancel).unwrap();
        assert!(!index.contains("docs/plan.md"));
        git(root.path(), &["add", "-f", "docs/local.md"]);
        index.apply(&changed(&[], true), &cancel).unwrap();
        assert!(
            index.contains("docs/local.md"),
            "a file added with -f appears once git's folder changed"
        );
        git(root.path(), &["rm", "-q", "--cached", "kept.log"]);
        index.apply(&changed(&[], true), &cancel).unwrap();
        assert!(!index.contains("kept.log"));
    }

    #[test]
    fn the_offset_varint_adds_one_per_following_byte() {
        assert_eq!(offset_varint(&[0x05]), Some((5, 1)));
        assert_eq!(offset_varint(&[0x80, 0x00]), Some((128, 2)));
        assert_eq!(offset_varint(&[0x81, 0x01]), Some((257, 2)));
        assert_eq!(offset_varint(&[0x80]), None);
    }
}
