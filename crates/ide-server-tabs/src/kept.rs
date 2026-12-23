//! The workspaces and tabs as the server keeps them, with what only a connected client says of them beside.

use std::path::{Path, PathBuf};

use ide_companion::{AgentOffer, Backing, CiSummary, GitSummary, Kind, ReportedTab, Status};
use ide_thread::actor::Actor;
use serde::{Deserialize, Serialize};

/// The version of `server-state.json` whose workspaces have ids (2) and whose agent and terminal tabs the server keeps
/// have ids as well (3, docs/phase-30.md, E436).
pub const VERSION: u32 = 3;

/// The workspaces the server keeps, those of the list in the user's order.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Kept {
    /// [`VERSION`] for a file that knows ids; older files have none.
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
    pub(crate) fn stays(&self) -> bool {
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
    /// A server of an older version opened it for the iPhone, whose tabs had no id ([`VERSION`]).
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

    pub(crate) fn of_report(tab: ReportedTab) -> Tab {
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
    pub(crate) fn same(&self, reported: &Tab) -> bool {
        match (&self.backing, &reported.backing) {
            (Backing::Terminal(a), Backing::Terminal(b)) => a == b && !self.stopped && !reported.stopped,
            (Backing::Agent(a), Backing::Agent(b)) => !a.is_empty() && a == b,
            _ => false,
        }
    }

    /// A tab of the server's own, opened in a workspace before what it runs started.
    pub fn kept_new(kind: Kind, title: &str, agent: Option<String>, start: Option<Start>) -> Tab {
        let backing = match kind {
            Kind::Terminal => Backing::Terminal(0),
            Kind::Agent | Kind::Order => Backing::Agent(String::new()),
        };
        Tab {
            id: new_id(),
            stopped: true,
            start,
            ..Tab::new(kind, title, backing, agent, None)
        }
    }

    /// The agent's id of its conversation, once known.
    pub fn conversation(&self) -> Option<&str> {
        match &self.backing {
            Backing::Agent(conversation) if !conversation.is_empty() => Some(conversation),
            _ => None,
        }
    }

    /// The server's terminal it shows while that runs.
    pub fn terminal(&self) -> Option<u64> {
        match self.backing {
            Backing::Terminal(id) if !self.stopped => Some(id),
            _ => None,
        }
    }
}

/// A new id: 128 random bits in hex.
pub(crate) fn new_id() -> String {
    let mut bytes = [0_u8; 16];
    if let Err(error) = getrandom::fill(&mut bytes) {
        ide_core::diag::report("server", format!("no random bytes for a workspace id: {error}"));
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |since| since.as_nanos());
        bytes = nanos.to_le_bytes();
    }
    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}

/// `folder` resolved on disk, `folder` itself where it does not resolve.
pub fn resolved(folder: &Path) -> PathBuf {
    std::fs::canonicalize(folder).unwrap_or_else(|_| folder.to_path_buf())
}

/// The last part of `folder`, as a workspace's name.
pub fn folder_name(folder: &Path) -> String {
    folder.file_name().map_or_else(
        || folder.display().to_string(),
        |name| name.to_string_lossy().into_owned(),
    )
}
