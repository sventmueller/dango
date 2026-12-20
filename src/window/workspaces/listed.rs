//! The workspaces of the server's list as the groups show them (E378): a window's workspace is the listed one of its
//! folder; a listed workspace without a window, as one another client made or one of a group that closed, is a row
//! of the main group, whose window opens once it is shown.

use std::path::PathBuf;

use ide_ui_common::workspace_host::WorkspaceId;
use ide_ui_workspaces::panel::{Row, Section, Status};
use objc2::rc::Retained;
use splat_i18n::t;

use crate::servers::Reach;
use ide_wire::WorkspaceEntry;

use crate::window::WindowController;

/// The listed workspace of `controller`'s folder; a remote workspace's is its server's.
pub(crate) fn entry_of(controller: &WindowController) -> Option<WorkspaceEntry> {
    if crate::window::remote_of(controller).is_some() {
        return None;
    }
    let folder = controller.folder().project()?;
    controller.context().server_workspaces().entry_of(&folder)
}

/// Whether `controller`'s workspace is listed while the server does not answer, or keeps no list, so the list shows as it
/// was last and changes nothing (E384); the user is told so.
pub(super) fn read_only(controller: &WindowController) -> bool {
    if entry_of(controller).is_none() || controller.context().server_workspaces().is_live() {
        return false;
    }
    crate::server_workspaces::failed(
        splat_i18n::t("Die Liste der Arbeitsbereiche ließ sich nicht ändern"),
        &crate::server_workspaces::why_not_live(controller.context()),
    );
    true
}

/// Adds the rows of the listed workspaces without a window after `rows`, the main group's.
pub(super) fn add_rows(controller: &WindowController, rows: &mut Vec<Row>) {
    let cx = controller.context();
    let mut coming: Vec<PathBuf> = cx.workspaces().coming_folders();
    coming.extend(
        rows.iter()
            .filter(|row| row.remote.is_none())
            .filter_map(|row| row.folder.clone()),
    );
    for entry in crate::server_workspaces::unopened(cx, &coming) {
        rows.push(Row {
            id: WorkspaceId::new(cx.server_workspaces().row_id(&entry.id)),
            title: entry.name.clone(),
            folder: Some(entry.folder.clone()),
            remote: None,
            status: Status::Quiet,
            shown: false,
            trusted_on_phone: entry.trusted_on_phone(),
        });
    }
}

/// Shows the listed workspace of row `id` in `owner`'s group, its window made now; whether the row was one.
pub(super) fn show(owner: &WindowController, id: WorkspaceId) -> bool {
    if let Some((server, entry)) = server_row(owner, id) {
        crate::servers::open_entry(owner, &server, &entry);
        return true;
    }
    let Some(entry) = owner.context().server_workspaces().of_row(id.get()) else {
        return false;
    };
    super::join(owner, entry.folder);
    true
}

/// `controller`'s workspace moved in its group: the server's list puts it beside the same listed neighbours.
pub(super) fn moved(controller: &WindowController) {
    let Some(entry) = entry_of(controller) else {
        return;
    };
    let order: Vec<Option<String>> = super::members(controller)
        .iter()
        .map(|member| entry_of(member).map(|entry| entry.id))
        .collect();
    let at = order.iter().position(|id| id.as_deref() == Some(&*entry.id));
    let Some(at) = at else { return };
    let before = order[at + 1..].iter().flatten().next().cloned();
    let after = order[..at].iter().rev().flatten().next().cloned();
    crate::server_workspaces::move_to(controller.context(), &entry.id, after.as_deref(), before.as_deref());
}

/// The added server and workspace there that `member`, a remote workspace, shows.
pub(crate) fn server_of(member: &WindowController) -> Option<(String, String)> {
    let remote = crate::window::remote_of(member)?;
    let target = remote.target();
    let key = target.account();
    let folder = std::path::Path::new(&target.folder);
    let sections = member.context().servers().sections();
    let (_, _, entries) = sections.into_iter().find(|(known, _, _)| *known == key)?;
    let entry = entries.into_iter().find(|entry| entry.folder == folder)?;
    Some((key, entry.id))
}

/// The added server and workspace there a window shows, if it shows one.
type Claim = Option<(String, String)>;

/// The workspaces of the added servers under their headings, those with a window of `owner`'s group as its rows.
pub(super) fn sections(owner: &WindowController) -> Vec<Section> {
    let cx = owner.context();
    let members = super::members(owner);
    let claimed: Vec<(Claim, &Retained<WindowController>)> =
        members.iter().map(|member| (server_of(member), member)).collect();
    (cx.servers().sections().into_iter())
        .map(|(key, reach, entries)| Section {
            title: key.clone(),
            takes_new: !matches!(reach, Reach::Mismatch(_)),
            detail: match &reach {
                Reach::Connecting => Some(t("Verbindet …").to_owned()),
                Reach::Connected => None,
                Reach::Failed(_) => Some(t("Nicht erreichbar").to_owned()),
                Reach::Mismatch(mismatch) => Some(mismatch.brief.to_owned()),
            },
            why: match reach {
                Reach::Failed(why) | Reach::Mismatch(crate::servers::Mismatch { why, .. }) => Some(why),
                Reach::Connecting | Reach::Connected => None,
            },
            rows: (entries.iter())
                .map(|entry| {
                    let member = (claimed.iter())
                        .find(|(server, _)| server.as_ref().is_some_and(|(k, id)| *k == key && *id == entry.id));
                    match member {
                        Some((_, member)) => super::member_row(owner, member),
                        None => Row {
                            id: WorkspaceId::new(cx.server_workspaces().row_id(&format!("{key}\n{}", entry.id))),
                            title: entry.name.clone(),
                            folder: None,
                            remote: Some(ide_ui_workspaces::Remote {
                                account: key.clone(),
                                folder: entry.shown.clone(),
                                connection: ide_ui_workspaces::Connection::Connected,
                            }),
                            status: Status::Quiet,
                            shown: false,
                            trusted_on_phone: false,
                        },
                    }
                })
                .collect(),
            server: key,
        })
        .collect()
}

/// The added server and workspace there of row `id`, one without a window.
pub(super) fn server_row(owner: &WindowController, id: WorkspaceId) -> Option<(String, WorkspaceEntry)> {
    let cx = owner.context();
    let key = cx.server_workspaces().row_key(id.get())?;
    let (server, workspace) = key.split_once('\n')?;
    Some((server.to_owned(), cx.servers().entry(server, workspace)?))
}
