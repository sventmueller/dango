//! Orders of the Software Factory for the iPhone (E254) in a server whose app runs the factory (E289): the orders of
//! each trusted local folder join its workspace in the snapshot, and the iPhone's order commands go to the factory,
//! whether a Mac client is connected or not. A server without a factory, as under Linux (E296), leaves both alone.

use std::path::PathBuf;

use ide_companion::{Action, Session, Want};
use splat_i18n::t;

use super::carry::{Handled, refused};
use super::snapshot::workspace_of;
use super::state::Ids;
use crate::factory::{OrderAnswer, OrderCall};
use crate::hub::Hub;
use crate::tabs::Workspace;

/// The orders of `workspace`, known to the iPhone as `id`, while the factory runs for its folder.
pub(crate) fn sessions(hub: &Hub, workspace: &Workspace, id: &str) -> Option<Vec<Session>> {
    if !takes_orders(workspace) {
        return None;
    }
    let call = OrderCall::Sessions {
        workspace: id.to_owned(),
    };
    match hub.orders(&workspace.folder, call)? {
        OrderAnswer::Sessions(sessions) => Some(sessions),
        _ => None,
    }
}

fn takes_orders(workspace: &Workspace) -> bool {
    workspace.trusted && workspace.remote.is_none()
}

/// The folder and workspace id of the order the iPhone knows as `session`.
fn folder_of(hub: &Hub, ids: &Ids, session: &str) -> Option<(PathBuf, String)> {
    (hub.tabs().kept().workspaces.into_iter())
        .filter(takes_orders)
        .map(|workspace| {
            let id = ids.workspace(&workspace.folder);
            (workspace.folder, id)
        })
        .find(|(_, id)| session.starts_with(&format!("{id}-order-")))
}

fn gone() -> Handled {
    refused(t("Den Auftrag gibt es auf dem Mac nicht mehr."))
}

/// Carries out `action` when it is about orders and the server runs the factory.
pub(crate) fn carry_out(hub: &Hub, ids: &Ids, action: &Action) -> Option<Handled> {
    if !hub.has_factory() {
        return None;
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
                return Some(refused(t("Dem Ordner ist auf dem Mac noch nicht vertraut.")));
            }
            if workspace.remote.is_some() {
                return None;
            }
            (workspace.folder, OrderCall::New(text.clone()))
        }
        _ => return None,
    };
    Some(match hub.orders(&root, call) {
        Some(OrderAnswer::Detail(detail)) => Handled::Detail(detail),
        Some(OrderAnswer::Done) => Handled::Done,
        Some(OrderAnswer::Refused(why)) => Handled::Refused(why),
        Some(OrderAnswer::Sessions(_)) | None => refused(t("Die Software Factory läuft für diesen Ordner nicht.")),
    })
}
