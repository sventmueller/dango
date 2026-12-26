//! The files git tracks in the project, read from git's index file without running git, so quick open also finds the
//! tracked files an ignore rule covers, as git itself does not ignore them.
//!
//! The format is git's `Documentation/gitformat-index.txt`, versions 2 to 4. A split index names a second file this
//! does not read; it and anything unreadable give no tracked files, and quick open then shows what the rules let
//! through.

use std::fs;
use std::path::{Path, PathBuf};

use ide_core::stamp::Stamp;
use ide_git_files as git_files;

/// Bytes of the fixed fields before an entry's object id: times, device, inode, mode, ids and size.
const STAT: usize = 40;

const LISTING: &str = "listing the files git tracks";

const GITLINK: u32 = 0o160000;
const DIRECTORY: u32 = 0o040000;

/// Which index a project has and how it was last written. git replaces the file each time it writes it, so an equal
/// version lists the same files.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Version {
    index: PathBuf,
    stamp: Stamp,
}

/// The version of the index of the project at `root`, asked before its files are read so that a write in between is
/// not missed; `None` where there is no index or it cannot be found.
pub(crate) fn version(root: &Path) -> Option<Version> {
    let index = repository(root)?.git_dir.join("index");
    let stamp = Stamp::of(&index)?;
    Some(Version { index, stamp })
}

/// The files git tracks below `root`, relative to it with `/` between folders; empty outside a repository or for an
/// index this cannot read.
pub(crate) fn files(root: &Path) -> Vec<String> {
    let Some(repository) = repository(root) else {
        return Vec::new();
    };
    let Ok(prefix) = root.strip_prefix(&repository.root) else {
        return Vec::new();
    };
    let Some(prefix) = prefix.to_str() else {
        return Vec::new();
    };
    let index = repository.git_dir.join("index");
    let Some(bytes) = ide_core::diag::unless_missing(LISTING, &index, fs::read(&index)) else {
        return Vec::new();
    };
    let Some(paths) = parse(&bytes, hash_len(&repository.common)) else {
        ide_core::diag::report(LISTING, format!("{}: a format this cannot read", index.display()));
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

/// The repository `root` lies in, `None` also where looking for it failed, which is reported.
fn repository(root: &Path) -> Option<git_files::Found> {
    git_files::find(root).unwrap_or_else(|error| {
        ide_core::diag::report(LISTING, format!("{}: {error}", root.display()));
        None
    })
}

/// The length of an object id in the repository whose shared git folder is `common`: 32 bytes for SHA-256, else 20.
fn hash_len(common: &Path) -> usize {
    let config = common.join("config");
    let text = git_files::unless_unread(&config, git_files::file(&config)).unwrap_or_default();
    let sha256 = text.lines().any(|line| {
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
    use super::*;
    use crate::testing::{git, scratch, write};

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
        assert!(files(root.path()).is_empty());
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
