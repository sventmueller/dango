//! Reading the thread worktrees for the Git panel with as few git calls as a refresh allows: one `git worktree list`
//! for all of them, and per worktree only what changed since the last reading. A reading stays good while the
//! thread's branch, the base and the worktree's index stay as they were and nobody said its files changed; the
//! files a thread or the editor writes leave the index alone, so a finished turn and a save say so through [`mark`].

use ide_core::LockRepairing;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{LazyLock, Mutex};
use std::time::SystemTime;

use crate::{Branch, CommitId, Git, Policy, Repository, ThreadTree, TreeState, Worktree};

use super::forget;
#[cfg(feature = "selftest")]
mod selftest_probe;
#[cfg(feature = "selftest")]
pub use selftest_probe::*;

/// The tips of a thread's branch, when it has one, and of what it is compared against.
type Tips = (Option<CommitId>, CommitId);

/// The last reading of a worktree and what it was read against.
struct Reading {
    /// The worktree as a repository, found once.
    copy: Repository,
    tips: Tips,
    /// When the worktree's index last changed.
    index: Option<SystemTime>,
    /// The worktree's mark count then.
    mark: u64,
    state: TreeState,
}

#[derive(Default)]
struct Cache {
    readings: HashMap<PathBuf, Reading>,
    /// How often each worktree was said to have changed files.
    marks: HashMap<PathBuf, u64>,
}

static CACHE: LazyLock<Mutex<Cache>> = LazyLock::new(Mutex::default);

fn cache() -> std::sync::MutexGuard<'static, Cache> {
    CACHE.lock_or_reset("thread worktree readings")
}

/// Files in the worktree at `path` changed, so its next reading looks at them again.
pub fn mark(path: &Path) {
    *cache().marks.entry(path.to_path_buf()).or_default() += 1;
}

/// Drops what is kept about the worktree at `path`.
pub(super) fn evict(path: &Path) {
    let mut cache = cache();
    cache.readings.remove(path);
    cache.marks.remove(path);
}

/// The thread and order worktrees of the project at `root` as they are now; those git no longer knows or whose folder
/// is gone are forgotten. `branches` are the repository's branches as the same refresh read them.
pub fn read(git: &Git, repo: &Repository, root: &Path, branches: &[Branch]) -> crate::Result<Vec<TreeState>> {
    let trees = super::listed(root)?;
    if trees.is_empty() {
        return Ok(Vec::new());
    }
    let listed = repo.worktrees()?;
    #[cfg(feature = "selftest")]
    count(1, 0);
    let mut pruned = false;
    Ok(trees
        .into_iter()
        .filter_map(|tree| {
            let found = listed
                .iter()
                .find(|w| same_folder(&w.path, &tree.path) && w.prunable.is_none());
            let Some(found) = found.filter(|_| tree.path.exists()) else {
                forget(&tree);
                if !pruned {
                    pruned = true;
                    if let Err(error) = repo.prune_worktrees() {
                        ide_core::diag::report("pruning thread worktrees", error);
                    }
                }
                return None;
            };
            let tips = tips(&tree, found, branches);
            Some(read_one(git, repo, tree, tips))
        })
        .collect())
}

fn same_folder(a: &Path, b: &Path) -> bool {
    a == b
        || a.canonicalize()
            .ok()
            .is_some_and(|a| b.canonicalize().is_ok_and(|b| a == b))
}

/// The tips of the thread's branch and of what it is compared against: the branch the user was on, or the commit it
/// started at when that branch is gone.
fn tips(tree: &ThreadTree, found: &Worktree, branches: &[Branch]) -> Tips {
    let tip = |name: &str| {
        branches
            .iter()
            .find(|b| !b.remote && b.name == name)
            .map(|b| b.commit.clone())
    };
    let branch = tip(&tree.branch).or_else(|| found.head.clone());
    let base = tree
        .base_branch
        .as_deref()
        .and_then(tip)
        .unwrap_or_else(|| tree.base.clone());
    (branch, base)
}

fn read_one(git: &Git, repo: &Repository, tree: ThreadTree, tips: Tips) -> TreeState {
    let (prior, mark) = {
        let mut cache = cache();
        let mark = cache.marks.get(&tree.path).copied().unwrap_or(0);
        (cache.readings.remove(&tree.path), mark)
    };
    let copy = match prior.as_ref() {
        Some(prior) => Ok(prior.copy.clone()),
        None => git.discover(&tree.path, Policy::Trusted),
    };
    let copy = match copy {
        Ok(copy) => copy,
        Err(error) => {
            ide_core::diag::report("opening a thread worktree", error);
            return fallback(tree, prior);
        }
    };
    let index = copy.git_dir().join("index");
    let modified = std::fs::metadata(&index).and_then(|m| m.modified());
    let index = ide_core::diag::unless_missing("looking for changes in a thread worktree", &index, modified);
    let same_tips = prior.as_ref().filter(|p| p.tips == tips);
    let mut known = true;
    let (ahead, behind, since) = match (same_tips, &tips.0) {
        (Some(p), _) => (p.state.ahead, p.state.behind, p.state.since.clone()),
        (None, Some(branch)) => {
            let (base, branch) = (tips.1.as_str(), branch.as_str());
            let (ahead, behind) = repo.ahead_behind(base, branch).unwrap_or_else(|error| {
                ide_core::diag::report("comparing a thread worktree", error);
                known = false;
                (0, 0)
            });
            let since = repo.merge_base(base, branch).unwrap_or_else(|error| {
                ide_core::diag::report("comparing a thread worktree", error);
                known = false;
                None
            });
            (ahead, behind, since.unwrap_or_else(|| tree.base.clone()))
        }
        (None, None) => (0, 0, tree.base.clone()),
    };
    let changed = match same_tips.filter(|p| p.index == index && p.mark == mark) {
        Some(p) => p.state.changed.clone(),
        None => {
            #[cfg(feature = "selftest")]
            count(0, 1);
            copy.changes_since(since.as_str()).unwrap_or_else(|error| {
                ide_core::diag::report("reading the changes of a thread worktree", error);
                known = false;
                Vec::new()
            })
        }
    };
    let state = TreeState {
        tree,
        ahead,
        behind,
        since,
        changed,
        known,
    };
    if !known {
        return state;
    }
    cache().readings.insert(
        state.tree.path.clone(),
        Reading {
            copy,
            tips,
            index,
            mark,
            state: state.clone(),
        },
    );
    state
}

/// What to show for a worktree git cannot read now: the last reading, or nothing changed.
fn fallback(tree: ThreadTree, prior: Option<Reading>) -> TreeState {
    prior.map_or_else(
        || TreeState {
            since: tree.base.clone(),
            tree,
            ahead: 0,
            behind: 0,
            changed: Vec::new(),
            known: false,
        },
        |p| TreeState {
            known: false,
            ..p.state
        },
    )
}
