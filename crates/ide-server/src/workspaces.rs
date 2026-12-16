//! The clients' calls about the server's list of workspaces (docs/phase-25.md, E379–E382): making, taking off, naming,
//! ordering and trusting workspaces, and the folders to pick one from.

use std::path::{Path, PathBuf};

use ide_wire::{Call, FolderList, Reply};
use splat_i18n::{t, tf};

use crate::hub::Hub;
use crate::tabs::owned::{Asker, Refusal};

/// Answers `call`, one of the calls about the list, from a client.
pub(crate) fn answer(hub: &Hub, call: Call) -> Reply {
    answer_from(hub, call, Asker::Client)
}

/// Answers `call` from `from`.
pub(crate) fn answer_from(hub: &Hub, call: Call, from: Asker) -> Reply {
    match call {
        Call::Workspaces => Reply::Workspaces(hub.tabs().list()),
        Call::CreateWorkspace(new) => match hub.tabs().create(new, &ide_core::paths::home(), from) {
            Ok((entry, untrusted)) => {
                if let Some(why) = untrusted {
                    ide_core::diag::report("trusting a new workspace", why);
                }
                if entry.trusted {
                    run_orders(hub, &entry.folder);
                }
                Reply::Workspace(entry)
            }
            Err(refusal) => refused(refusal),
        },
        Call::RemoveWorkspace { id, stop } => remove(hub, &id, stop),
        Call::RenameWorkspace { id, name, revision } => done(hub.tabs().rename(&id, &name, revision)),
        Call::MoveWorkspace { id, to, revision } => done(hub.tabs().move_to(&id, to, revision)),
        Call::TrustWorkspace { id, trusted } => match hub.tabs().set_trusted(&id, trusted, from) {
            Ok(folder) => {
                if trusted {
                    run_orders(hub, &folder);
                }
                Reply::Done
            }
            Err(refusal) => refused(refusal),
        },
        Call::BrowseFolders { folder } => browse(&ide_core::paths::home(), folder.as_deref()),
        _ => Reply::Refused {
            reason: "not a call about the workspaces".into(),
        },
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
        Refusal::Stale(revision) => Reply::Stale(revision),
        Refusal::Unknown => Reply::Refused {
            reason: t("Den Arbeitsbereich gibt es auf dem Server nicht mehr.").to_owned(),
        },
        Refusal::Refused(reason) => Reply::Refused { reason },
    }
}

/// Lets the factory run the orders of the trusted `folder`, which it starts showing and keeps after a restart.
fn run_orders(hub: &Hub, folder: &Path) {
    for call in [
        ide_leitstand::wire::Call::Attach(folder.to_path_buf()),
        ide_leitstand::wire::Call::TrustChanged(folder.to_path_buf()),
    ] {
        if let Ok(call) = serde_json::to_string(&call) {
            hub.factory_call(0, call, Box::new(|_| {}));
        }
    }
}

/// Takes the workspace `id` off the list. Its terminals and agent sessions end first, which only `stop` allows; its
/// running orders are never ended here, since they hold worktrees the user decides about in the factory.
fn remove(hub: &Hub, id: &str, stop: bool) -> Reply {
    let Some(workspace) = hub.tabs().find(id) else {
        return refused(Refusal::Unknown);
    };
    let orders = hub.orders_running_in(&workspace.folder);
    if !orders.is_empty() {
        return Reply::Refused {
            reason: tf(
                "Es laufen noch Aufträge: {}. Halte sie zuerst in der Software Factory an.",
                &[&orders.join(", ")],
            ),
        };
    }
    let work = Work::of(hub, &workspace);
    if !work.is_empty() && !stop {
        return Reply::Busy(work.names());
    }
    for terminal in &work.terminals {
        hub.terminals().close(terminal.0);
    }
    for agent in &work.agents {
        hub.agents().end(agent.0, Box::new(|_| {}));
    }
    done(hub.tabs().remove(id).map(|_| ()))
}

/// What runs in a workspace: terminals and agent sessions by their number and name.
struct Work {
    terminals: Vec<(u64, String)>,
    agents: Vec<(u64, String)>,
}

impl Work {
    /// The terminals and sessions a tab of `workspace` shows or that started in its folder.
    fn of(hub: &Hub, workspace: &crate::tabs::Workspace) -> Work {
        let folder = &workspace.folder;
        let tabbed_terminal =
            |id: u64| (workspace.tabs.iter()).any(|tab| tab.backing == ide_companion::Backing::Terminal(id));
        let terminals = (hub.terminals().list().into_iter())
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
        let agents = (crate::cloud::state::agents(hub).into_iter())
            .filter(|agent| agent.thread.cwd().starts_with(folder) || tabbed_agent(agent.id))
            .map(|agent| {
                let name = match agent.thread.title() {
                    "" => agent.thread.agent().to_owned(),
                    title => title.to_owned(),
                };
                (agent.id, name)
            })
            .collect();
        Work { terminals, agents }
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
        return Reply::Refused {
            reason: t("Den Ordner gibt es nicht.").to_owned(),
        };
    };
    if !folder.starts_with(&home) {
        return Reply::Refused {
            reason: t("Wählbar sind nur Ordner im Home-Ordner.").to_owned(),
        };
    }
    let folders = match inside(&folder) {
        Ok(folders) => folders,
        Err(error) => {
            return Reply::Refused {
                reason: error.to_string(),
            };
        }
    };
    let parent = (folder != home)
        .then(|| folder.parent().map(Path::to_path_buf))
        .flatten()
        .filter(|parent| parent.starts_with(&home));
    Reply::Folders(FolderList {
        shown: crate::cloud::state::shown(&folder),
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
