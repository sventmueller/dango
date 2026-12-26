//! git's folders of a project where they lie outside the project folder: those of a linked worktree or a submodule,
//! whose `.git` is a file that points elsewhere, and of a folder opened below the top of its repository.

use std::path::{Path, PathBuf};

const LOOKING: &str = "looking for git's folders";

/// Entries directly in a git folder that say nothing of its working tree, or change with every object git writes.
const UNTOLD: [&str; 6] = [
    "objects",
    "logs",
    "worktrees",
    "modules",
    "fsmonitor--daemon",
    "fsmonitor--daemon.ipc",
];

/// The folders with links resolved, as the reports of the system name them.
#[derive(Debug, Default, PartialEq, Eq)]
pub(super) struct OutsideGit {
    /// The git folder of the working tree, with its `HEAD` and index.
    git_dir: Option<PathBuf>,
    /// The git folder all working trees share, with the refs and the configuration.
    common: Option<PathBuf>,
}

impl OutsideGit {
    /// The folders of the repository the project at `root`, its links resolved, lies in; none where it has none or they
    /// lie below `root`. What cannot be found is reported.
    pub(super) fn of(root: &Path) -> OutsideGit {
        let found = ide_git_files::find(root).unwrap_or_else(|error| {
            ide_core::diag::report(LOOKING, format!("{}: {error}", root.display()));
            None
        });
        let Some(found) = found else {
            return OutsideGit::default();
        };
        let outside = |dir: &Path| {
            let dir = dir
                .canonicalize()
                .inspect_err(|error| ide_core::diag::report(LOOKING, format!("{}: {error}", dir.display())))
                .ok()?;
            (!dir.starts_with(root) && !root.starts_with(&dir)).then_some(dir)
        };
        OutsideGit {
            git_dir: outside(&found.git_dir),
            common: outside(&found.common),
        }
    }

    /// The folders to watch, each once.
    pub(super) fn dirs(&self) -> impl Iterator<Item = &Path> {
        let common = self.common.as_deref();
        let own = self.git_dir.as_deref();
        common
            .into_iter()
            .chain(own.filter(|own| common.is_none_or(|common| !own.starts_with(common))))
    }

    /// Whether `event` names paths in these folders and no others.
    pub(super) fn holds(&self, event: &notify::Event) -> bool {
        let inside = |path: &PathBuf| self.dirs().any(|dir| path.starts_with(dir));
        !event.paths.is_empty() && event.paths.iter().all(inside)
    }

    /// Whether `event` is of these folders and says nothing of the working tree, such as an object written or a change
    /// in another worktree.
    pub(super) fn ignores(&self, event: &notify::Event) -> bool {
        !event.need_rescan() && self.holds(event) && !event.paths.iter().any(|path| self.concerns(path))
    }

    /// Whether a change of `path` may change what git says of the working tree.
    pub(super) fn concerns(&self, path: &Path) -> bool {
        if path.extension().is_some_and(|extension| extension == "lock") {
            return false;
        }
        let own = below(self.git_dir.as_deref(), path).is_some_and(|relative| {
            let mut parts = relative.components();
            let name = parts.next().map(|part| part.as_os_str());
            parts.next().is_none() && name.is_some_and(|name| UNTOLD.iter().all(|untold| name != *untold))
        });
        let shared = below(self.common.as_deref(), path).is_some_and(|relative| {
            relative.starts_with("refs") || relative == Path::new("packed-refs") || relative == Path::new("config")
        });
        own || shared || self.is_exclude(path)
    }

    /// Whether `path` is the file with the repository's own ignore rules.
    pub(super) fn is_exclude(&self, path: &Path) -> bool {
        below(self.common.as_deref(), path) == Some(Path::new("info/exclude"))
    }
}

fn below<'a>(dir: Option<&Path>, path: &'a Path) -> Option<&'a Path> {
    path.strip_prefix(dir?).ok()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::{git, scratch, write};

    #[test]
    fn a_linked_worktree_hears_of_its_own_git_folder_and_the_shared_refs_alone() {
        let dir = scratch("outside-git-worktree");
        git(&dir, &["init", "-q", "main"]);
        let main = dir.join("main");
        git(&main, &["commit", "-q", "--allow-empty", "-m", "first"]);
        git(&main, &["worktree", "add", "-q", "../topic"]);
        let outside = OutsideGit::of(&dir.join("topic"));
        let common = main.join(".git");
        assert_eq!(outside.git_dir, Some(common.join("worktrees/topic")));
        assert_eq!(outside.common, Some(common.clone()));
        assert_eq!(outside.dirs().collect::<Vec<_>>(), [common.as_path()]);
        for told in [
            "worktrees/topic/HEAD",
            "worktrees/topic/index",
            "worktrees/topic/MERGE_HEAD",
            "worktrees/topic/rebase-merge",
            "refs/heads/topic",
            "refs/remotes/origin/main",
            "packed-refs",
            "config",
            "info/exclude",
        ] {
            assert!(outside.concerns(&common.join(told)), "{told}");
        }
        for untold in [
            "HEAD",
            "index",
            "objects/ab/cdef",
            "logs/HEAD",
            "packed-refs.lock",
            "refs/heads/topic.lock",
            "worktrees/other/index",
            "worktrees/topic/index.lock",
            "worktrees/topic/logs/HEAD",
            "worktrees/topic/fsmonitor--daemon/cookies/1-0",
        ] {
            assert!(!outside.concerns(&common.join(untold)), "{untold}");
        }
    }

    #[test]
    fn a_folder_inside_a_repository_hears_of_the_git_folder_above_it() {
        let dir = scratch("outside-git-sub");
        git(&dir, &["init", "-q"]);
        write(&dir, "sub/a.txt", "");
        let outside = OutsideGit::of(&dir.join("sub"));
        let common = dir.join(".git");
        assert_eq!(outside.dirs().collect::<Vec<_>>(), [common.as_path()]);
        assert!(outside.concerns(&common.join("HEAD")) && outside.concerns(&common.join("index")));
        assert!(!outside.concerns(&common.join("objects")));
        assert!(!outside.concerns(&dir.join("sub/config")));
        assert_eq!(OutsideGit::of(&dir), OutsideGit::default(), "the whole repository");
    }

    #[test]
    fn a_folder_without_a_repository_or_with_a_lost_one_has_none() {
        let dir = scratch("outside-git-lost");
        write(&dir, ".git", "gitdir: gone\n");
        assert_eq!(OutsideGit::of(&dir), OutsideGit::default());
        assert_eq!(OutsideGit::of(&dir.join("missing")), OutsideGit::default());
    }
}
