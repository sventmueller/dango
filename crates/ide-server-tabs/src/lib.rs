//! The workspaces and their tabs without a window: the server owns the list of its workspaces (docs/phase-25.md,
//! E378), keeps it in its own `server-state.json` (E294), and Mac clients report what their windows show of it
//! (docs/phase-22.md, stage 5).
//!
//! A workspace without an id is no workspace of the list but a passing entry: a remote workspace a Mac shows from
//! another server, or the folder of something the iPhone started outside the list. It goes once nothing keeps it.
//!
//! What only a connected client knows, such as its ids, its Git summary or its unsaved files, lives beside the kept
//! state and goes with the client: without one there is no information about unsaved files.
//!
//! The agent and terminal tabs the server opened or a client registered carry an id and are the server's own
//! (docs/phase-30.md, E436): they stay over a client's going and a restart until a client closes them. A tab without
//! an id is one only a client reports. The hub opens and starts them in `ide-server`.

#![deny(clippy::indexing_slicing)]
#![forbid(unsafe_code)]

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use ide_companion::{AgentOffer, Backing, CiSummary, GitSummary, Kind, Report, ReportedTab, Status};
use ide_core::LockRepairing;
use ide_core::explain::Explained;
use ide_thread::actor::Actor;
use serde::{Deserialize, Serialize};

use workspace_list::Refusal;

/// What a lock of the kept workspaces names after a panic; each change leaves whole entries behind, so the data
/// stays sound as it is.
pub const KEPT_LOCK: &str = "the server's workspaces";

/// The workspaces the server keeps, those of the list in the user's order.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Kept {
    /// [`workspace_list::VERSION`] for a file that knows ids; older files have none.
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
    /// The permission mode the iPhone last switched a session to without a client, by agent, which new sessions the
    /// server starts without a client take (E399).
    #[serde(default, skip_serializing_if = "std::collections::BTreeMap::is_empty")]
    pub modes: std::collections::BTreeMap<String, String>,
    /// The highest number the server gave an agent session, which its next run numbers after, so an id the iPhone
    /// kept from an earlier run never names another session (E404).
    #[serde(default)]
    pub sessions: u64,
    /// The generation of this state, new once it had to start anew or from its backup; clients that see it change
    /// register their tabs again instead of closing those it lacks.
    #[serde(default)]
    pub epoch: String,
    /// The keys of the opens whose tabs were closed since, so a late repeat of such an open does not bring the tab
    /// back.
    #[serde(default, skip_serializing_if = "std::collections::BTreeMap::is_empty")]
    pub closed: std::collections::BTreeMap<String, Closed>,
    /// The workspaces this version cannot read, kept for one that can.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub unread: Vec<serde_json::Value>,
    /// What a newer version keeps beside it.
    #[serde(flatten)]
    pub more: serde_json::Map<String, serde_json::Value>,
}

/// When a tab was closed, and by whom.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(from = "StoredClosed")]
pub struct Closed {
    /// In seconds since 1970.
    pub at: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub by: Option<Actor>,
}

/// [`Closed`] as files hold it, earlier ones as the bare time.
#[derive(Deserialize)]
#[serde(untagged)]
enum StoredClosed {
    At(u64),
    By { at: u64, by: Option<Actor> },
}

impl From<StoredClosed> for Closed {
    fn from(stored: StoredClosed) -> Closed {
        match stored {
            StoredClosed::At(at) => Closed { at, by: None },
            StoredClosed::By { at, by } => Closed { at, by },
        }
    }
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
    /// Who gave the trust (E485); it counts only while the folder is trusted.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub trusted_by: Option<Actor>,
    /// A client of the user lets new work run there although the folder is not trusted.
    pub runs_untrusted: bool,
    /// The app that reported it runs the Software Factory, so its trusted folder has orders the server runs.
    #[serde(default)]
    pub orders: bool,
    pub tabs: Vec<Tab>,
    /// Rises with every change of its tabs as clients list them.
    #[serde(default)]
    pub tab_revision: u64,
    /// The tabs this version cannot read, kept for one that can.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub unread: Vec<serde_json::Value>,
    /// What a newer version keeps beside it.
    #[serde(flatten)]
    pub more: serde_json::Map<String, serde_json::Value>,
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

    /// Whether new work may start in its folder (E22, E478), the same on every system.
    pub fn runs(&self) -> bool {
        self.trusted || self.runs_untrusted
    }

    /// Whether it is on the list, which only a client's call changes.
    pub fn owned(&self) -> bool {
        !self.id.is_empty()
    }

    /// Whether the server keeps it: it is on the list, a client shows it, it has tabs, or its orders run without the
    /// app.
    fn stays(&self) -> bool {
        self.owned() || self.live.is_some() || !self.tabs.is_empty() || !self.unread.is_empty() || self.runs_orders()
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
    /// The server's id of a tab it keeps, empty for one only a client reports.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub id: String,
    pub kind: Kind,
    pub title: String,
    pub backing: Backing,
    pub agent: Option<String>,
    /// The server's number of the agent session, where the server knows it.
    #[serde(default)]
    pub session: Option<u64>,
    /// A server of an older version opened it for the iPhone, whose tabs had no id ([`workspace_list::VERSION`]).
    #[serde(default, skip_serializing)]
    pub pending: bool,
    /// Its session or terminal does not run on the server now, as after a restart or once its program ended; a
    /// terminal id it still names may be another terminal's by now.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub stopped: bool,
    /// What starts it again.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub start: Option<Start>,
    /// The key of the call that opened it: a client's open key or the iPhone's command id.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub key: Option<String>,
    /// Who opened or registered it (E485).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub opened_by: Option<Actor>,
    /// Who last started, named or moved it or ended its session.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub changed_by: Option<Actor>,
    /// What a newer version keeps beside it.
    #[serde(flatten)]
    pub more: serde_json::Map<String, serde_json::Value>,
    /// What the client that shows it says of it.
    #[serde(skip)]
    pub client: Option<ClientTab>,
}

/// What starts a kept tab's session or terminal.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Start {
    /// An `ide_session::PortableLaunch`, without the environment and the thread a client sent with it.
    Agent(serde_json::Value),
    /// Kept without its environment, which holds the user's secrets; started again it gets the server's login shell's.
    Terminal(#[serde(serialize_with = "without_environment")] ide_wire::TerminalSpec),
}

fn without_environment<S: serde::Serializer>(spec: &ide_wire::TerminalSpec, serializer: S) -> Result<S::Ok, S::Error> {
    let kept = ide_wire::TerminalSpec {
        env: Vec::new(),
        ..spec.clone()
    };
    kept.serialize(serializer)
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
    /// The permission modes an agent tab offers.
    pub modes: Vec<ide_companion::ModeChoice>,
    /// The id of the iPhone's command that opened the tab's session.
    pub command: Option<String>,
}

impl Tab {
    /// A tab without an id of the server's.
    pub fn new(kind: Kind, title: &str, backing: Backing, agent: Option<String>, session: Option<u64>) -> Tab {
        Tab {
            id: String::new(),
            kind,
            title: title.to_owned(),
            backing,
            agent,
            session,
            pending: false,
            stopped: false,
            start: None,
            key: None,
            opened_by: None,
            changed_by: None,
            more: serde_json::Map::new(),
            client: None,
        }
    }

    /// Whether the server keeps it as one of its own.
    pub fn kept(&self) -> bool {
        !self.id.is_empty()
    }

    fn of_report(tab: ReportedTab) -> Tab {
        Tab {
            id: String::new(),
            kind: tab.kind,
            title: tab.title,
            backing: tab.backing,
            agent: tab.agent,
            session: None,
            pending: false,
            stopped: false,
            start: None,
            key: None,
            opened_by: None,
            changed_by: None,
            more: serde_json::Map::new(),
            client: Some(ClientTab {
                client: tab.client,
                detail: tab.detail,
                status: tab.status,
                finished: tab.finished,
                thread: tab.thread,
                modes: tab.modes,
                command: tab.command,
            }),
        }
    }

    /// Whether `reported` shows the same terminal or session.
    fn same(&self, reported: &Tab) -> bool {
        match (&self.backing, &reported.backing) {
            (Backing::Terminal(a), Backing::Terminal(b)) => a == b && !self.stopped && !reported.stopped,
            (Backing::Agent(a), Backing::Agent(b)) => !a.is_empty() && a == b,
            _ => false,
        }
    }
}

/// What [`Tabs::insert`] did with a tab, by the tab's id.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Inserted {
    New(String),
    /// A tab of the same key was there already.
    Existing(String),
}

fn by_key(kept: &Kept, key: &str) -> Option<String> {
    (kept.workspaces.iter().flat_map(|w| w.tabs.iter()))
        .find(|tab| tab.kept() && tab.key.as_deref() == Some(key))
        .map(|tab| tab.id.clone())
}

/// Called with the new revision once the list changed.
type Listener = Arc<dyn Fn(u64) + Send + Sync>;

/// Called with a workspace's id and the new revision of its tabs once they changed.
type TabsListener = Arc<dyn Fn(&str, u64) + Send + Sync>;

/// The kept workspaces and the file they are kept in.
pub struct Tabs {
    kept: Mutex<Kept>,
    file: Mutex<Option<PathBuf>>,
    trust: Mutex<Arc<dyn workspace_list::Trust>>,
    listener: Mutex<Option<Listener>>,
    tabs_listener: Mutex<Option<TabsListener>>,
    starting: Starting,
    /// A save failed, so the next change saves even when it changes nothing itself.
    unsaved: AtomicBool,
}

/// Why a change was not kept: the state file could not be written.
#[derive(Debug)]
pub struct Unsaved(pub std::io::Error);

impl std::fmt::Display for Unsaved {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "the server could not keep the change: {}", self.0)
    }
}

impl Default for Tabs {
    fn default() -> Tabs {
        Tabs {
            kept: Mutex::new(Kept {
                sessions: state_file::session_floor(),
                ..Kept::default()
            }),
            file: Mutex::default(),
            trust: Mutex::new(Arc::new(workspace_list::OnDisk)),
            listener: Mutex::default(),
            tabs_listener: Mutex::default(),
            starting: Starting::default(),
            unsaved: AtomicBool::new(false),
        }
    }
}

impl Tabs {
    /// The workspaces as they stand, those of the list with the trust their folders have now.
    pub fn kept(&self) -> Kept {
        let mut kept = self.kept.lock_repairing(KEPT_LOCK, |_| {}).clone();
        let trust = self.trust();
        for workspace in &mut kept.workspaces {
            if workspace.owned() {
                workspace.trusted = trust.is_trusted(&workspace.folder);
            } else if workspace.live.is_none() && workspace.remote.is_none() {
                // No client says what the user trusts there, as for the folder of a thread opened beside the list.
                workspace.trusted |= trust.is_trusted(&workspace.folder);
            }
        }
        kept
    }

    /// Whether the user trusts `folder`, which may be on no list.
    pub fn trusts(&self, folder: &Path) -> bool {
        self.trust().is_trusted(folder)
    }

    /// Hears the new revision whenever the list changes.
    pub fn on_list_changed(&self, listener: impl Fn(u64) + Send + Sync + 'static) {
        *self.listener.lock_repairing(KEPT_LOCK, |_| {}) = Some(Arc::new(listener));
    }

    /// Hears a workspace's id and the new revision of its tabs whenever they change.
    pub fn on_tabs_changed(&self, listener: impl Fn(&str, u64) + Send + Sync + 'static) {
        *self.tabs_listener.lock_repairing(KEPT_LOCK, |_| {}) = Some(Arc::new(listener));
    }

    /// The tabs whose start runs.
    pub fn starting(&self) -> &Starting {
        &self.starting
    }

    fn trust(&self) -> Arc<dyn workspace_list::Trust> {
        Arc::clone(&self.trust.lock_repairing(KEPT_LOCK, |_| {}))
    }

    /// Changes the kept workspaces, saves them when they changed, and tells the listeners; a change that could not be
    /// saved stays in memory and is saved with the next one. For what the server finds rather than what a client asks.
    fn change<T>(&self, change: impl FnOnce(&mut Kept) -> T) -> T {
        self.apply(false, change).0
    }

    /// Changes the kept workspaces as a client asked, and only once that is saved: a change that could not be saved is
    /// taken back and refused, so no client hears of a change a restart would lose.
    fn commit<T>(&self, change: impl FnOnce(&mut Kept) -> Result<T, Refusal>) -> Result<T, Refusal> {
        match self.apply(true, change) {
            (result, Ok(())) => result,
            (Err(refusal), Err(_)) => Err(refusal),
            (Ok(_), Err(unsaved)) => Err(Refusal::Refused(unsaved.to_string())),
        }
    }

    fn apply<T>(&self, roll_back: bool, change: impl FnOnce(&mut Kept) -> T) -> (T, Result<(), Unsaved>) {
        let (result, revision, tabs) = {
            let mut kept = self.kept.lock_repairing(KEPT_LOCK, |_| {});
            let before = kept.clone();
            let result = change(&mut kept);
            let trust = self.trust();
            for workspace in kept.workspaces.iter_mut().filter(|w| w.owned()) {
                workspace.trusted = trust.is_trusted(&workspace.folder);
            }
            let listed = workspace_list::listed(&kept) != workspace_list::listed(&before);
            if listed {
                kept.revision += 1;
            }
            let tabs = tab_list::count_changes(&before, &mut kept);
            if *kept != before || self.unsaved.load(Ordering::Relaxed) {
                if let Err(unsaved) = self.save(&kept) {
                    ide_core::diag::report("server", unsaved.to_string());
                    self.unsaved.store(true, Ordering::Relaxed);
                    if roll_back {
                        *kept = before;
                        return (result, Err(unsaved));
                    }
                } else {
                    self.unsaved.store(false, Ordering::Relaxed);
                }
            }
            (result, listed.then_some(kept.revision), tabs)
        };
        if let Some(revision) = revision {
            let listener = self.listener.lock_repairing(KEPT_LOCK, |_| {}).clone();
            if let Some(listener) = listener {
                listener(revision);
            }
        }
        let listener = self.tabs_listener.lock_repairing(KEPT_LOCK, |_| {}).clone();
        if let Some(listener) = listener {
            for (workspace, revision) in tabs {
                listener(&workspace, revision);
            }
        }
        (result, Ok(()))
    }

    fn save(&self, kept: &Kept) -> Result<(), Unsaved> {
        let Some(file) = self.file.lock_repairing(KEPT_LOCK, |_| {}).clone() else {
            return Ok(());
        };
        state_file::write(&file, kept).map_err(Unsaved)
    }

    /// Takes in what client `connection` reports of its windows.
    pub fn report(&self, connection: u64, report: Report) {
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

    /// Adds `tab`, which the server opened in `folder` for the iPhone, to the workspace of that folder, one of the list
    /// before a passing one.
    #[cfg(any(test, feature = "testing"))]
    pub fn opened(&self, folder: &Path, tab: Tab) {
        let _ = self.insert(folder, tab, None);
    }

    /// Adds `tab` at place `at` among the tabs of the workspace of `folder`, one of the list before a passing one,
    /// once that is saved. A tab of the same key is not added again but given; one whose key's tab was closed is
    /// refused, so a late repeat of its open does not bring it back.
    pub fn insert(&self, folder: &Path, tab: Tab, place: Option<usize>) -> Result<Inserted, Explained> {
        let inserted = self.commit(|kept| {
            if let Some(key) = &tab.key {
                if let Some(id) = by_key(kept, key) {
                    return Ok(Inserted::Existing(id));
                }
                if kept.closed.contains_key(key) {
                    return Err(Refusal::Unknown);
                }
            }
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
            let workspace = kept.workspaces.get_mut(at).ok_or(Refusal::Unknown)?;
            let place = tab_list::index_of_place(workspace, place);
            let id = tab.id.clone();
            workspace.tabs.insert(place, tab);
            Ok(Inserted::New(id))
        });
        inserted.map_err(|refusal| match refusal {
            Refusal::Refused(why) => Explained(why),
            Refusal::Unknown | Refusal::Stale(_) => {
                Explained(splat_i18n::t("Die Sitzung gibt es auf dem Server nicht mehr.").to_owned())
            }
        })
    }

    /// The id of the server's tab the open of `key` made, while it is there.
    pub fn by_key(&self, key: &str) -> Option<String> {
        by_key(&self.kept.lock_repairing(KEPT_LOCK, |_| {}), key)
    }

    /// Learns the agent's id of the session `session`, which a client needs to open it.
    pub fn named(&self, session: u64, agent_session: &str) {
        let named = Backing::Agent(agent_session.to_owned());
        let unnamed = {
            let kept = self.kept.lock_repairing(KEPT_LOCK, |_| {});
            (kept.workspaces.iter().flat_map(|w| w.tabs.iter()))
                .any(|tab| tab.session == Some(session) && tab.backing != named)
        };
        if !unnamed {
            return;
        }
        self.change(|kept| {
            let tabs = kept.workspaces.iter_mut().flat_map(|w| w.tabs.iter_mut());
            for tab in tabs.filter(|tab| tab.session == Some(session)) {
                tab.backing = named.clone();
            }
        });
    }

    /// Remembers that the server gave an agent session the number `session`.
    pub fn numbered(&self, session: u64) {
        self.change(|kept| kept.sessions = kept.sessions.max(session));
    }

    /// Remembers `mode` as the one new sessions of `agent` start in.
    pub fn remember_mode(&self, agent: &str, mode: &str) {
        self.change(|kept| {
            kept.modes.insert(agent.to_owned(), mode.to_owned());
        });
    }

    /// Drops the tabs whose terminal or session ended, `alive` tells; the server's own stay, marked as stopped.
    pub fn prune(&self, alive: impl Fn(&Tab) -> bool) {
        self.change(|kept| {
            for workspace in &mut kept.workspaces {
                for tab in workspace.tabs.iter_mut().filter(|tab| tab.kept() && !tab.stopped) {
                    if !alive(tab) {
                        tab.stopped = true;
                        tab.session = None;
                    }
                }
                workspace
                    .tabs
                    .retain(|tab| tab.kept() || tab.client.is_some() || alive(tab));
            }
            kept.workspaces.retain(Workspace::stays);
        });
    }

    /// Takes out the tab `which` finds, as `by` closed it on the iPhone, so its open's key opens no other.
    pub fn close(&self, which: impl Fn(&Tab) -> bool, by: &Actor) {
        self.change(|kept| {
            let mut keys = Vec::new();
            for workspace in &mut kept.workspaces {
                keys.extend(
                    workspace
                        .tabs
                        .extract_if(.., |tab| which(tab))
                        .filter_map(|tab| tab.key),
                );
            }
            for key in keys {
                tab_list::remember_closed(kept, key, by.clone());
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
/// never added (E389).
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

/// Forgets the sessions of an earlier run of the server, which ended with it: a tab keeps the conversation a client
/// resumes, and the server's own tabs stay to be started again (E436).
fn after_restart(kept: &mut Kept) {
    for workspace in &mut kept.workspaces {
        for tab in &mut workspace.tabs {
            tab.session = None;
            tab.stopped |= tab.kept();
        }
    }
    kept.workspaces.retain(Workspace::stays);
}

/// The last part of `folder`, as a workspace's name.
pub fn folder_name(folder: &Path) -> String {
    folder.file_name().map_or_else(
        || folder.display().to_string(),
        |name| name.to_string_lossy().into_owned(),
    )
}

mod state_file;
pub mod tab_list;
pub mod workspace_list;

/// The tabs whose start or close runs, each held while it does, so a second start of the same tab, as a prompt from
/// the iPhone while the tab's opening still starts its agent, waits and joins it rather than starting another, and a
/// close waits for a start to end and then ends what it started (C13).
#[derive(Default)]
pub struct Starting(Mutex<HashMap<String, Arc<Mutex<()>>>>);

impl Starting {
    /// The lock of tab `id`'s start and close.
    pub fn of(&self, id: &str) -> Arc<Mutex<()>> {
        let mut starting = self.0.lock_repairing("the tabs that start", |_| {});
        Arc::clone(starting.entry(id.to_owned()).or_default())
    }

    /// Forgets tab `id`, which was closed.
    pub fn forget(&self, id: &str) {
        self.0.lock_repairing("the tabs that start", |_| {}).remove(id);
    }
}

#[cfg(test)]
mod tests;
