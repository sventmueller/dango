//! The workspaces and tabs as clients list them, and which of these lists a change touched.

use ide_companion::Kind;
use ide_thread::actor::{self, Actor};
use ide_wire::{TabEntry, TabKind, TabList, WorkspaceEntry};

use crate::kept::{Kept, Tab, Workspace};

/// The workspace as clients list it.
pub(crate) fn workspace_entry(workspace: &Workspace) -> WorkspaceEntry {
    WorkspaceEntry {
        id: workspace.id.clone(),
        folder: workspace.folder.clone(),
        name: workspace.name.clone(),
        shown: workspace.path.clone(),
        trusted: workspace.trusted,
        trusted_by: trusted_by(workspace),
    }
}

/// Who trusted `workspace`: a server of 1.0.48 kept only that it was done on the phone.
fn trusted_by(workspace: &Workspace) -> Option<Actor> {
    let phone = || workspace.trusted_on_phone.then(|| Actor::of(actor::PHONE));
    (workspace.trusted_by.clone().or_else(phone)).filter(|_| workspace.trusted)
}

/// What identifies the list as clients see it, so a change of anything else does not raise the revision.
pub(crate) fn listed(kept: &Kept) -> Vec<(WorkspaceEntry, bool)> {
    (kept.workspaces.iter())
        .filter(|w| w.owned())
        .map(|w| (workspace_entry(w), w.runs_untrusted))
        .collect()
}

/// The tab as clients list it, in `workspace`.
pub fn tab_entry(workspace: &Workspace, tab: &Tab) -> TabEntry {
    TabEntry {
        id: tab.id.clone(),
        kind: match tab.kind {
            Kind::Terminal => TabKind::Terminal,
            Kind::Agent | Kind::Order => TabKind::Agent,
        },
        title: tab.title.clone(),
        agent: tab.agent.clone(),
        conversation: tab.conversation().map(str::to_owned),
        session: tab.session.filter(|_| !tab.stopped),
        terminal: tab.terminal(),
        trusted: workspace.trusted,
        once: tab.key.clone(),
    }
}

/// The tabs of `workspace` as clients list them, in the state of generation `epoch`.
pub fn list_of(workspace: &Workspace, epoch: &str) -> TabList {
    TabList {
        workspace: workspace.id.clone(),
        revision: workspace.tab_revision,
        tabs: (workspace.tabs.iter().filter(|tab| tab.kept()))
            .map(|tab| tab_entry(workspace, tab))
            .collect(),
        epoch: epoch.to_owned(),
    }
}

/// Raises the tab revision of each workspace of the list whose tabs changed from `before`, and gives each with its new
/// revision; a new workspace without tabs is no change.
pub(crate) fn count_changes(before: &Kept, after: &mut Kept) -> Vec<(String, u64)> {
    let mut changed = Vec::new();
    for workspace in after.workspaces.iter_mut().filter(|w| w.owned()) {
        let now = list_of(workspace, "");
        let was = (before.workspaces.iter())
            .find(|w| w.id == workspace.id)
            .map(|w| list_of(w, ""));
        let differs = match was {
            Some(was) => was.tabs != now.tabs,
            None => !now.tabs.is_empty(),
        };
        if differs {
            workspace.tab_revision += 1;
            changed.push((workspace.id.clone(), workspace.tab_revision));
        }
    }
    changed
}
