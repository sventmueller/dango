//! The branch of a folder's repository, read from the files in `.git` (E16): no `git` runs, so nothing a project
//! configures, such as an fsmonitor hook, runs for the sidebar or the input field's chips.

use std::cell::RefCell;
use std::collections::HashMap;
use std::path::{Path, PathBuf};

use term_base::small_file::{self, Links};

/// The longest of git's pointer files read, such as `HEAD`, `commondir` or a worktree's `.git`.
const MAX_POINTER: u64 = 4096;

thread_local! {
    /// The branches the main thread read in this turn of its run loop, by folder.
    static THIS_TURN: RefCell<Option<HashMap<PathBuf, Option<String>>>> = const { RefCell::new(None) };
}

/// The `.git` folder of the repository `folder` is in, following a worktree's or submodule's `gitdir:` file.
fn git_dir(folder: &Path) -> Option<PathBuf> {
    let mut at = Some(folder);
    while let Some(dir) = at {
        let candidate = dir.join(".git");
        if candidate.is_dir() {
            return Some(candidate);
        }
        if candidate.is_file() {
            let text = pointer(&candidate)?;
            return Some(relative_to(dir, gitdir_of(&text)?));
        }
        at = dir.parent();
    }
    None
}

/// The branch checked out in the repository `folder` is in; the first seven digits of the commit when none is. The main
/// thread reads a folder's once per turn of its run loop, as every prompt and directory a shell reports asks for it.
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
            crate::kit::main_soon(|| THIS_TURN.with(|turn| drop(turn.borrow_mut().take())));
        }
        turn.get_or_insert_with(HashMap::new)
            .insert(folder.to_path_buf(), found.clone());
    });
    found
}

/// A working tree of a repository: its folder and the branch checked out there.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Worktree {
    /// The folder the files are checked out in.
    pub folder: PathBuf,
    /// The branch, or the short commit where none is checked out.
    pub branch: Option<String>,
}

/// The working trees of the repository `folder` is in, the main one first, from `.git/worktrees` as `git worktree`
/// keeps them.
pub fn worktrees(folder: &Path) -> Vec<Worktree> {
    let Some(dir) = git_dir(folder) else {
        return Vec::new();
    };
    let common = pointer(&dir.join("commondir")).map_or_else(|| dir.clone(), |text| relative_to(&dir, text.trim()));
    let common = common.canonicalize().unwrap_or(common);
    let mut found = Vec::new();
    if common.file_name().is_some_and(|name| name == ".git")
        && let Some(main) = common.parent()
    {
        found.push(Worktree {
            folder: main.to_path_buf(),
            branch: head_branch(&common),
        });
    }
    let mut linked: Vec<PathBuf> = std::fs::read_dir(common.join("worktrees"))
        .map(|entries| entries.filter_map(Result::ok).map(|entry| entry.path()).collect())
        .unwrap_or_default();
    linked.sort();
    for entry in linked {
        let Some(gitdir) = pointer(&entry.join("gitdir")) else {
            continue;
        };
        let file = relative_to(&entry, gitdir.trim());
        if let Some(folder) = file.parent() {
            found.push(Worktree {
                folder: folder.to_path_buf(),
                branch: head_branch(&entry),
            });
        }
    }
    found
}

/// The folder a worktree's or submodule's `.git` file `text` points to, as written there.
pub(crate) fn gitdir_of(text: &str) -> Option<&str> {
    Some(text.trim().strip_prefix("gitdir:")?.trim())
}

pub(crate) fn relative_to(dir: &Path, path: &str) -> PathBuf {
    let path = Path::new(path);
    if path.is_absolute() {
        path.to_path_buf()
    } else {
        dir.join(path)
    }
}

/// The text of one of git's small files in `.git`, which in a folder from elsewhere may be a pipe, a device or huge.
fn pointer(path: &Path) -> Option<String> {
    small_file::read_to_string(path, MAX_POINTER, Links::Refuse).ok()
}

fn head_branch(git_dir: &Path) -> Option<String> {
    branch_of_head(&pointer(&git_dir.join("HEAD"))?)
}

/// The branch a `HEAD` file's `text` names; the first seven digits of the commit when it names none.
pub(crate) fn branch_of_head(text: &str) -> Option<String> {
    let head = text.trim();
    match head.strip_prefix("ref: ") {
        Some(reference) => Some(reference.strip_prefix("refs/heads/").unwrap_or(reference).to_string()),
        None if head.len() >= 7 && head.bytes().all(|b| b.is_ascii_hexdigit()) => Some(head[..7].to_string()),
        None => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_branch_is_read_from_head_also_in_a_subfolder_and_a_worktree() {
        let repo = term_base::testing::scratch("ui-git");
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
        let repo = term_base::testing::scratch("ui-worktrees");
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
        let repo = term_base::testing::scratch("ui-git-fifo");
        std::fs::create_dir_all(repo.join(".git/worktrees/wt")).unwrap();
        term_base::testing::named_pipe(&repo.join(".git/HEAD"));
        term_base::testing::named_pipe(&repo.join(".git/worktrees/wt/HEAD"));
        term_base::testing::named_pipe(&repo.join(".git/worktrees/wt/gitdir"));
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
        let repo = term_base::testing::scratch("ui-git-zero");
        std::fs::create_dir_all(repo.join(".git")).unwrap();
        std::os::unix::fs::symlink("/dev/zero", repo.join(".git/HEAD")).unwrap();
        assert_eq!(branch(&repo), None);
    }

    #[test]
    fn a_folder_outside_a_repository_has_no_branch() {
        let dir = term_base::testing::scratch("ui-nogit");
        assert_eq!(branch(&dir), None);
    }
}
