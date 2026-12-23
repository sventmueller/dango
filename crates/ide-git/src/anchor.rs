//! Where an unattended git finds repositories.

use std::path::{Path, PathBuf};

use ide_git_files as git_files;

/// Where an unattended git finds repositories (E192): a working copy and its git folders, read from that copy, never
/// from a worktree's `.git` file, which a builder or a gate could point at a configuration of its own.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Anchor {
    pub(crate) root: PathBuf,
    /// Empty when the working copy has no git folder git could use, which leaves nothing to find.
    pub(crate) git_dir: PathBuf,
    pub(crate) common_dir: PathBuf,
}

impl Anchor {
    /// The anchor of the working copy `folder` lies in, from the `.git` of its top folder.
    pub(crate) fn at(folder: &Path) -> Anchor {
        let folder = real(folder);
        let root = folder
            .ancestors()
            .find(|at| std::fs::symlink_metadata(at.join(".git")).is_ok())
            .map_or_else(|| folder.clone(), Path::to_path_buf);
        let dot_git = root.join(".git");
        let git_dir = match std::fs::symlink_metadata(&dot_git) {
            Ok(meta) if meta.is_dir() => dot_git.canonicalize().ok(),
            Ok(meta) if meta.is_file() => git_files::pointer(&dot_git)
                .ok()
                .flatten()
                .and_then(|text| pointed(&root, &text)),
            _ => None,
        };
        let common_dir = git_dir.as_deref().and_then(common_of);
        match (git_dir, common_dir) {
            (Some(git_dir), Some(common_dir)) => Anchor {
                root,
                git_dir,
                common_dir,
            },
            _ => Anchor {
                root,
                git_dir: PathBuf::new(),
                common_dir: PathBuf::new(),
            },
        }
    }

    /// The anchor of a repository git found.
    pub(crate) fn of(root: &Path, git_dir: &Path, common_dir: &Path) -> Anchor {
        Anchor {
            root: real(root),
            git_dir: real(git_dir),
            common_dir: real(common_dir),
        }
    }

    /// The git folder of the worktree whose top folder is `root`: the anchor's own, or the one below the shared git
    /// folder whose `gitdir` record names `root`.
    pub(crate) fn git_dir_of(&self, root: &Path) -> Option<PathBuf> {
        if self.git_dir.as_os_str().is_empty() {
            return None;
        }
        if root == self.root {
            return Some(self.git_dir.clone());
        }
        let entries = std::fs::read_dir(self.common_dir.join("worktrees")).ok()?;
        entries.flatten().map(|entry| entry.path()).find(|admin| {
            std::fs::read_to_string(admin.join("gitdir"))
                .ok()
                .and_then(|text| {
                    // git writes the path relative to this folder when `worktree.useRelativePaths` is set.
                    let dot_git = git_files::relative_to(admin, git_files::git_path(&text));
                    dot_git.parent()?.canonicalize().ok()
                })
                .is_some_and(|named| named == root)
        })
    }

    /// Whether a repository git found through the `.git` of its top folder can be taken without a bound working copy.
    /// Builders and gates write in the worktrees and the app's data folder, so the shared git folder must lie outside
    /// both; a linked worktree must be one the shared git folder's own records name; any other repository must lie
    /// outside the app's data folder and have its `.git` folder, or a git folder outside its working tree.
    pub(crate) fn trusted(&self, linked: bool) -> bool {
        let data = real(&ide_core::paths::data_dir());
        if self.common_dir.starts_with(&data) {
            return false;
        }
        if linked {
            return !self.common_dir.starts_with(&self.root)
                && self.git_dir_of_worktree(&self.root).as_ref() == Some(&self.git_dir);
        }
        !self.root.starts_with(&data)
            && (self.git_dir == self.root.join(".git") || !self.git_dir.starts_with(&self.root))
    }

    /// [`Anchor::git_dir_of`] for a worktree other than the anchor's own top folder.
    pub(crate) fn git_dir_of_worktree(&self, root: &Path) -> Option<PathBuf> {
        let other = Anchor {
            root: PathBuf::new(),
            ..self.clone()
        };
        other.git_dir_of(root)
    }
}

/// `path` with its links resolved, or as it is when it does not exist.
fn real(path: &Path) -> PathBuf {
    path.canonicalize().unwrap_or_else(|_| path.to_path_buf())
}

/// The folder a `.git` file in `root` points at with `text`.
fn pointed(root: &Path, text: &str) -> Option<PathBuf> {
    git_files::relative_to(root, git_files::gitdir_of(text)?)
        .canonicalize()
        .ok()
}

/// The shared git folder of `git_dir`: the one its `commondir` file names, or itself.
fn common_of(git_dir: &Path) -> Option<PathBuf> {
    match std::fs::read_to_string(git_dir.join("commondir")) {
        Ok(text) => git_files::relative_to(git_dir, git_files::git_path(&text))
            .canonicalize()
            .ok(),
        Err(_) => Some(git_dir.to_path_buf()),
    }
}
