//! The workspaces a launch has yet to put back (E202): their rows show in their places from the start, and a click on
//! one puts it back next and shows it.

use std::path::{Path, PathBuf};

use ide_ui_common::workspace_host::{WindowId, WorkspaceId};
use ide_ui_workspaces::panel::{Row, Status};
use ide_workspaces::windows::Window;

use super::Groups;

/// A workspace still to come back, under an id no window has.
#[derive(Clone)]
pub(crate) struct Coming {
    /// The workspace of its group that came back first.
    pub(crate) front: WindowId,
    /// Its place among all workspaces of its group.
    pub(crate) slot: usize,
    pub(crate) id: u64,
    pub(crate) title: String,
    pub(crate) folder: Option<PathBuf>,
}

impl Coming {
    /// The id of the workspace at `index` among the windows of a launch, counted down from the top so that no window's
    /// id, counted up from one, meets it.
    pub(crate) fn id_of(index: usize) -> u64 {
        u64::MAX - index as u64
    }
}

impl Groups {
    /// The workspaces in `coming` show in their groups until each comes back.
    pub(crate) fn expect(&self, coming: Vec<Coming>) {
        *self.coming.borrow_mut() = coming;
    }

    /// Workspace `id` came back, or will not; none is waited for after `None`.
    pub(crate) fn arrived(&self, id: Option<u64>) {
        let mut coming = self.coming.borrow_mut();
        match id {
            Some(id) => coming.retain(|workspace| workspace.id != id),
            None => coming.clear(),
        }
        if self
            .wanted
            .get()
            .is_some_and(|wanted| Some(wanted) == id || id.is_none())
        {
            self.wanted.set(None);
        }
    }

    /// Asks for workspace `id` next, if it is still to come back.
    fn want(&self, id: u64) {
        if self.coming.borrow().iter().any(|workspace| workspace.id == id) {
            self.wanted.set(Some(id));
        }
    }

    /// The workspace a click asked for, once.
    pub(crate) fn take_wanted(&self) -> Option<u64> {
        self.wanted.take()
    }

    /// The folders of every workspace still to come back.
    pub(crate) fn coming_folders(&self) -> Vec<PathBuf> {
        self.coming
            .borrow()
            .iter()
            .filter_map(|workspace| workspace.folder.clone())
            .collect()
    }

    /// Whether the workspace of `folder` is still to come back.
    pub(crate) fn is_coming(&self, lists: &crate::server_workspaces::Lists, folder: &Path) -> bool {
        let folder = lists.resolved(folder);
        (self.coming_folders().iter()).any(|coming| lists.resolved(coming) == folder)
    }

    /// The workspaces of `group` still to come back, by their places.
    fn coming_in(&self, group: &Window) -> Vec<Coming> {
        let mut coming: Vec<Coming> = self
            .coming
            .borrow()
            .iter()
            .filter(|workspace| group.contains(workspace.front.get()))
            .cloned()
            .collect();
        coming.sort_by_key(|workspace| workspace.slot);
        coming
    }
}

/// Puts the rows of the workspaces of `group` still to come back into `rows` at their places.
pub(super) fn insert_rows(groups: &Groups, group: &Window, rows: &mut Vec<Row>) {
    for workspace in groups.coming_in(group) {
        let row = Row {
            id: WorkspaceId::new(workspace.id),
            title: workspace.title,
            folder: workspace.folder,
            remote: None,
            status: Status::Quiet,
            shown: false,
            trusted_on_phone: false,
        };
        rows.insert(workspace.slot.min(rows.len()), row);
    }
}

/// A click on workspace `id`, if it is still to come back, puts it back next.
pub(super) fn ask(groups: &Groups, id: WorkspaceId) {
    groups.want(id.get());
}
