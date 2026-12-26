//! The clients' calls about the server's list of workspaces (docs/phase-25.md, E379–E382): making, taking off, naming,
//! ordering and trusting workspaces, and the folders to pick one from.

use std::path::{Path, PathBuf};

use ide_thread::actor::Actor;
use ide_wire::{FolderList, Reply, refusal};
use splat_i18n::{t, tf};

use crate::agents::{Agents, Caller};
use crate::calls::WorkspaceCall;
use crate::factory::Slot;
use crate::tabs::workspace_list::{Asker, Refusal};
use crate::work::Work;
use crate::{naming, sessions};

/// Answers `call`, one of the calls about the list, from `from`.
pub(crate) fn answer(work: &Work, factory: &Slot, call: WorkspaceCall, from: &Asker) -> Reply {
    match call {
        WorkspaceCall::List => Reply::Workspaces(work.tabs().list()),
        WorkspaceCall::Create(new) => match work.tabs().create(new, &ide_core::paths::home(), from) {
            Ok((entry, untrusted)) => {
                if let Some(why) = untrusted {
                    ide_core::diag::report("trusting a new workspace", why);
                }
                if entry.trusted {
                    run_orders(factory, &entry.folder);
                }
                Reply::Workspace(entry)
            }
            Err(refusal) => refused(refusal),
        },
        WorkspaceCall::Remove { id, stop } => remove(work, factory, (&id, stop), &from.actor),
        WorkspaceCall::Rename { id, name, revision } => done(work.tabs().rename(&id, &name, revision)),
        WorkspaceCall::Move { id, to, revision } => done(work.tabs().move_to(&id, to, revision)),
        WorkspaceCall::Trust { id, trusted } => match work.tabs().set_trusted(&id, trusted, from) {
            Ok(folder) => {
                if trusted && work.tabs().trusts(&folder) {
                    run_orders(factory, &folder);
                }
                Reply::Done
            }
            Err(refusal) => refused(refusal),
        },
        WorkspaceCall::Browse { folder } => browse(&ide_core::paths::home(), folder.as_deref()),
    }
}

fn done(result: Result<(), Refusal>) -> Reply {
    match result {
        Ok(()) => Reply::Done,
        Err(refusal) => refused(refusal),
    }
}

fn refused(refusal: Refusal) -> Reply {
    match refusal {
        Refusal::Stale(revision) => Reply::Refused(ide_wire::Refusal::outdated(revision)),
        Refusal::Unknown => Reply::refused_as(
            refusal::GONE,
            t("Den Arbeitsbereich gibt es auf dem Server nicht mehr."),
        ),
        Refusal::Refused(reason) => Reply::refused(reason),
    }
}

/// Lets the factory run the orders of the trusted `folder`, which it starts showing and keeps after a restart.
fn run_orders(factory: &Slot, folder: &Path) {
    for call in [
        ide_leitstand::wire::Call::Attach(folder.to_path_buf()),
        ide_leitstand::wire::Call::TrustChanged(folder.to_path_buf()),
    ] {
        factory.call(call, Box::new(|_| {}));
    }
}

/// Takes the workspace `id` off the list. Its terminals and agent sessions end first, which only `stop` allows; its
/// running orders are never ended here, since they hold worktrees the user decides about in the factory.
fn remove(work: &Work, factory: &Slot, (id, stop): (&str, bool), by: &Actor) -> Reply {
    let Some(workspace) = work.tabs().find(id) else {
        return refused(Refusal::Unknown);
    };
    let Some(orders) = factory.running_in(&workspace.folder) else {
        return unknown_work();
    };
    if !orders.is_empty() {
        return Reply::refused(tf(
            "Es laufen noch Aufträge: {}. Halte sie zuerst in der Software Factory an.",
            &[&orders.join(", ")],
        ));
    }
    let Some(held) = Held::of(work, &workspace) else {
        return unknown_work();
    };
    if !held.is_empty() && !stop {
        return Reply::Refused(ide_wire::Refusal::in_use(held.names()));
    }
    // The sessions go first: where they cannot end, nothing else of the workspace has ended either.
    if !end_sessions(work.agents(), &held.agents, by) {
        return Reply::refused_as(
            refusal::BUSY,
            t(
                "Die Agenten des Arbeitsbereichs ließen sich nicht beenden. Er bleibt deshalb auf dem Server; versuche es gleich noch einmal.",
            ),
        );
    }
    for terminal in &held.terminals {
        work.terminals().close(terminal.0);
    }
    done(work.tabs().remove(id).map(|removed| {
        for tab in &removed.tabs {
            crate::tab_calls::close_prompts(work, tab);
        }
    }))
}

/// The answer while nobody can tell what runs in a workspace, which then stays with everything in it.
fn unknown_work() -> Reply {
    Reply::refused_as(
        refusal::BUSY,
        t(
            "Der Server konnte nicht feststellen, was im Arbeitsbereich noch läuft. Es wurde nichts beendet; versuche es gleich noch einmal.",
        ),
    )
}

/// Ends the sessions `ended` names for `by`; whether the agents' thread confirmed each.
fn end_sessions(agents: &Agents, ended: &[(u64, String)], by: &Actor) -> bool {
    let (tell, heard) = std::sync::mpsc::channel();
    for (id, _) in ended {
        let tell = tell.clone();
        let answer = move |reply| {
            let _ = tell.send(reply);
        };
        agents.end_by(Caller::server(by), *id, Box::new(answer));
    }
    let until = std::time::Instant::now() + agents.patience();
    ended.iter().all(|_| {
        let left = until.saturating_duration_since(std::time::Instant::now());
        matches!(heard.recv_timeout(left), Ok(Ok(())))
    })
}

/// What runs in a workspace: terminals and agent sessions by their number and name.
struct Held {
    terminals: Vec<(u64, String)>,
    agents: Vec<(u64, String)>,
}

impl Held {
    /// The terminals and sessions a tab of `workspace` shows or that started in its folder; `None` when the agents'
    /// thread did not say which sessions run.
    fn of(work: &Work, workspace: &crate::tabs::Workspace) -> Option<Held> {
        let folder = &workspace.folder;
        let tabbed_terminal =
            |id: u64| (workspace.tabs.iter()).any(|tab| tab.backing == ide_companion::Backing::Terminal(id));
        let terminals = (work.terminals().list().into_iter())
            .filter(|terminal| terminal.running && (terminal.cwd.starts_with(folder) || tabbed_terminal(terminal.id)))
            .map(|terminal| {
                let name = match terminal.title.as_str() {
                    "" => t("Terminal").to_owned(),
                    title => title.to_owned(),
                };
                (terminal.id, name)
            })
            .collect();
        let tabbed_agent = |id: u64| workspace.tabs.iter().any(|tab| tab.session == Some(id));
        let agents = (sessions::running(work.agents())?.into_iter())
            .filter(|agent| agent.thread.cwd().starts_with(folder) || tabbed_agent(agent.id))
            .map(|agent| (agent.id, naming::name_of(&agent.thread)))
            .collect();
        Some(Held { terminals, agents })
    }

    fn is_empty(&self) -> bool {
        self.terminals.is_empty() && self.agents.is_empty()
    }

    fn names(&self) -> Vec<String> {
        (self.agents.iter().chain(&self.terminals))
            .map(|(_, name)| name.clone())
            .collect()
    }
}

/// The folders inside `folder`, the home folder when `None`; never outside `home`, so a paired device sees no more of
/// the machine than its user's own folders (R145).
pub(crate) fn browse(home: &Path, folder: Option<&Path>) -> Reply {
    let home = std::fs::canonicalize(home).unwrap_or_else(|_| home.to_path_buf());
    let asked = folder.map_or_else(
        || home.clone(),
        |folder| {
            if folder.is_absolute() {
                folder.to_path_buf()
            } else {
                home.join(folder)
            }
        },
    );
    let Ok(folder) = std::fs::canonicalize(&asked) else {
        return Reply::refused_as(refusal::NO_FOLDER, t("Den Ordner gibt es nicht."));
    };
    if !folder.starts_with(&home) {
        return Reply::refused_as(refusal::NO_FOLDER, t("Wählbar sind nur Ordner im Home-Ordner."));
    }
    let folders = match inside(&folder) {
        Ok(folders) => folders,
        Err(error) => return Reply::refused(error.to_string()),
    };
    let parent = (folder != home)
        .then(|| folder.parent().map(Path::to_path_buf))
        .flatten()
        .filter(|parent| parent.starts_with(&home));
    Reply::Folders(FolderList {
        shown: crate::tabs::workspace_list::shown(&folder),
        folder,
        parent,
        folders,
    })
}

/// The names of the folders in `folder` that are not hidden, sorted as Finder sorts them.
fn inside(folder: &Path) -> std::io::Result<Vec<String>> {
    let mut folders: Vec<String> = (std::fs::read_dir(folder)?.flatten())
        .filter_map(|entry| {
            let name = entry.file_name().into_string().ok()?;
            let path: PathBuf = entry.path();
            (!name.starts_with('.') && path.is_dir()).then_some(name)
        })
        .collect();
    folders.sort_by_key(|name| name.to_lowercase());
    Ok(folders)
}

#[cfg(test)]
mod tests;
