//! The workspaces and their tabs without a window: the server owns the list of its workspaces (docs/phase-25.md,
//! E378), keeps it in its own `server-state.json` (E294), and Mac clients report what their windows show of it
//! (docs/phase-22.md, stage 5). What the server starts for the iPhone while no client is connected waits here as a
//! pending tab until a client opens it.
//!
//! A workspace without an id is no workspace of the list but a passing entry: a remote workspace a Mac shows from
//! another server, or the folder of something the iPhone started outside the list. It goes once nothing keeps it.
//!
//! What only a connected client knows, such as its ids, its Git summary or its unsaved files, lives beside the kept
//! state and goes with the client: without one there is no information about unsaved files.

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use ide_companion::{Adopt, AgentOffer, Backing, CiSummary, GitSummary, Kind, Report, ReportedTab, Status};
use ide_core::LockRepairing;
use serde::{Deserialize, Serialize};

/// What a lock of the kept workspaces names after a panic; each change leaves whole entries behind, so the data
/// stays sound as it is.
pub(crate) const KEPT_LOCK: &str = "the server's workspaces";

/// The workspaces the server keeps, those of the list in the user's order.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Kept {
    /// [`owned::VERSION`] for a file that knows ids; older files have none.
    #[serde(default)]
    pub version: u32,
    /// Rises with every change of the list.
    #[serde(default)]
    pub revision: u64,
    pub workspaces: Vec<Workspace>,
    /// Whether the user lets the iPhone see this machine, as a Mac client said last; `None` before any did.
    #[serde(default)]
    pub companion: Option<bool>,
    /// The agent accounts the Mac client of the connection offers, under its own ids, while it is connected (E238).
    #[serde(skip)]
    pub accounts: Option<(u64, ide_companion::Accounts)>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Workspace {
    /// The id the server gave it, empty for a passing entry that is not on the list.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub id: String,
    pub folder: PathBuf,
    pub name: String,
    /// Its folder as the sidebar shows it.
    pub path: String,
    /// The server it runs on, for a workspace on another machine.
    pub remote: Option<String>,
    pub trusted: bool,
    /// The trust was given on the iPhone; it counts only while the folder is trusted.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub trusted_on_phone: bool,
    pub runs_untrusted: bool,
    /// The app that reported it runs the Software Factory, so its trusted folder has orders the server runs.
    #[serde(default)]
    pub orders: bool,
    pub tabs: Vec<Tab>,
    /// What the client that has it open says of it, `None` while no client does.
    #[serde(skip)]
    pub live: Option<Live>,
}

impl Workspace {
    /// Whether the server runs the orders of its folder: a trusted folder of this machine (E22) in an app with the
    /// Software Factory.
    pub fn runs_orders(&self) -> bool {
        self.orders && self.trusted && self.remote.is_none()
    }

    /// Whether it is on the list, which only a client's call changes.
    pub fn owned(&self) -> bool {
        !self.id.is_empty()
    }

    /// Whether the server keeps it: it is on the list, a client shows it, it has tabs, or its orders run without the
    /// app.
    fn stays(&self) -> bool {
        self.owned() || self.live.is_some() || !self.tabs.is_empty() || self.runs_orders()
    }
}

impl Kept {
    /// The folders whose orders the server runs, which its factory attaches when it starts.
    pub fn order_folders(&self) -> Vec<PathBuf> {
        (self.workspaces.iter())
            .filter(|workspace| workspace.runs_orders())
            .map(|workspace| workspace.folder.clone())
            .collect()
    }
}

/// What only the client that has a workspace open knows of it.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Live {
    /// The hub's number of the client's connection.
    pub connection: u64,
    /// The client's id of the workspace.
    pub client: String,
    pub agents: Vec<AgentOffer>,
    pub git: Option<GitSummary>,
    pub ci: Option<CiSummary>,
    pub orders: bool,
    /// The files below the folder with changes an editor has not saved.
    pub unsaved: Vec<PathBuf>,
    /// For a remote workspace, the id its own server shows it to the iPhone by.
    pub served: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Tab {
    pub kind: Kind,
    pub title: String,
    pub backing: Backing,
    pub agent: Option<String>,
    /// The server's number of the agent session, where the server knows it.
    #[serde(default)]
    pub session: Option<u64>,
    /// The server started it for the iPhone and no client has opened it yet.
    #[serde(default)]
    pub pending: bool,
    /// What the client that shows it says of it.
    #[serde(skip)]
    pub client: Option<ClientTab>,
}

/// What the client that shows a tab says of it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ClientTab {
    pub client: String,
    pub detail: String,
    pub status: Status,
    pub finished: u64,
    /// The id of an agent tab's thread.
    pub thread: Option<String>,
}

impl Tab {
    /// A tab the server opened for the iPhone, which waits for a client to open it.
    pub fn pending(kind: Kind, title: &str, backing: Backing, agent: Option<String>, session: Option<u64>) -> Tab {
        Tab {
            kind,
            title: title.to_owned(),
            backing,
            agent,
            session,
            pending: true,
            client: None,
        }
    }

    fn of_report(tab: ReportedTab) -> Tab {
        Tab {
            kind: tab.kind,
            title: tab.title,
            backing: tab.backing,
            agent: tab.agent,
            session: None,
            pending: false,
            client: Some(ClientTab {
                client: tab.client,
                detail: tab.detail,
                status: tab.status,
                finished: tab.finished,
                thread: tab.thread,
            }),
        }
    }

    /// Whether `reported` shows the same terminal or session.
    fn same(&self, reported: &Tab) -> bool {
        match (&self.backing, &reported.backing) {
            (Backing::Terminal(a), Backing::Terminal(b)) => a == b,
            (Backing::Agent(a), Backing::Agent(b)) => !a.is_empty() && a == b,
            _ => false,
        }
    }

    /// What a client opens for this tab, once the server knows enough of it.
    fn adopt(&self, folder: &Path) -> Option<Adopt> {
        match &self.backing {
            Backing::Terminal(id) => Some(Adopt::Terminal {
                folder: folder.to_path_buf(),
                id: *id,
            }),
            Backing::Agent(session) if !session.is_empty() => Some(Adopt::Agent {
                folder: folder.to_path_buf(),
                agent: self.agent.clone()?,
                session: session.clone(),
                title: self.title.clone(),
            }),
            Backing::Agent(_) | Backing::Client => None,
        }
    }
}

/// Called with the new revision once the list changed.
type Listener = Arc<dyn Fn(u64) + Send + Sync>;

/// The kept workspaces and the file they are kept in.
pub(crate) struct Tabs {
    kept: Mutex<Kept>,
    file: Mutex<Option<PathBuf>>,
    trust: Mutex<Arc<dyn owned::Trust>>,
    listener: Mutex<Option<Listener>>,
}

impl Default for Tabs {
    fn default() -> Tabs {
        Tabs {
            kept: Mutex::default(),
            file: Mutex::default(),
            trust: Mutex::new(Arc::new(owned::OnDisk)),
            listener: Mutex::default(),
        }
    }
}

impl Tabs {
    /// The workspaces as they stand, those of the list with the trust their folders have now.
    pub(crate) fn kept(&self) -> Kept {
        let mut kept = self.kept.lock_repairing(KEPT_LOCK, |_| {}).clone();
        let trust = self.trust();
        for workspace in kept.workspaces.iter_mut().filter(|w| w.owned()) {
            workspace.trusted = trust.is_trusted(&workspace.folder);
        }
        kept
    }

    /// Hears the new revision whenever the list changes.
    pub(crate) fn on_list_changed(&self, listener: impl Fn(u64) + Send + Sync + 'static) {
        *self.listener.lock_repairing(KEPT_LOCK, |_| {}) = Some(Arc::new(listener));
    }

    fn trust(&self) -> Arc<dyn owned::Trust> {
        Arc::clone(&self.trust.lock_repairing(KEPT_LOCK, |_| {}))
    }

    /// Changes the kept workspaces, saves them when they changed, and tells the listener when the list did.
    fn change<T>(&self, change: impl FnOnce(&mut Kept) -> T) -> T {
        let (result, revision) = {
            let mut kept = self.kept.lock_repairing(KEPT_LOCK, |_| {});
            let before = kept.clone();
            let result = change(&mut kept);
            let trust = self.trust();
            for workspace in kept.workspaces.iter_mut().filter(|w| w.owned()) {
                workspace.trusted = trust.is_trusted(&workspace.folder);
            }
            let listed = owned::listed(&kept) != owned::listed(&before);
            if listed {
                kept.revision += 1;
            }
            if *kept != before {
                self.save(&kept);
            }
            (result, listed.then_some(kept.revision))
        };
        if let Some(revision) = revision {
            let listener = self.listener.lock_repairing(KEPT_LOCK, |_| {}).clone();
            if let Some(listener) = listener {
                listener(revision);
            }
        }
        result
    }

    fn save(&self, kept: &Kept) {
        let Some(file) = self.file.lock_repairing(KEPT_LOCK, |_| {}).clone() else {
            return;
        };
        if let Err(error) = ide_core::atomic_write::write_json(&file, kept) {
            eprintln!("ide-server: the workspaces were not kept: {error}");
        }
    }

    /// Takes in what client `connection` reports of its windows, and gives what it should open as tabs.
    pub(crate) fn report(&self, connection: u64, report: Report) -> Vec<Adopt> {
        self.change(|kept| merge(kept, connection, report))
    }

    /// Client `connection` went away: what only it had goes, the server's terminals and sessions stay.
    pub(crate) fn client_gone(&self, connection: u64) {
        self.change(|kept| {
            for workspace in &mut kept.workspaces {
                if workspace
                    .live
                    .as_ref()
                    .is_some_and(|live| live.connection == connection)
                {
                    workspace.live = None;
                    workspace.tabs.retain(|tab| tab.backing != Backing::Client);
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

    /// Adds `tab`, which the server opened in `folder` for the iPhone, to the workspace of that folder, one of the list
    /// before a passing one.
    pub(crate) fn opened(&self, folder: &Path, tab: Tab) {
        self.change(|kept| {
            let on_list = kept.workspaces.iter().position(|w| w.owned() && w.folder == folder);
            let at = match on_list.or_else(|| kept.workspaces.iter().position(|w| w.folder == folder)) {
                Some(at) => at,
                None => {
                    kept.workspaces.push(Workspace {
                        folder: folder.to_path_buf(),
                        name: folder_name(folder),
                        path: folder.display().to_string(),
                        ..Workspace::default()
                    });
                    kept.workspaces.len() - 1
                }
            };
            if let Some(workspace) = kept.workspaces.get_mut(at) {
                workspace.tabs.push(tab);
            }
        });
    }

    /// Learns the agent's id of the pending session `session`, which a client needs to open it.
    pub(crate) fn named(&self, session: u64, agent_session: &str) {
        self.change(|kept| {
            let tabs = kept.workspaces.iter_mut().flat_map(|w| w.tabs.iter_mut());
            for tab in tabs.filter(|tab| tab.session == Some(session)) {
                tab.backing = Backing::Agent(agent_session.to_owned());
            }
        });
    }

    /// Drops the tabs whose terminal or session ended; `alive` tells.
    pub(crate) fn prune(&self, alive: impl Fn(&Tab) -> bool) {
        self.change(|kept| {
            for workspace in &mut kept.workspaces {
                workspace.tabs.retain(|tab| tab.client.is_some() || alive(tab));
            }
            kept.workspaces.retain(Workspace::stays);
        });
    }

    /// Takes out the tab `which` finds, as the iPhone closed it.
    pub(crate) fn close(&self, which: impl Fn(&Tab) -> bool) {
        self.change(|kept| {
            for workspace in &mut kept.workspaces {
                workspace.tabs.retain(|tab| !which(tab));
            }
            kept.workspaces.retain(Workspace::stays);
        });
    }

    /// The unsaved files of the workspace of `folder` as its client reported them; `None` without a client, which
    /// means there is no information, not that there are none.
    pub(crate) fn unsaved(&self, folder: &Path) -> Option<Vec<PathBuf>> {
        let kept = self.kept.lock_repairing(KEPT_LOCK, |_| {});
        let workspace = (kept.workspaces.iter())
            .filter(|w| w.folder == folder)
            .find(|w| w.live.is_some())?;
        workspace.live.as_ref().map(|live| live.unsaved.clone())
    }
}

/// Takes in a Mac client's report: what it shows of the workspaces of the list updates them, a remote workspace it
/// shows from another server becomes a passing entry, and one it names by an id the list no longer has is dropped,
/// never added (E389).
fn merge(kept: &mut Kept, connection: u64, report: Report) -> Vec<Adopt> {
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
            workspace.tabs.retain(|tab| tab.pending);
        }
    }
    kept.workspaces.retain(Workspace::stays);
    let adopt = kept.workspaces.iter().flat_map(|workspace| {
        (workspace.tabs.iter())
            .filter(|tab| tab.pending)
            .filter_map(|tab| tab.adopt(&workspace.folder))
    });
    adopt.collect()
}

/// The passing entry of `folder`, not one of the list.
fn passing(kept: &Kept, folder: &Path) -> Option<usize> {
    kept.workspaces.iter().position(|w| !w.owned() && w.folder == folder)
}

/// Puts what the client of `connection` says of `workspace` into it; the list's own name and trust stay the server's.
fn take_report(workspace: &mut Workspace, connection: u64, reported: ide_companion::ReportedWorkspace) {
    let mut tabs: Vec<Tab> = reported.tabs.into_iter().map(Tab::of_report).collect();
    for tab in &mut tabs {
        if let Some(known) = workspace.tabs.iter().find(|known| known.same(tab)) {
            tab.session = known.session;
        }
    }
    let waiting: Vec<Tab> = (workspace.tabs.iter())
        .filter(|tab| tab.pending && !tabs.iter().any(|shown| shown.same(tab)))
        .cloned()
        .collect();
    tabs.extend(waiting);
    workspace.tabs = tabs;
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

/// The last part of `folder`, as a workspace's name.
pub(crate) fn folder_name(folder: &Path) -> String {
    folder.file_name().map_or_else(
        || folder.display().to_string(),
        |name| name.to_string_lossy().into_owned(),
    )
}

pub(crate) mod owned;

#[cfg(test)]
mod tests;
