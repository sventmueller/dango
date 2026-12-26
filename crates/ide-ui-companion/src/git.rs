//! A workspace's branch and working copy for the iPhone, a file's diff, commit and push (E252). git runs where the
//! Git panel runs it, on the server for a remote workspace (E212), and only reads in a folder the user does not trust.

use std::path::{Path, PathBuf};
use std::rc::Rc;

use ide_agent_host::git::{self as shared, Here};
use ide_companion::{Detail, GitView, relative_path};
use ide_core::explain::Explained;
use ide_git::{Policy, Repository};
use splat_i18n::t;

use crate::answer::{Answer, Off};
use crate::finding::{find_workspace, no_workspace, not_trusted};
use crate::host::summaries_host;
use crate::state::State;
use ide_ui_common::workspace_host::Trust;

/// Where git reaches a workspace's repository, read on the main thread.
pub struct At {
    root: PathBuf,
    place: ide_git::Where,
    policy: Policy,
    trusted: bool,
}

impl At {
    /// The repository of workspace `workspace`, as its Git panel reaches it.
    pub fn of(cx: &State, prefix: &str, workspace: &str) -> Result<At, Explained> {
        let workspace = find_workspace(cx, prefix, workspace).ok_or_else(|| Explained(no_workspace().to_owned()))?;
        let root = workspace
            .project_root()
            .ok_or_else(|| Explained(no_workspace().to_owned()))?;
        let trusted = workspace.is_trusted();
        Ok(At::of_folder(root, trusted))
    }

    /// The repository of folder `root`, such as the one an agent tab works in; on the main thread.
    pub fn of_folder(root: PathBuf, trusted: bool) -> At {
        let place = ide_ui_git::place(&root);
        // A remote workspace's git runs on its server once the user let it run there, which is its trust.
        let policy = if trusted || place.is_remote() {
            Policy::Trusted
        } else {
            Policy::Untrusted
        };
        At {
            root,
            place,
            policy,
            trusted,
        }
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    /// The repository; blocks, so on a worker thread.
    pub fn repo(&self) -> Result<Repository, Explained> {
        let git = ide_ui_git::git().ok_or_else(|| Explained::of(&ide_git::Error::GitMissing))?;
        let git = git.at(&self.place).ok_or_else(|| {
            Explained(t("Der entfernte Arbeitsbereich darf auf dem Server noch nichts ausführen.").to_owned())
        })?;
        git.discover(&self.root, self.policy).map_err(|e| Explained::of(&e))
    }

    /// The HEAD commit, `""` before the first commit or outside a repository; blocks.
    pub fn head(&self) -> String {
        self.repo().and_then(|repo| shared::head_of(&repo)).unwrap_or_default()
    }
}

/// Why a command that names a state the iPhone saw was refused.
pub fn stale() -> String {
    Here::Mac.stale().to_owned()
}

pub use ide_agent_host::files::outside;

pub(super) fn status(cx: &State, prefix: &str, workspace: &str, answer: Answer) {
    let at = match At::of(cx, prefix, workspace) {
        Ok(at) => at,
        Err(why) => return answer.done(Err(why)),
    };
    answer.detail_after(Off::Lane(&ide_core::lane::WORK), move || {
        Ok(Detail::Git(read_status(&at)))
    });
}

fn read_status(at: &At) -> GitView {
    let repo = at.repo();
    let repository = repo.as_ref().ok().and_then(|repo| match &at.place {
        ide_git::Where::Here => Some(ide_ui_common::panel::display_path(repo.root())),
        ide_git::Where::There(server) => server.there(repo.root()).map(|path| path.display().to_string()),
        ide_git::Where::Waits => None,
    });
    shared::status(repo, at.trusted, repository)
}

pub(super) fn diff(cx: &State, prefix: &str, workspace: &str, file: &str, answer: Answer) {
    let Some(path) = relative_path(file).filter(|p| !p.is_empty() && !ide_agent_host::files::in_git(Path::new(p)))
    else {
        return answer.refuse(outside());
    };
    let at = match At::of(cx, prefix, workspace) {
        Ok(at) => at,
        Err(why) => return answer.done(Err(why)),
    };
    answer.detail_after(Off::Lane(&ide_core::lane::WORK), move || read_diff(&at, &path));
}

/// The diff of file `path` against HEAD; blocks.
fn read_diff(at: &At, path: &str) -> Result<Detail, Explained> {
    shared::file_diff(&at.repo()?, path)
}

pub(super) fn commit(cx: &State, prefix: &str, workspace: &str, message: &str, head: &str, answer: Answer) {
    let at = match At::of(cx, prefix, workspace) {
        Ok(at) => at,
        Err(why) => return answer.done(Err(why)),
    };
    if !at.trusted {
        return answer.refuse(not_trusted());
    }
    let message = message.trim().to_owned();
    if message.is_empty() {
        return answer.refuse(t("Die Commit-Nachricht fehlt."));
    }
    let head = head.to_owned();
    let work = move || commit_all(&at, &message, &head);
    answer.after(Off::Thread("companion-commit"), work, refreshed(prefix, workspace));
}

fn commit_all(at: &At, message: &str, head: &str) -> Result<(), Explained> {
    shared::commit(&at.repo()?, message, head, Here::Mac)
}

pub(super) fn push(cx: &State, prefix: &str, workspace: &str, head: &str, answer: Answer) {
    let at = match At::of(cx, prefix, workspace) {
        Ok(at) => at,
        Err(why) => return answer.done(Err(why)),
    };
    if !at.trusted {
        return answer.refuse(not_trusted());
    }
    let head = head.to_owned();
    let work = move || push_branch(&at, &head);
    answer.after(Off::Thread("companion-push"), work, refreshed(prefix, workspace));
}

fn push_branch(at: &At, head: &str) -> Result<(), Explained> {
    shared::push(&at.repo()?, head, Here::Mac)
}

/// Answers how a commit or push went and has the workspace's Git panel read again.
fn refreshed(prefix: &str, workspace: &str) -> impl FnOnce(&Rc<State>, Result<(), Explained>, Answer) + Send + 'static {
    let (prefix, workspace) = (prefix.to_owned(), workspace.to_owned());
    move |cx, result, answer| {
        if let Some(workspace) = find_workspace(cx, &prefix, &workspace) {
            summaries_host().refresh_git(workspace);
        }
        answer.done(result);
    }
}

#[cfg(test)]
mod tests;
