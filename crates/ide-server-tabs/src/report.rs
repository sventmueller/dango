//! What the client of a connection says of its windows, taken into the kept workspaces and let go of with it.

use std::path::{Path, PathBuf};

use ide_companion::{Backing, Report};
use ide_core::LockRepairing;

use crate::kept::{Kept, Live, Tab, Workspace};
use crate::store::{KEPT_LOCK, Tabs};
use crate::tab_list;

impl Tabs {
    /// Takes in what client `connection` reports of its windows.
    pub fn report(&self, connection: u64, mut report: Report) {
        report.workspaces.retain(|reported| !self.is_apart(&reported.folder));
        self.change(|kept| merge(kept, connection, report));
    }

    /// Client `connection` went away: what only it had goes, the server's terminals and sessions stay.
    pub fn client_gone(&self, connection: u64) {
        self.change(|kept| {
            for workspace in &mut kept.workspaces {
                if workspace
                    .live
                    .as_ref()
                    .is_some_and(|live| live.connection == connection)
                {
                    workspace.live = None;
                    workspace
                        .tabs
                        .retain(|tab| tab.kept() || tab.backing != Backing::Client);
                    for tab in &mut workspace.tabs {
                        tab.client = None;
                    }
                }
            }
            if kept.accounts.as_ref().is_some_and(|(by, _)| *by == connection) {
                kept.accounts = None;
            }
            kept.workspaces.retain(Workspace::stays);
        });
    }

    /// The unsaved files of the workspace of `folder` as its client reported them; `None` without a client, which
    /// means there is no information, not that there are none.
    pub fn unsaved(&self, folder: &Path) -> Option<Vec<PathBuf>> {
        let kept = self.kept.lock_repairing(KEPT_LOCK, |_| {});
        let workspace = (kept.workspaces.iter())
            .filter(|w| w.folder == folder)
            .find(|w| w.live.is_some())?;
        workspace.live.as_ref().map(|live| live.unsaved.clone())
    }
}

/// Takes in a Mac client's report: what it shows of the workspaces of the list updates them, a remote workspace it
/// shows from another server becomes a passing entry, and one it names by an id the list no longer has is dropped,
/// never added.
fn merge(kept: &mut Kept, connection: u64, report: Report) {
    kept.companion = Some(report.companion);
    match report.accounts {
        Some(accounts) => kept.accounts = Some((connection, accounts)),
        None if kept.accounts.as_ref().is_some_and(|(by, _)| *by == connection) => kept.accounts = None,
        None => {}
    }
    let mut seen = Vec::new();
    for reported in report.workspaces {
        let at = match reported.workspace.as_deref() {
            Some(id) => kept.workspaces.iter().position(|w| w.id == id),
            None if reported.remote.is_none() => (kept
                .workspaces
                .iter()
                .position(|w| w.owned() && w.folder == reported.folder))
            .or_else(|| passing(kept, &reported.folder)),
            None => passing(kept, &reported.folder),
        };
        let at = match (at, reported.workspace.is_some()) {
            (Some(at), _) => at,
            (None, true) => continue,
            (None, false) => {
                kept.workspaces.push(Workspace {
                    folder: reported.folder.clone(),
                    ..Workspace::default()
                });
                kept.workspaces.len() - 1
            }
        };
        let Some(workspace) = kept.workspaces.get_mut(at) else {
            continue;
        };
        take_report(workspace, connection, reported);
        seen.push(at);
    }
    for (at, workspace) in kept.workspaces.iter_mut().enumerate() {
        let left = !seen.contains(&at)
            && workspace
                .live
                .as_ref()
                .is_some_and(|live| live.connection == connection);
        if left {
            workspace.live = None;
            workspace.tabs.retain(Tab::kept);
            for tab in &mut workspace.tabs {
                tab.client = None;
            }
        }
    }
    kept.workspaces.retain(Workspace::stays);
}

/// The passing entry of `folder`, not one of the list.
fn passing(kept: &Kept, folder: &Path) -> Option<usize> {
    kept.workspaces.iter().position(|w| !w.owned() && w.folder == folder)
}

/// Puts what the client of `connection` says of `workspace` into it; the list's own name and trust stay the server's.
fn take_report(workspace: &mut Workspace, connection: u64, reported: ide_companion::ReportedWorkspace) {
    let reported_tabs: Vec<(Option<String>, Tab)> = (reported.tabs.into_iter())
        .map(|tab| (tab.tab.clone(), Tab::of_report(tab)))
        .collect();
    workspace.tabs = tab_list::merged(std::mem::take(&mut workspace.tabs), reported_tabs);
    if !workspace.owned() {
        workspace.name = reported.name;
        workspace.path = reported.path;
        workspace.remote = reported.remote;
        workspace.trusted = reported.trusted;
    }
    workspace.runs_untrusted = reported.runs_untrusted;
    workspace.orders = reported.orders;
    workspace.live = Some(Live {
        connection,
        client: reported.client,
        agents: reported.agents,
        git: reported.git,
        ci: reported.ci,
        orders: reported.orders,
        unsaved: reported.unsaved,
        served: reported.served,
    });
}
