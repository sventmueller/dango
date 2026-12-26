//! The branch of a folder's repository, read from the files in `.git` (E16): no `git` runs, so nothing a project
//! configures, such as an fsmonitor hook, runs for the sidebar or the input field's chips.

use std::cell::RefCell;
use std::collections::HashMap;
use std::path::{Path, PathBuf};

use ide_core::lane::Lane;
use ide_git_files::{self as git_files, Found, Head};

thread_local! {
    /// The branches the main thread read in this turn of its run loop, by folder.
    static THIS_TURN: RefCell<Option<HashMap<PathBuf, Option<String>>>> = const { RefCell::new(None) };
}

/// The repository `folder` is in, following a worktree's or submodule's `gitdir:` file.
fn found(folder: &Path) -> Option<Found> {
    git_files::find(folder).ok().flatten()
}

fn git_dir(folder: &Path) -> Option<PathBuf> {
    found(folder).map(|found| found.git_dir)
}

/// The branch checked out in the repository `folder` is in; the first seven digits of the commit when none is. The main
/// thread reads a folder's once per turn of its run loop, as every prompt and directory a shell reports asks for it;
/// `branch_soon` reads it without holding the main thread.
pub fn branch(folder: &Path) -> Option<String> {
    if objc2::MainThreadMarker::new().is_none() {
        return head_branch(&git_dir(folder)?);
    }
    if let Some(known) = THIS_TURN.with(|turn| turn.borrow().as_ref().and_then(|turn| turn.get(folder).cloned())) {
        return known;
    }
    let found = git_dir(folder).and_then(|dir| head_branch(&dir));
    THIS_TURN.with(|turn| {
        let mut turn = turn.borrow_mut();
        if turn.is_none() {
            ide_ui_common::util::main_soon(|| THIS_TURN.with(|turn| drop(turn.borrow_mut().take())));
        }
        turn.get_or_insert_with(HashMap::new)
            .insert(folder.to_path_buf(), found.clone());
    });
    found
}

/// Reads the files in `.git`, which on a slow or evicted volume may take long, off the main thread.
static LANE: Lane = Lane::with_start("terminal-git", 1, 32, ide_core::priority::utility);

/// Reads the branch as `branch` does, off the main thread, and hands it to `then` on the main thread; `false` when the
/// lane is full, so `then` never runs and the shell's next prompt has to ask again.
#[must_use]
pub fn branch_soon(folder: &Path, then: impl FnOnce(Option<String>) + Send + 'static) -> bool {
    let folder = folder.to_path_buf();
    LANE.ask(
        move || git_dir(&folder).and_then(|dir| head_branch(&dir)),
        move |found| ide_ui_common::util::main_soon(move || then(found.flatten())),
    )
    .is_ok()
}

/// A working tree of a repository: its folder and the branch checked out there.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Worktree {
    pub folder: PathBuf,
    /// The branch, or the short commit where none is checked out.
    pub branch: Option<String>,
}

/// The working trees of the repository `folder` is in, the main one first, from `.git/worktrees` as `git worktree`
/// keeps them. It reads the disk.
pub fn worktrees(folder: &Path) -> Vec<Worktree> {
    ide_core::main_guard::blocking("reading a repository's worktrees");
    let Some(found) = found(folder) else {
        return Vec::new();
    };
    let common = found.common.canonicalize().unwrap_or(found.common);
    let mut found = Vec::new();
    if common.file_name().is_some_and(|name| name == ".git")
        && let Some(main) = common.parent()
    {
        found.push(Worktree {
            folder: main.to_path_buf(),
            branch: head_branch(&common),
        });
    }
    let worktrees = common.join("worktrees");
    let entries = ide_core::diag::unless_missing("a repository's worktrees", &worktrees, std::fs::read_dir(&worktrees));
    let mut linked: Vec<PathBuf> = entries
        .into_iter()
        .flatten()
        .filter_map(Result::ok)
        .map(|entry| entry.path())
        .collect();
    linked.sort();
    for entry in linked {
        let Some(gitdir) = pointer(&entry.join("gitdir")) else {
            continue;
        };
        let file = git_files::relative_to(&entry, git_files::git_path(&gitdir));
        if let Some(folder) = file.parent() {
            found.push(Worktree {
                folder: folder.to_path_buf(),
                branch: head_branch(&entry),
            });
        }
    }
    found
}

/// The text of one of git's small files in `.git`, which in a folder from elsewhere may be a pipe, a device or huge.
fn pointer(path: &Path) -> Option<String> {
    git_files::pointer(path).ok().flatten()
}

fn head_branch(git_dir: &Path) -> Option<String> {
    branch_of_head(&git_files::read_head(git_dir)?)
}

/// The branch a `HEAD` file's `text` names; the first seven digits of the commit when it names none.
pub(crate) fn branch_of_head(text: &str) -> Option<String> {
    match git_files::head(text) {
        Head::Reference(reference) => Some(git_files::branch_name(reference).to_string()),
        Head::Detached(head) if head.len() >= 7 && head.bytes().all(|b| b.is_ascii_hexdigit()) => {
            Some(head[..7].to_string())
        }
        Head::Detached(_) => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_branch_is_read_from_head_also_in_a_subfolder_and_a_worktree() {
        let repo = ide_core::testing::scratch("ui-git");
        std::fs::create_dir_all(repo.join(".git")).unwrap();
        std::fs::create_dir_all(repo.join("src/deep")).unwrap();
        std::fs::write(repo.join(".git/HEAD"), "ref: refs/heads/feature/x\n").unwrap();
        assert_eq!(branch(&repo.join("src/deep")).as_deref(), Some("feature/x"));
        std::fs::write(repo.join(".git/HEAD"), "0123456789abcdef0123456789abcdef01234567\n").unwrap();
        assert_eq!(branch(&repo).as_deref(), Some("0123456"));
        let worktree = repo.join("wt");
        std::fs::create_dir_all(repo.join(".git/worktrees/wt")).unwrap();
        std::fs::create_dir_all(&worktree).unwrap();
        std::fs::write(repo.join(".git/worktrees/wt/HEAD"), "ref: refs/heads/other\n").unwrap();
        std::fs::write(worktree.join(".git"), "gitdir: ../.git/worktrees/wt\n").unwrap();
        assert_eq!(branch(&worktree).as_deref(), Some("other"));
    }

    #[test]
    fn the_worktrees_are_read_from_the_common_git_folder() {
        let repo = ide_core::testing::scratch("ui-worktrees");
        let repo = repo.canonicalize().unwrap();
        std::fs::create_dir_all(repo.join(".git/worktrees/wt")).unwrap();
        std::fs::write(repo.join(".git/HEAD"), "ref: refs/heads/main\n").unwrap();
        let worktree = repo.join("wt");
        std::fs::create_dir_all(&worktree).unwrap();
        std::fs::write(repo.join(".git/worktrees/wt/HEAD"), "ref: refs/heads/other\n").unwrap();
        std::fs::write(repo.join(".git/worktrees/wt/commondir"), "../..\n").unwrap();
        std::fs::write(
            repo.join(".git/worktrees/wt/gitdir"),
            format!("{}\n", worktree.join(".git").display()),
        )
        .unwrap();
        std::fs::write(worktree.join(".git"), "gitdir: ../.git/worktrees/wt\n").unwrap();
        let expected = vec![
            Worktree {
                folder: repo.clone(),
                branch: Some("main".into()),
            },
            Worktree {
                folder: worktree.clone(),
                branch: Some("other".into()),
            },
        ];
        assert_eq!(worktrees(&repo), expected);
        assert_eq!(worktrees(&worktree), expected, "the same list from inside the worktree");
    }

    #[test]
    fn named_pipes_in_the_git_folder_are_refused_without_waiting() {
        let repo = ide_core::testing::scratch("ui-git-fifo");
        std::fs::create_dir_all(repo.join(".git/worktrees/wt")).unwrap();
        ide_core::testing::named_pipe(&repo.join(".git/HEAD"));
        ide_core::testing::named_pipe(&repo.join(".git/worktrees/wt/HEAD"));
        ide_core::testing::named_pipe(&repo.join(".git/worktrees/wt/gitdir"));
        let folder = repo.to_path_buf();
        let (sender, receiver) = std::sync::mpsc::channel();
        std::thread::spawn(move || sender.send((branch(&folder), worktrees(&folder))));
        let (head, listed) = receiver
            .recv_timeout(std::time::Duration::from_secs(10))
            .expect("a read waited for a writer to a named pipe");
        assert_eq!(head, None);
        assert_eq!(listed.len(), 1);
        assert_eq!(listed[0].branch, None);
    }

    #[test]
    fn a_head_that_links_to_a_device_is_refused() {
        let repo = ide_core::testing::scratch("ui-git-zero");
        std::fs::create_dir_all(repo.join(".git")).unwrap();
        std::os::unix::fs::symlink("/dev/zero", repo.join(".git/HEAD")).unwrap();
        assert_eq!(branch(&repo), None);
    }

    #[test]
    fn a_folder_outside_a_repository_has_no_branch() {
        let dir = ide_core::testing::scratch("ui-nogit");
        assert_eq!(branch(&dir), None);
    }
}
