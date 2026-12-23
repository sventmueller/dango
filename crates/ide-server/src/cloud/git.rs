//! A workspace's Git for the iPhone while no Mac client has it open (stage 6d, E301): branch and working copy, a
//! file's diff, commit and push, in the folder on this machine with git from the login shell's environment. Only
//! reads in a folder the user does not trust (E22).

use std::path::Path;

use ide_agent_host::git::{self as shared, Here};
use ide_companion::{Action, Detail, Want, relative_path};
use ide_core::explain::Explained;
use ide_git::{Policy, Repository};
use splat_i18n::t;

use super::Host;
use super::commands::{Handled, refused};
use super::companion::Identity;
use super::open::place;
use crate::sessions::Agent;
use crate::tabs::workspace_list::shown;
use crate::trust::{Place, not_trusted};

/// What the server does with `action` about a workspace's Git, `None` for any other action.
pub(crate) fn carry_out(hub: &dyn Host, identity: &Identity, agents: &[Agent], action: &Action) -> Option<Handled> {
    let workspace = match action {
        Action::Fetch(Want::Git { workspace } | Want::WorkingDiff { workspace, .. })
        | Action::Commit { workspace, .. }
        | Action::Push { workspace, .. } => workspace,
        _ => return None,
    };
    let place = match place(hub, identity, agents, workspace) {
        Ok(place) => place,
        Err(why) => return Some(refused(why)),
    };
    Some(match action {
        Action::Fetch(Want::Git { .. }) => {
            let repository = Some(shown(&place.folder));
            Handled::Detail(Detail::Git(shared::status(
                repo(hub, &place),
                place.trusted,
                repository,
            )))
        }
        Action::Fetch(Want::WorkingDiff { file, .. }) => {
            match relative_path(file).filter(|path| !path.is_empty() && !in_git(Path::new(path))) {
                Some(path) => done(repo(hub, &place).and_then(|repo| shared::file_diff(&repo, &path))),
                None => refused(t("Der Pfad liegt außerhalb des Projekts.")),
            }
        }
        Action::Commit { message, head, .. } if place.trusted => {
            let message = message.trim();
            if message.is_empty() {
                return Some(refused(t("Die Commit-Nachricht fehlt.")));
            }
            hub.companion().git().forget(&place.folder);
            finished(repo(hub, &place).and_then(|repo| shared::commit(&repo, message, head, Here::Server)))
        }
        Action::Push { head, .. } if place.trusted => {
            hub.companion().git().forget(&place.folder);
            finished(repo(hub, &place).and_then(|repo| shared::push(&repo, head, Here::Server)))
        }
        _ => refused(not_trusted()),
    })
}

/// The Git line of the workspace in `folder` on this machine, which the user trusts or not, as the iPhone's list
/// shows it for a workspace no client reports.
pub(crate) fn summary(hub: &dyn Host, folder: &Path, trusted: bool) -> Option<ide_companion::GitSummary> {
    hub.companion().git().get(folder, || {
        let git = hub.agents().git().git()?;
        let policy = if trusted { Policy::Trusted } else { Policy::Untrusted };
        shared::summary(&git.discover(folder, policy).ok()?)
    })
}

/// The repository of `place`, with git from the login shell's environment.
pub(crate) fn repo(hub: &dyn Host, place: &Place) -> Result<Repository, Explained> {
    let git = (hub.agents().git().git()).ok_or_else(|| Explained::of(&ide_git::Error::GitMissing))?;
    let policy = if place.trusted {
        Policy::Trusted
    } else {
        Policy::Untrusted
    };
    git.discover(&place.folder, policy).map_err(|e| Explained::of(&e))
}

/// Whether `path` lies in a `.git` folder, which the iPhone neither reads nor writes.
pub(crate) fn in_git(path: &Path) -> bool {
    path.components()
        .any(|part| part.as_os_str().eq_ignore_ascii_case(".git"))
}

fn done(result: Result<Detail, Explained>) -> Handled {
    match result {
        Ok(detail) => Handled::Detail(detail),
        Err(why) => Handled::Refused(why.0),
    }
}

fn finished(result: Result<(), Explained>) -> Handled {
    match result {
        Ok(()) => Handled::Done,
        Err(why) => Handled::Refused(why.0),
    }
}

#[cfg(test)]
mod tests;
