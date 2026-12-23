//! The iPhone's commands about the server's list of workspaces (docs/phase-25.md, E388): they name a workspace by the
//! id the snapshot shows, which maps to the list's own, and the list answers them as it answers a client.

use std::path::{Component, Path, PathBuf};

use ide_companion::{Action, Detail, FolderList, Want};
use ide_thread::actor::Actor;
use ide_wire::{NewWorkspace, Reply, refusal};
use splat_i18n::t;

use super::Host;
use super::commands::{Handled, refused};
use super::ids::Ids;
use super::open::folder_of_work;
use super::snapshot::workspace_of;
use crate::calls::WorkspaceCall;
use crate::sessions::Agent;
use crate::tabs::workspace_list::Asker;

/// Carries out `action` when it is about the list of workspaces, `None` for any other.
pub(crate) fn carry_out(
    hub: &dyn Host,
    ids: &Ids,
    agents: &[Agent],
    action: &Action,
    actor: &Actor,
) -> Option<Handled> {
    carry_out_below(hub, ids, agents, (action, actor), &ide_core::paths::home())
}

/// [`carry_out`] for a server whose home folder is `home`, the only place the iPhone makes workspaces in (R145).
pub(super) fn carry_out_below(
    hub: &dyn Host,
    ids: &Ids,
    agents: &[Agent],
    (action, actor): (&Action, &Actor),
    home: &Path,
) -> Option<Handled> {
    let asker = Asker::phone(actor.clone());
    let call = match action {
        Action::CreateWorkspace {
            folder,
            name,
            make_folder,
            trust,
            ..
        } => {
            let Some(folder) = below(home, folder) else {
                return Some(refused(t("Wählbar sind nur Ordner im Home-Ordner.")));
            };
            WorkspaceCall::Create(NewWorkspace {
                folder,
                name: name.clone(),
                make_folder: *make_folder,
                trust: *trust,
            })
        }
        Action::Fetch(Want::Folders { folder, .. }) => {
            return Some(handled(crate::workspaces::browse(
                home,
                folder.as_deref().map(Path::new),
            )));
        }
        Action::RemoveWorkspace { workspace, stop } => match listed(hub, ids, workspace) {
            Some(id) => WorkspaceCall::Remove { id, stop: *stop },
            None => return Some(unknown()),
        },
        Action::TrustWorkspace { workspace, trusted } => {
            match listed(hub, ids, workspace)
                .or_else(|| trusted.then(|| put_on_list(hub, (ids, agents), workspace, &asker))?)
            {
                Some(id) => WorkspaceCall::Trust { id, trusted: *trusted },
                None => return Some(unknown()),
            }
        }
        _ => return None,
    };
    Some(handled(crate::workspaces::answer(
        hub.work(),
        hub.factory(),
        call,
        &asker,
    )))
}

/// The list's id of the workspace the snapshot shows as `shown`; a workspace a client only passes on has none.
fn listed(hub: &dyn Host, ids: &Ids, shown: &str) -> Option<String> {
    (hub.tabs().list().workspaces.into_iter())
        .find(|entry| ids.workspace(&entry.folder) == shown)
        .map(|entry| entry.id)
}

/// Puts the folder of this machine on the list that the snapshot shows as `shown` only because something runs or a tab
/// opened there, so the iPhone can trust it as any other (E478), and gives its id.
fn put_on_list(hub: &dyn Host, (ids, agents): (&Ids, &[Agent]), shown: &str, asker: &Asker) -> Option<String> {
    let folder = match workspace_of(hub, ids, shown) {
        Some(passing) if passing.remote.is_some() => return None,
        Some(passing) => passing.folder,
        None => folder_of_work(hub, ids, agents, shown)?,
    };
    let new = NewWorkspace {
        folder,
        name: None,
        make_folder: false,
        trust: false,
    };
    match crate::workspaces::answer(hub.work(), hub.factory(), WorkspaceCall::Create(new), asker) {
        Reply::Workspace(entry) => Some(entry.id),
        _ => None,
    }
}

/// `folder` as a path inside `home`, `None` when it would leave it or lie in a hidden folder such as `.git` (E271).
fn below(home: &Path, folder: &str) -> Option<PathBuf> {
    let path = Path::new(folder);
    let path = if path.is_absolute() {
        path.to_path_buf()
    } else {
        home.join(path)
    };
    let below = path.strip_prefix(home).ok()?;
    let hidden = below.components().any(|part| match part {
        Component::Normal(name) => name.to_string_lossy().starts_with('.'),
        _ => true,
    });
    (!hidden).then_some(path)
}

fn unknown() -> Handled {
    refused(t("Den Arbeitsbereich gibt es auf dem Server nicht mehr."))
}

fn handled(reply: Reply) -> Handled {
    match reply {
        Reply::Done | Reply::Workspace(_) => Handled::Done,
        Reply::Folders(list) => Handled::Detail(Detail::Folders(FolderList {
            folder: list.folder.to_string_lossy().into_owned(),
            shown: list.shown,
            parent: list.parent.map(|parent| parent.to_string_lossy().into_owned()),
            folders: list.folders,
        })),
        Reply::Refused(why) if why.is(refusal::IN_USE) => {
            Handled::Detail(Detail::Busy(why.detail(refusal::WORK).unwrap_or_default()))
        }
        Reply::Refused(why) => Handled::Refused(why.reason),
        _ => refused(t("Der Server antwortet nicht.")),
    }
}
