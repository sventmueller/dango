//! git's own files read without running git (E16): where a folder's repository keeps its git folder, through a
//! worktree's or submodule's `.git` file and `commondir`, its `HEAD`, `packed-refs` and configuration. A project folder may hold a pipe, a
//! device, a link or a huge file in place of any of them, so every read is bounded and refuses what is not a regular
//! file.

pub mod config;

use std::io;
use std::path::{Path, PathBuf};

use ide_core::small_file::{self, Links};

/// The longest pointer file read, a `.git` file, `commondir`, `gitdir` or `HEAD`; git itself refuses a `.git` file
/// above this size.
pub const MAX_POINTER: u64 = 1 << 20;

/// The longest configuration file or `packed-refs` read.
pub const MAX_FILE: u64 = 16 << 20;

/// Where a repository keeps what git reads.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Found {
    /// The folder the `.git` entry is in, the top of the working tree.
    pub root: PathBuf,
    /// The git folder of this working tree: `.git`, or where its `.git` file points.
    pub git_dir: PathBuf,
    /// The git folder shared by all working trees, where `commondir` points; the git folder when it has none.
    pub common: PathBuf,
}

/// The text of the pointer file `path`, `None` when there is none; an error when it is a link, a pipe, a device, too
/// large or not UTF-8.
pub fn pointer(path: &Path) -> io::Result<Option<String>> {
    match small_file::read_to_string(path, MAX_POINTER, Links::Refuse) {
        Ok(text) => Ok(Some(text)),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(error),
    }
}

/// The folder a `.git` file's `text` points to, read as git reads it: `gitdir: ` and the rest, without the line breaks
/// at its end and up to a NUL, which ends the path for git. Any other reading could check another folder than the one
/// git then uses.
pub fn gitdir_of(text: &str) -> Option<&str> {
    let path = git_path(text.strip_prefix("gitdir: ")?);
    (!path.is_empty()).then_some(path)
}

/// A path written in one of git's files, such as `commondir`, as git takes it: without the line breaks at its end and
/// up to a NUL.
pub fn git_path(text: &str) -> &str {
    let text = text.trim_end_matches(['\n', '\r']);
    text.split('\0').next().unwrap_or(text)
}

/// `path` as written in a file in `dir`: absolute, or relative to `dir`.
pub fn relative_to(dir: &Path, path: &str) -> PathBuf {
    dir.join(path)
}

/// The repository whose `.git` is directly in `root`; `None` when there is none or its `.git` file names no folder.
pub fn at(root: &Path) -> io::Result<Option<Found>> {
    let dot_git = root.join(".git");
    let meta = match std::fs::symlink_metadata(&dot_git) {
        Ok(meta) => meta,
        Err(error) if matches!(error.kind(), io::ErrorKind::NotFound | io::ErrorKind::NotADirectory) => {
            return Ok(None);
        }
        Err(error) => return Err(error),
    };
    let git_dir = if meta.is_file() {
        let text = pointer(&dot_git)?.unwrap_or_default();
        let Some(target) = gitdir_of(&text) else {
            return Ok(None);
        };
        relative_to(root, target)
    } else if meta.file_type().is_symlink() && std::fs::metadata(&dot_git).is_ok_and(|target| !target.is_dir()) {
        // git follows the link and reads the file as a `.git` file, which `pointer` refuses to read through a link.
        return Err(io::Error::new(io::ErrorKind::InvalidData, "a link to a .git file"));
    } else {
        dot_git
    };
    let common = match pointer(&git_dir.join("commondir"))? {
        Some(text) => relative_to(&git_dir, git_path(&text)),
        None => git_dir.clone(),
    };
    Ok(Some(Found {
        root: root.to_path_buf(),
        git_dir,
        common,
    }))
}

/// The repository of the nearest folder from `dir` upwards that has a `.git`, as git finds it.
pub fn find(dir: &Path) -> io::Result<Option<Found>> {
    for root in dir.ancestors() {
        if std::fs::symlink_metadata(root.join(".git")).is_ok() {
            return at(root);
        }
    }
    Ok(None)
}

/// The text of the configuration or `packed-refs` file `path` of a git folder, `None` when there is none; an error
/// when it is a link, a pipe, a device, too large or not UTF-8.
pub fn file(path: &Path) -> io::Result<Option<String>> {
    match small_file::read_to_string(path, MAX_FILE, Links::Refuse) {
        Ok(text) => Ok(Some(text)),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(error),
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Head<'a> {
    /// A reference such as `refs/heads/main`, as written after `ref: `.
    Reference(&'a str),
    /// Any other text, normally the commit checked out directly.
    Detached(&'a str),
}

/// What the `HEAD` file `text` names, without the white space around it.
pub fn head(text: &str) -> Head<'_> {
    let text = text.trim();
    text.strip_prefix("ref: ").map_or(Head::Detached(text), Head::Reference)
}

/// The text of the `HEAD` file in the git folder `git_dir`; `None` when there is none or it cannot be read, which is
/// reported.
pub fn read_head(git_dir: &Path) -> Option<String> {
    let head = git_dir.join("HEAD");
    unless_unread(&head, pointer(&head))
}

/// What reading git's file `path` gave, `None` also when it failed, which is reported.
pub fn unless_unread(path: &Path, read: io::Result<Option<String>>) -> Option<String> {
    read.unwrap_or_else(|error| {
        ide_core::diag::report("reading a file of git's", format!("{}: {error}", path.display()));
        None
    })
}

/// The branch `reference` names: without `refs/heads/`, or as it is when it names no local branch.
pub fn branch_name(reference: &str) -> &str {
    reference.strip_prefix("refs/heads/").unwrap_or(reference)
}

/// The object id and the reference of each line of a `packed-refs` file's `text` that has a space, split at the first;
/// the header and the peeled lines give no reference that starts with `refs/`.
pub fn packed_refs(text: &str) -> impl Iterator<Item = (&str, &str)> {
    text.lines().filter_map(|line| line.split_once(' '))
}

#[cfg(test)]
mod tests {
    use super::*;
    use ide_core::testing::{scratch, write};

    #[test]
    fn a_git_folder_is_found_from_a_folder_below_it() {
        let dir = scratch("git-files-folder");
        std::fs::create_dir_all(dir.join(".git")).unwrap();
        std::fs::create_dir_all(dir.join("a/b")).unwrap();
        let found = find(&dir.join("a/b")).unwrap().unwrap();
        assert_eq!(found.root, dir);
        assert_eq!(found.git_dir, dir.join(".git"));
        assert_eq!(found.common, dir.join(".git"));
    }

    #[test]
    fn a_worktree_points_to_its_git_folder_and_that_to_the_shared_one() {
        let dir = scratch("git-files-worktree");
        write(dir.join("wt/.git"), "gitdir: ../main/.git/worktrees/wt\n");
        write(dir.join("main/.git/worktrees/wt/commondir"), "../..\n");
        let found = at(&dir.join("wt")).unwrap().unwrap();
        assert_eq!(found.git_dir, dir.join("wt/../main/.git/worktrees/wt"));
        assert_eq!(found.common, dir.join("wt/../main/.git/worktrees/wt/../.."));
        assert!(found.common.join("worktrees").is_dir());
    }

    #[test]
    fn an_absolute_gitdir_is_taken_as_it_is() {
        let dir = scratch("git-files-absolute");
        let target = dir.join("elsewhere");
        write(dir.join("sub/.git"), format!("gitdir: {}\r\n", target.display()));
        assert_eq!(at(&dir.join("sub")).unwrap().unwrap().git_dir, target);
    }

    #[test]
    fn a_git_file_is_read_as_git_reads_it() {
        assert_eq!(gitdir_of("gitdir: a/b\r\n"), Some("a/b"));
        assert_eq!(gitdir_of("gitdir:  a"), Some(" a"));
        assert_eq!(gitdir_of("gitdir: a\0b\n"), Some("a"));
        assert_eq!(gitdir_of("gitdir: a\nb\n"), Some("a\nb"));
        assert_eq!(gitdir_of("gitdir:a"), None);
        assert_eq!(gitdir_of("gitdir: \n"), None);
        assert_eq!(git_path("../..\r\n"), "../..");
    }

    #[test]
    fn head_names_a_reference_or_a_commit_and_a_branch_drops_its_prefix() {
        assert_eq!(
            head("ref: refs/heads/feature/x\n"),
            Head::Reference("refs/heads/feature/x")
        );
        assert_eq!(head("  0123abc\r\n"), Head::Detached("0123abc"));
        assert_eq!(head("ref:refs/heads/x"), Head::Detached("ref:refs/heads/x"));
        assert_eq!(branch_name("refs/heads/feature/x"), "feature/x");
        assert_eq!(branch_name("refs/remotes/origin/x"), "refs/remotes/origin/x");
        let dir = scratch("git-files-head");
        assert_eq!(read_head(&dir), None);
        write(dir.join("HEAD"), "ref: refs/heads/main\n");
        assert_eq!(read_head(&dir).as_deref(), Some("ref: refs/heads/main\n"));
    }

    #[test]
    fn packed_refs_give_each_line_with_a_space_split_at_the_first() {
        let text = "# pack-refs with: peeled\nabc refs/heads/main\n^def\nfed refs/tags/v 1\n";
        let refs: Vec<(&str, &str)> = packed_refs(text).collect();
        assert_eq!(
            refs,
            [
                ("#", "pack-refs with: peeled"),
                ("abc", "refs/heads/main"),
                ("fed", "refs/tags/v 1")
            ]
        );
    }

    #[test]
    fn a_git_file_naming_no_folder_is_no_repository() {
        let dir = scratch("git-files-no-gitdir");
        write(dir.join(".git"), "nothing here\n");
        assert_eq!(at(&dir).unwrap(), None);
    }

    #[test]
    fn a_pointer_that_is_a_link_or_a_folder_cannot_be_read() {
        let dir = scratch("git-files-link");
        write(dir.join("real"), "gitdir: x\n");
        std::os::unix::fs::symlink(dir.join("real"), dir.join("link")).unwrap();
        assert!(pointer(&dir.join("link")).is_err());
        std::fs::create_dir_all(dir.join("folder")).unwrap();
        assert!(pointer(&dir.join("folder")).is_err());
        assert_eq!(pointer(&dir.join("missing")).unwrap(), None);
    }

    #[test]
    fn a_link_to_a_git_file_cannot_be_read_and_a_link_to_a_folder_is_the_git_folder() {
        let dir = scratch("git-files-dot-git-link");
        write(dir.join("real"), "gitdir: x\n");
        std::fs::create_dir_all(dir.join("w")).unwrap();
        std::os::unix::fs::symlink(dir.join("real"), dir.join("w/.git")).unwrap();
        assert!(at(&dir.join("w")).is_err());
        std::fs::create_dir_all(dir.join("folder")).unwrap();
        std::fs::create_dir_all(dir.join("v")).unwrap();
        std::os::unix::fs::symlink(dir.join("folder"), dir.join("v/.git")).unwrap();
        assert_eq!(at(&dir.join("v")).unwrap().unwrap().git_dir, dir.join("v/.git"));
    }
}
