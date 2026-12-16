//! The iPhone's commands about the server's list of workspaces (docs/phase-25.md, E388): they name a workspace by the
//! id the snapshot shows, which maps to the list's own, and the list answers them as it answers a client.

use std::path::{Component, Path, PathBuf};

use ide_companion::{Action, Detail, FolderList, Want};
use ide_wire::{Call, NewWorkspace, Reply};
use splat_i18n::t;

use super::carry::{Handled, refused};
use super::state::Ids;
use crate::hub::Hub;

/// Carries out `action` when it is about the list of workspaces, `None` for any other.
pub(crate) fn carry_out(hub: &Hub, ids: &Ids, action: &Action) -> Option<Handled> {
    carry_out_below(hub, ids, action, &ide_core::paths::home())
}

/// [`carry_out`] for a server whose home folder is `home`, the only place the iPhone makes workspaces in (R145).
pub(super) fn carry_out_below(hub: &Hub, ids: &Ids, action: &Action, home: &Path) -> Option<Handled> {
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
            Call::CreateWorkspace(NewWorkspace {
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
            Some(id) => Call::RemoveWorkspace { id, stop: *stop },
            None => return Some(unknown()),
        },
        Action::TrustWorkspace { workspace, trusted } => match listed(hub, ids, workspace) {
            Some(id) => Call::TrustWorkspace { id, trusted: *trusted },
            None => return Some(unknown()),
        },
        _ => return None,
    };
    Some(handled(crate::workspaces::answer_from(
        hub,
        call,
        crate::tabs::owned::Asker::Phone,
    )))
}

/// The list's id of the workspace the snapshot shows as `shown`; a workspace a client only passes on has none.
fn listed(hub: &Hub, ids: &Ids, shown: &str) -> Option<String> {
    (hub.tabs().list().workspaces.into_iter())
        .find(|entry| ids.workspace(&entry.folder) == shown)
        .map(|entry| entry.id)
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
        Reply::Busy(names) => Handled::Detail(Detail::Busy(names)),
        Reply::Folders(list) => Handled::Detail(Detail::Folders(FolderList {
            folder: list.folder.to_string_lossy().into_owned(),
            shown: list.shown,
            parent: list.parent.map(|parent| parent.to_string_lossy().into_owned()),
            folders: list.folders,
        })),
        Reply::Refused { reason } => Handled::Refused(reason),
        _ => refused(t("Der Server antwortet nicht.")),
    }
}
