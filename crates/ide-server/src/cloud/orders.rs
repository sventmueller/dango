//! Orders of the Software Factory for the iPhone (E254) in a server whose app runs the factory (E289): the orders of
//! each trusted local folder join its workspace in the snapshot, and the iPhone's order commands go to the factory,
//! whether a Mac client is connected or not. A server without a factory leaves both alone, and where it said why, as a
//! Linux server without a working sandbox (E303), a new order hears that.

use std::path::PathBuf;

use ide_companion::{Action, Session, Want};
use splat_i18n::t;

use super::Host;
use super::commands::{Handled, refused, unknown};
use super::ids::Ids;
use super::snapshot::workspace_of;
use crate::factory::{OrderAnswer, OrderCall};
use crate::tabs::Workspace;
use crate::trust::not_trusted;

/// The orders of `workspace`, known to the iPhone as `id`, while the factory runs for its folder.
pub(crate) fn sessions(hub: &dyn Host, workspace: &Workspace, id: &str) -> Option<Vec<Session>> {
    if !takes_orders(workspace) {
        return None;
    }
    let call = OrderCall::Sessions {
        workspace: id.to_owned(),
    };
    match hub.factory().orders(&workspace.folder, call)? {
        OrderAnswer::Sessions(sessions) => Some(sessions),
        _ => None,
    }
}

fn takes_orders(workspace: &Workspace) -> bool {
    workspace.trusted && workspace.remote.is_none()
}

/// Whether the iPhone offers new orders in `workspace` without a client: where the factory runs, or where the server
/// says why it does not.
pub(crate) fn offered(hub: &dyn Host, workspace: &Workspace) -> bool {
    takes_orders(workspace) && (hub.factory().is_installed() || hub.factory().off_why().is_some())
}

/// The folder and workspace id of the order the iPhone knows as `session`.
fn folder_of(hub: &dyn Host, ids: &Ids, session: &str) -> Option<(PathBuf, String)> {
    (hub.tabs().kept().workspaces.into_iter())
        .filter(takes_orders)
        .map(|workspace| {
            let id = ids.workspace(&workspace.folder);
            (workspace.folder, id)
        })
        .find(|(_, id)| session.starts_with(&format!("{id}-order-")))
}

/// Why no order starts in a whole home folder, which no machine trusts; the Mac says the same when it lets the folder
/// run programs here.
fn home_refused() -> String {
    format!(
        "{}. {}",
        t("Die Software Factory arbeitet nicht im ganzen Home-Ordner"),
        t(
            "Sie arbeitet nur in einem Projektordner: Öffne auf dem Mac einen Ordner darin als eigenen entfernten Arbeitsbereich. Git, Tests und CI laufen im Home-Ordner weiter auf dem Server."
        )
    )
}

fn gone() -> Handled {
    refused(t("Den Auftrag gibt es nicht mehr."))
}

/// Carries out `action` when it is about orders and the server runs the factory.
pub(crate) fn carry_out(hub: &dyn Host, ids: &Ids, action: &Action) -> Option<Handled> {
    if !hub.factory().is_installed() {
        let why = hub.factory().off_why()?;
        return match action {
            Action::NewOrder { workspace, .. }
                if workspace_of(hub, ids, workspace).is_some_and(|w| takes_orders(&w)) =>
            {
                Some(refused(why))
            }
            _ => None,
        };
    }
    let (root, call) = match action {
        Action::Order { session, act } => match folder_of(hub, ids, session) {
            Some((root, workspace)) => (
                root,
                OrderCall::Act {
                    workspace,
                    session: session.clone(),
                    act: act.clone(),
                },
            ),
            None => return Some(gone()),
        },
        Action::Fetch(Want::Order { session }) => match folder_of(hub, ids, session) {
            Some((root, workspace)) => (
                root,
                OrderCall::View {
                    workspace,
                    session: session.clone(),
                },
            ),
            None => return Some(gone()),
        },
        Action::Fetch(Want::OrderDiff { session, file }) => match folder_of(hub, ids, session) {
            Some((root, workspace)) => (
                root,
                OrderCall::Diff {
                    workspace,
                    session: session.clone(),
                    file: file.clone(),
                },
            ),
            None => return Some(gone()),
        },
        Action::NewOrder { workspace, text } => {
            let workspace = workspace_of(hub, ids, workspace)?;
            if !workspace.trusted {
                return Some(refused(not_trusted()));
            }
            if workspace.remote.is_some() {
                return None;
            }
            if ide_project::trust::too_broad(&workspace.folder, &ide_core::home()) {
                return Some(refused(&home_refused()));
            }
            (workspace.folder, OrderCall::New(text.clone()))
        }
        _ => return None,
    };
    let changes = matches!(call, OrderCall::Act { .. } | OrderCall::New(_));
    Some(match hub.factory().orders(&root, call) {
        Some(OrderAnswer::Detail(detail)) => Handled::Detail(*detail),
        Some(OrderAnswer::Done) => Handled::Done,
        Some(OrderAnswer::Refused(why)) => Handled::Refused(why),
        Some(OrderAnswer::Late) if changes => unknown(),
        Some(OrderAnswer::Sessions(_) | OrderAnswer::Late) | None => {
            refused(t("Die Software Factory läuft für diesen Ordner nicht."))
        }
    })
}

#[cfg(test)]
mod tests;
