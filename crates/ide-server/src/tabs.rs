//! The workspaces and their tabs without a window (docs/phase-22.md, stage 5): Mac clients report what their windows
//! hold, the server keeps it in its own `server-state.json` (E294) when the app is gone, and what the server starts
//! for the iPhone while no client is connected waits here as a pending tab until a client opens it.
//!
//! What only a connected client knows, such as its ids, its Git summary or its unsaved files, lives beside the kept
//! state and goes with the client: without one there is no information about unsaved files.

use std::path::{Path, PathBuf};
use std::sync::Mutex;

use ide_companion::{Adopt, AgentOffer, Backing, CiSummary, GitSummary, Kind, Report, ReportedTab, Status};
use ide_core::LockIgnoringPoison;
use serde::{Deserialize, Serialize};

/// The workspaces the server keeps, in the order the last report listed them.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Kept {
    pub workspaces: Vec<Workspace>,
    /// Whether the user lets the iPhone see this machine, as a Mac client said last; `None` before any did.
    #[serde(default)]
    pub companion: Option<bool>,
    /// The agent accounts the Mac client of the connection offers, under its own ids, while it is connected (E238).
    #[serde(skip)]
    pub accounts: Option<(u64, ide_companion::Accounts)>,
}

/// One workspace.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Workspace {
    pub folder: PathBuf,
    pub name: String,
    /// Its folder as the sidebar shows it.
    pub path: String,
    /// The server it runs on, for a workspace on another machine.
    pub remote: Option<String>,
    pub trusted: bool,
    pub runs_untrusted: bool,
    /// The app that reported it runs the Software Factory, so its trusted folder has orders the server runs.
    #[serde(default)]
    pub orders: bool,
    /// The Macs that have it open as a remote workspace on this machine, which keep it here without a client.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub held: Vec<String>,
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

    /// Whether the server keeps it: a client shows it, it has tabs, or its orders run without the app.
    fn stays(&self) -> bool {
        self.live.is_some() || !self.tabs.is_empty() || self.runs_orders() || !self.held.is_empty()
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

/// One tab of a workspace.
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

/// The kept workspaces and the file they are kept in.
#[derive(Default)]
pub(crate) struct Tabs {
    kept: Mutex<Kept>,
    file: Mutex<Option<PathBuf>>,
}

impl Tabs {
    /// Keeps the workspaces in `file` from now on, starting with what it holds.
    pub(crate) fn keep_in(&self, file: PathBuf) {
        let read: Kept = std::fs::read(&file)
            .ok()
            .and_then(|bytes| serde_json::from_slice(&bytes).ok())
            .unwrap_or_default();
        *self.kept.lock_ignoring_poison() = read;
        *self.file.lock_ignoring_poison() = Some(file);
    }

    /// The workspaces as they stand.
    pub(crate) fn kept(&self) -> Kept {
        self.kept.lock_ignoring_poison().clone()
    }

    fn change<T>(&self, change: impl FnOnce(&mut Kept) -> T) -> T {
        let mut kept = self.kept.lock_ignoring_poison();
        let before = kept.clone();
        let result = change(&mut kept);
        if *kept != before {
            self.save(&kept);
        }
        result
    }

    fn save(&self, kept: &Kept) {
        let Some(file) = self.file.lock_ignoring_poison().clone() else {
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

    /// Adds `tab`, which the server opened in `folder` for the iPhone, to the workspace of that folder.
    pub(crate) fn opened(&self, folder: &Path, tab: Tab) {
        self.change(|kept| {
            let at = match kept.workspaces.iter().position(|w| w.folder == folder) {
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

    /// Keeps the remote workspaces Mac `by` has open on this machine, with the trust it gave them, in place of what it
    /// held before; relative folders are below `home`. On a machine whose workspaces only Macs hold (`only_held`, a
    /// Linux server without an app of its own), one no Mac holds any more goes once no client shows it and it has no
    /// tabs, though its orders would keep it.
    pub(crate) fn hold(&self, by: &str, held: Vec<ide_wire::HeldWorkspace>, home: &Path, only_held: bool) {
        self.change(|kept| {
            for workspace in &mut kept.workspaces {
                workspace.held.retain(|mac| mac != by);
            }
            for one in held {
                let folder = home.join(&one.folder);
                let at = match kept.workspaces.iter().position(|w| w.folder == folder) {
                    Some(at) => at,
                    None => {
                        kept.workspaces.push(Workspace {
                            path: crate::cloud::state::shown(&folder),
                            folder,
                            ..Workspace::default()
                        });
                        kept.workspaces.len() - 1
                    }
                };
                let Some(workspace) = kept.workspaces.get_mut(at) else {
                    continue;
                };
                if workspace.live.is_none() {
                    workspace.name = one.name;
                    workspace.trusted = one.trusted;
                    // Without a client, this server's own factory runs the orders of a remote workspace (E301).
                    workspace.orders = true;
                }
                workspace.held.push(by.to_owned());
            }
            if only_held {
                kept.workspaces
                    .retain(|w| w.live.is_some() || !w.tabs.is_empty() || !w.held.is_empty());
            }
            kept.workspaces.retain(Workspace::stays);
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
        let kept = self.kept.lock_ignoring_poison();
        let workspace = kept.workspaces.iter().find(|w| w.folder == folder)?;
        workspace.live.as_ref().map(|live| live.unsaved.clone())
    }
}

fn merge(kept: &mut Kept, connection: u64, report: Report) -> Vec<Adopt> {
    kept.companion = Some(report.companion);
    match report.accounts {
        Some(accounts) => kept.accounts = Some((connection, accounts)),
        None if kept.accounts.as_ref().is_some_and(|(by, _)| *by == connection) => kept.accounts = None,
        None => {}
    }
    let mut old = std::mem::take(&mut kept.workspaces);
    let mut merged = Vec::new();
    for reported in report.workspaces {
        let before = old
            .iter()
            .position(|w| w.folder == reported.folder)
            .map(|at| old.remove(at));
        let mut tabs: Vec<Tab> = reported.tabs.into_iter().map(Tab::of_report).collect();
        if let Some(before) = &before {
            for tab in &mut tabs {
                if let Some(known) = before.tabs.iter().find(|known| known.same(tab)) {
                    tab.session = known.session;
                }
            }
            let waiting: Vec<Tab> = (before.tabs.iter())
                .filter(|tab| tab.pending && !tabs.iter().any(|shown| shown.same(tab)))
                .cloned()
                .collect();
            tabs.extend(waiting);
        }
        merged.push(Workspace {
            folder: reported.folder,
            name: reported.name,
            path: reported.path,
            remote: reported.remote,
            trusted: reported.trusted,
            runs_untrusted: reported.runs_untrusted,
            orders: reported.orders,
            held: before.as_ref().map(|before| before.held.clone()).unwrap_or_default(),
            tabs,
            live: Some(Live {
                connection,
                client: reported.client,
                agents: reported.agents,
                git: reported.git,
                ci: reported.ci,
                orders: reported.orders,
                unsaved: reported.unsaved,
                served: reported.served,
            }),
        });
    }
    for mut workspace in old {
        let other = workspace
            .live
            .as_ref()
            .is_some_and(|live| live.connection != connection);
        if !other {
            workspace.live = None;
            workspace.tabs.retain(|tab| tab.pending);
        }
        if workspace.stays() {
            merged.push(workspace);
        }
    }
    kept.workspaces = merged;
    let adopt = kept.workspaces.iter().flat_map(|workspace| {
        (workspace.tabs.iter())
            .filter(|tab| tab.pending)
            .filter_map(|tab| tab.adopt(&workspace.folder))
    });
    adopt.collect()
}

/// The last part of `folder`, as a workspace's name.
pub(crate) fn folder_name(folder: &Path) -> String {
    folder.file_name().map_or_else(
        || folder.display().to_string(),
        |name| name.to_string_lossy().into_owned(),
    )
}

#[cfg(test)]
mod tests;
